//! Settings, stored as one small JSON value per key.
//!
//! The settings of the window since Phase 3, those of the download engine since step 8 of
//! Phase 5A (docs/phase-5a-plan.md, section 4.8), and what the interface remembers of its list
//! since step 1 of Phase 5B (docs/phase-5b-plan.md, section 4.9). A setting that was never set
//! has no row: what holds for it then is what whoever reads says holds by default, because only
//! the engine knows what it does when it is told nothing. What the interface remembers has no
//! default at all: while it has no row, nothing is said of it.
//!
//! **No setting holds a secret.** The user and the password of the proxy arrive in the same
//! patch as the proxy and go into `engine_secrets`, sealed, in the transaction that writes the
//! settings (`secrets.rs`; docs/phase-5a-plan.md, section 4.6). The row of the proxy is written
//! from a type that has no field for them ([`StoredProxy`]), and what is read back says only
//! that they are stored. They go when the proxy is changed or removed, in that transaction too.

use ipc_protocol::{
    BrowserSettings, ColumnSetting, EngineSettings, EngineSettingsPatch, InterfaceSettings,
    InterfaceSettingsPatch, MediaSettings, ProxyChange, ProxyChoice, Settings, SettingsClear, SettingsPatch,
    limits,
};
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::StorageError;
use crate::secrets::{self, Credentials, EngineSecret, Seal};

const KEY_THEME: &str = "general.theme";
const KEY_CLOSE_BUTTON: &str = "general.close_button";
const KEY_MODE: &str = "engine.mode";
const KEY_DOWNLOAD_FOLDER: &str = "engine.download_folder";
const KEY_PROXY: &str = "engine.proxy";
const KEY_CHANGED_SOURCE: &str = "engine.changed_source";
const KEY_MAX_ACTIVE_DOWNLOADS: &str = "engine.max_active_downloads";
const KEY_MAX_CONNECTIONS_PER_DOWNLOAD: &str = "engine.max_connections_per_download";
const KEY_HISTORY: &str = "engine.history";
const KEY_SNAPSHOTS: &str = "engine.snapshots";
// Phase 7 (docs/roadmap.md, D117): whether the engine keeps downloading after the program is quit.
const KEY_BACKGROUND: &str = "engine.background";
// Phase 6 (docs/roadmap.md, D99): the limit on bytes a second for everything.
const KEY_SPEED_LIMIT: &str = "engine.speed_limit";
const KEY_INTERFACE_COLUMNS: &str = "interface.columns";
const KEY_INTERFACE_SORT: &str = "interface.sort";
const KEY_INTERFACE_ORDER: &str = "interface.order";
// Phase 6, subphase 6F (docs/phase-6-plan.md, section 4.9): the last limit the user turned on,
// and whether the groups of the queues are shown.
const KEY_INTERFACE_LIMIT_LAST: &str = "interface.limit_last";
const KEY_INTERFACE_GROUPS: &str = "interface.groups";
// Phase 7, subphase 7D (docs/phase-7-plan.md, section 4.7): whether downloads are captured from
// the browser, and the rules a capture is held to, as one value.
const KEY_BROWSER_ENABLED: &str = "browser.enabled";
const KEY_BROWSER_RULES: &str = "browser.rules";
// Phase 8, subphase 8A (docs/phase-8-plan.md, section 2.13): the settings of the media manager.
// The acknowledgement is the moment it was given, in milliseconds since 1970.
const KEY_MEDIA_ACKNOWLEDGED: &str = "media.acknowledged";
const KEY_MEDIA_JS_RUNTIME: &str = "media.js_runtime";
const KEY_MEDIA_PLAYLIST_POLICY: &str = "media.playlist_policy";

/// The longest value of a setting as it is written, in bytes (docs/database.md, section 3.1).
pub(crate) const VALUE_LIMIT: usize = 64 * 1024;

/// Which way the connections go, as its row holds it: the way, and of a proxy that is named
/// its address and the hosts that are reached without it.
///
/// There is no field here for a user or a password, and the row is written from nothing else:
/// whatever a patch says of them cannot reach `settings` through this.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum StoredProxy {
    System,
    None,
    Named { address: String, exceptions: String },
}

/// What a patch does to the user and the password of the proxy.
enum SignIn<'a> {
    /// Nothing: the patch says nothing of the proxy.
    Stay,
    /// These are sealed and stored, in place of what was stored.
    Store(&'a ipc_protocol::Credentials),
    /// What is stored goes: the proxy is not used any more, or the patch says so by name.
    Go,
    /// What is stored stays if the proxy at this address is the one that was named before, and
    /// goes if it is another: it was given for that one.
    FollowTheProxy(&'a str),
}

/// Reads every known setting. A setting that has no row, or whose row cannot be read or holds
/// a value outside its range, is what `defaults` says; keys this build does not know (written
/// by a newer one) are left alone. The settings of the engine are read where `defaults` has a
/// part for them: whoever serves no downloads asks for none. What the interface remembers is
/// said where a row holds something of it, and left out where none does.
pub(crate) fn load(connection: &Connection, defaults: Settings) -> Result<Settings, StorageError> {
    let mut settings = defaults;
    let mut interface = settings.interface.take().unwrap_or_default();
    let mut statement = connection.prepare_cached("SELECT key, value FROM settings")?;
    let rows = statement.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))?;

    for row in rows {
        let (key, value) = row?;
        match key.as_str() {
            KEY_THEME => read_into(&key, &value, &mut settings.general.theme),
            KEY_CLOSE_BUTTON => read_into(&key, &value, &mut settings.general.close_button),
            KEY_INTERFACE_COLUMNS
            | KEY_INTERFACE_SORT
            | KEY_INTERFACE_ORDER
            | KEY_INTERFACE_LIMIT_LAST
            | KEY_INTERFACE_GROUPS => {
                read_of_the_interface(&key, &value, &mut interface);
            }
            KEY_BROWSER_ENABLED | KEY_BROWSER_RULES => {
                // Read where the defaults have a part for the browser: whoever serves no
                // browser asks for none.
                if let Some(browser) = settings.browser.as_mut() {
                    read_of_the_browser(&key, &value, browser);
                }
            }
            KEY_MEDIA_ACKNOWLEDGED | KEY_MEDIA_JS_RUNTIME | KEY_MEDIA_PLAYLIST_POLICY => {
                // The same for the media manager.
                if let Some(media) = settings.media.as_mut() {
                    read_of_the_media(&key, &value, media);
                }
            }
            _ => {
                if let Some(engine) = settings.engine.as_mut() {
                    read_of_the_engine(&key, &value, engine);
                }
            }
        }
    }
    settings.interface = (!interface.is_empty()).then_some(interface);
    // That a user and a password are stored for the proxy is said. What they are is not read.
    if let Some(EngineSettings {
        proxy: ProxyChoice::Named {
            credentials_stored, ..
        },
        ..
    }) = settings.engine.as_mut()
    {
        *credentials_stored = secrets::is_stored_for_engine(connection, EngineSecret::Proxy)?;
    }
    Ok(settings)
}

fn read_into<T: DeserializeOwned>(key: &str, value: &str, target: &mut T) {
    match serde_json::from_str(value) {
        Ok(parsed) => *target = parsed,
        Err(error) => tracing::warn!(key, %error, "a stored setting is not valid; using its default"),
    }
}

/// As [`read_into`], for a value that has a range: one outside it is not taken either.
fn read_within<T: DeserializeOwned>(key: &str, value: &str, target: &mut T, taken: impl Fn(&T) -> bool) {
    match serde_json::from_str::<T>(value) {
        Ok(parsed) if taken(&parsed) => *target = parsed,
        Ok(_) => tracing::warn!(key, "a stored setting is outside its range; using its default"),
        Err(error) => tracing::warn!(key, %error, "a stored setting is not valid; using its default"),
    }
}

/// One row of the settings of the engine, read into them. A key that is none of them is left
/// alone.
fn read_of_the_engine(key: &str, value: &str, engine: &mut EngineSettings) {
    let ceiling =
        |most: u32| move |ceiling: &Option<u32>| ceiling.is_none_or(|ceiling| (1..=most).contains(&ceiling));
    match key {
        KEY_MODE => read_into(key, value, &mut engine.mode),
        KEY_DOWNLOAD_FOLDER => read_within(key, value, &mut engine.download_folder, |folder| {
            folder.as_ref().is_none_or(|folder| !folder.is_empty())
        }),
        KEY_PROXY => {
            let mut stored = None;
            read_into::<Option<StoredProxy>>(key, value, &mut stored);
            match stored {
                Some(StoredProxy::System) => engine.proxy = ProxyChoice::System,
                Some(StoredProxy::None) => engine.proxy = ProxyChoice::None,
                Some(StoredProxy::Named { address, exceptions }) => {
                    engine.proxy = ProxyChoice::Named {
                        address,
                        exceptions,
                        // Said by the table of the secrets, when everything is read.
                        credentials_stored: false,
                    };
                }
                None => {}
            }
        }
        KEY_CHANGED_SOURCE => read_into(key, value, &mut engine.changed_source),
        KEY_MAX_ACTIVE_DOWNLOADS => read_within(
            key,
            value,
            &mut engine.max_active_downloads,
            ceiling(limits::ACTIVE_DOWNLOADS),
        ),
        KEY_MAX_CONNECTIONS_PER_DOWNLOAD => read_within(
            key,
            value,
            &mut engine.max_connections_per_download,
            ceiling(limits::CONNECTIONS_PER_DOWNLOAD),
        ),
        KEY_HISTORY => read_within(key, value, &mut engine.history, |history| {
            history.validate().is_ok()
        }),
        KEY_SNAPSHOTS => read_into(key, value, &mut engine.snapshots),
        KEY_BACKGROUND => read_into(key, value, &mut engine.background),
        KEY_SPEED_LIMIT => read_within(key, value, &mut engine.speed_limit, |limit| {
            limit.is_none_or(|limit| (limits::SPEED_LIMIT_LEAST..=limits::SPEED_LIMIT_MOST).contains(&limit))
        }),
        _ => {}
    }
}

/// One row of what the interface remembers, read into it. Columns that are not what a request
/// could have set, more of them than the settings hold, one of them twice or a width outside
/// its range, are not taken: the interface then shows its own.
fn read_of_the_interface(key: &str, value: &str, interface: &mut InterfaceSettings) {
    match key {
        KEY_INTERFACE_COLUMNS => read_within(key, value, &mut interface.columns, |columns| {
            columns
                .as_deref()
                .is_none_or(|columns| !columns.is_empty() && ColumnSetting::validate_all(columns).is_ok())
        }),
        KEY_INTERFACE_SORT => read_into(key, value, &mut interface.sort),
        KEY_INTERFACE_ORDER => read_into(key, value, &mut interface.order),
        KEY_INTERFACE_LIMIT_LAST => read_within(key, value, &mut interface.limit_last, |limit| {
            limit.is_none_or(|limit| (limits::SPEED_LIMIT_LEAST..=limits::SPEED_LIMIT_MOST).contains(&limit))
        }),
        KEY_INTERFACE_GROUPS => read_into(key, value, &mut interface.groups),
        _ => {}
    }
}

/// One row of the settings of the browser, read into them. Rules outside their limits are not
/// taken: what holds then is what holds for a setting that was never set.
fn read_of_the_browser(key: &str, value: &str, browser: &mut BrowserSettings) {
    match key {
        KEY_BROWSER_ENABLED => read_into(key, value, &mut browser.enabled),
        KEY_BROWSER_RULES => read_within(key, value, &mut browser.rules, |rules| rules.validate().is_ok()),
        _ => {}
    }
}

/// One row of the settings of the media manager, read into them.
fn read_of_the_media(key: &str, value: &str, media: &mut MediaSettings) {
    match key {
        KEY_MEDIA_ACKNOWLEDGED => {
            let mut moment: Option<u64> = None;
            read_into(key, value, &mut moment);
            media.acknowledged = moment;
        }
        KEY_MEDIA_JS_RUNTIME => read_into(key, value, &mut media.js_runtime),
        KEY_MEDIA_PLAYLIST_POLICY => read_into(key, value, &mut media.playlist_policy),
        _ => {}
    }
}

/// Writes what `patch` says in a single transaction and returns the resulting settings, read as
/// [`load`] reads them.
///
/// The user and the password of the proxy follow the patch in the same transaction: given with
/// a proxy, they are sealed and stored in place of what was stored; a patch that names the
/// proxy that was named before, and gives none, leaves them; one that names another proxy, or
/// none, or takes them away by name, removes them.
///
/// # Errors
///
/// [`StorageError::NoKey`] if a user and a password are to be stored and the database has no
/// key, and [`StorageError::TooLong`] if a value is longer than its row takes. Nothing is
/// written then.
pub(crate) fn update(
    connection: &mut Connection,
    patch: &SettingsPatch,
    defaults: Settings,
    sealer: Option<&dyn Seal>,
    now_milliseconds: i64,
) -> Result<Settings, StorageError> {
    // A row that is written, or one that goes: its setting is what holds by default again.
    let mut changes: Vec<(&'static str, Option<String>)> = Vec::new();
    let mut sign_in = SignIn::Stay;
    if let Some(general) = &patch.general {
        if let Some(theme) = general.theme {
            changes.push((KEY_THEME, Some(serde_json::to_string(&theme)?)));
        }
        if let Some(close_button) = general.close_button {
            changes.push((KEY_CLOSE_BUTTON, Some(serde_json::to_string(&close_button)?)));
        }
    }
    if let Some(engine) = &patch.engine {
        sign_in = of_the_engine(engine, &mut changes)?;
    }
    if let Some(interface) = &patch.interface {
        of_the_interface(interface, &mut changes)?;
    }
    if let Some(browser) = &patch.browser {
        if let Some(enabled) = browser.enabled {
            changes.push((KEY_BROWSER_ENABLED, Some(serde_json::to_string(&enabled)?)));
        }
        if let Some(rules) = &browser.rules {
            changes.push((KEY_BROWSER_RULES, Some(serde_json::to_string(rules)?)));
        }
    }
    if let Some(media) = &patch.media {
        match media.acknowledged {
            // Acknowledged now, by the clock the update was given; a row that goes takes the
            // acknowledgement back.
            Some(true) => changes.push((
                KEY_MEDIA_ACKNOWLEDGED,
                Some(serde_json::to_string(
                    &u64::try_from(now_milliseconds).unwrap_or(0),
                )?),
            )),
            Some(false) => changes.push((KEY_MEDIA_ACKNOWLEDGED, None)),
            None => {}
        }
        if let Some(runtime) = media.js_runtime {
            changes.push((KEY_MEDIA_JS_RUNTIME, Some(serde_json::to_string(&runtime)?)));
        }
        if let Some(policy) = media.playlist_policy {
            changes.push((KEY_MEDIA_PLAYLIST_POLICY, Some(serde_json::to_string(&policy)?)));
        }
    }
    for (key, value) in &changes {
        if let Some(value) = value
            && value.len() > VALUE_LIMIT
        {
            return Err(StorageError::TooLong {
                column: key,
                limit: VALUE_LIMIT,
                length: value.len(),
            });
        }
    }

    if !changes.is_empty() || !matches!(sign_in, SignIn::Stay) {
        // A settings change is a deliberate user action, so it is synced before it is acknowledged
        // (docs/database.md, section 5). The setting cannot be changed inside a transaction.
        connection.pragma_update(None, "synchronous", "FULL")?;
        let written = write(connection, &changes, &sign_in, sealer, now_milliseconds);
        connection.pragma_update(None, "synchronous", "NORMAL")?;
        written?;
    }
    load(connection, defaults)
}

/// The rows a patch for the engine writes and removes, and what it does to the user and the
/// password of the proxy.
fn of_the_engine<'a>(
    engine: &'a EngineSettingsPatch,
    changes: &mut Vec<(&'static str, Option<String>)>,
) -> Result<SignIn<'a>, StorageError> {
    let mut sign_in = SignIn::Stay;
    if let Some(mode) = engine.mode {
        changes.push((KEY_MODE, Some(serde_json::to_string(&mode)?)));
    }
    if let Some(folder) = &engine.download_folder {
        changes.push((KEY_DOWNLOAD_FOLDER, Some(serde_json::to_string(folder)?)));
    }
    if let Some(proxy) = &engine.proxy {
        let stored = match proxy {
            ProxyChange::System => StoredProxy::System,
            ProxyChange::None => StoredProxy::None,
            ProxyChange::Named(named) => StoredProxy::Named {
                address: named.address.clone(),
                exceptions: named.exceptions.clone().unwrap_or_default(),
            },
        };
        changes.push((KEY_PROXY, Some(serde_json::to_string(&stored)?)));
        sign_in = match proxy {
            ProxyChange::System | ProxyChange::None => SignIn::Go,
            ProxyChange::Named(named) => match &named.credentials {
                Some(credentials) => SignIn::Store(credentials),
                None => SignIn::FollowTheProxy(&named.address),
            },
        };
    }
    if let Some(changed_source) = engine.changed_source {
        changes.push((KEY_CHANGED_SOURCE, Some(serde_json::to_string(&changed_source)?)));
    }
    if let Some(ceiling) = engine.max_active_downloads {
        changes.push((KEY_MAX_ACTIVE_DOWNLOADS, Some(serde_json::to_string(&ceiling)?)));
    }
    if let Some(ceiling) = engine.max_connections_per_download {
        changes.push((
            KEY_MAX_CONNECTIONS_PER_DOWNLOAD,
            Some(serde_json::to_string(&ceiling)?),
        ));
    }
    if let Some(history) = &engine.history {
        changes.push((KEY_HISTORY, Some(serde_json::to_string(history)?)));
    }
    if let Some(snapshots) = engine.snapshots {
        changes.push((KEY_SNAPSHOTS, Some(serde_json::to_string(&snapshots)?)));
    }
    if let Some(background) = engine.background {
        changes.push((KEY_BACKGROUND, Some(serde_json::to_string(&background)?)));
    }
    if let Some(limit) = engine.speed_limit {
        changes.push((KEY_SPEED_LIMIT, Some(serde_json::to_string(&limit)?)));
    }
    for what in engine.clear.as_deref().unwrap_or_default() {
        match what {
            SettingsClear::DownloadFolder => changes.push((KEY_DOWNLOAD_FOLDER, None)),
            SettingsClear::MaxActiveDownloads => changes.push((KEY_MAX_ACTIVE_DOWNLOADS, None)),
            SettingsClear::MaxConnectionsPerDownload => {
                changes.push((KEY_MAX_CONNECTIONS_PER_DOWNLOAD, None))
            }
            // Said by name, it goes whatever else the patch says of the proxy.
            SettingsClear::ProxyCredentials => sign_in = SignIn::Go,
            SettingsClear::SpeedLimit => changes.push((KEY_SPEED_LIMIT, None)),
        }
    }
    Ok(sign_in)
}

/// The rows a patch for the interface writes and removes. A list of no columns remembers
/// none: its row goes, and the interface shows its own again.
fn of_the_interface(
    interface: &InterfaceSettingsPatch,
    changes: &mut Vec<(&'static str, Option<String>)>,
) -> Result<(), StorageError> {
    if let Some(columns) = &interface.columns {
        let remembered = if columns.is_empty() {
            None
        } else {
            Some(serde_json::to_string(columns)?)
        };
        changes.push((KEY_INTERFACE_COLUMNS, remembered));
    }
    if let Some(sort) = interface.sort {
        changes.push((KEY_INTERFACE_SORT, Some(serde_json::to_string(&sort)?)));
    }
    if let Some(order) = interface.order {
        changes.push((KEY_INTERFACE_ORDER, Some(serde_json::to_string(&order)?)));
    }
    if let Some(limit) = interface.limit_last {
        changes.push((KEY_INTERFACE_LIMIT_LAST, Some(serde_json::to_string(&limit)?)));
    }
    if let Some(groups) = interface.groups {
        changes.push((KEY_INTERFACE_GROUPS, Some(serde_json::to_string(&groups)?)));
    }
    Ok(())
}

fn write(
    connection: &mut Connection,
    changes: &[(&'static str, Option<String>)],
    sign_in: &SignIn<'_>,
    sealer: Option<&dyn Seal>,
    now_milliseconds: i64,
) -> Result<(), StorageError> {
    let transaction = connection.transaction()?;
    // Before the row of the proxy is written: whether the proxy is another is said by the row
    // as it was.
    match sign_in {
        SignIn::Stay => {}
        SignIn::Store(credentials) => secrets::store_for_engine(
            &transaction,
            sealer,
            EngineSecret::Proxy,
            &Credentials::new(credentials.user.as_str(), credentials.password.as_str()),
        )?,
        SignIn::Go => {
            secrets::remove_for_engine(&transaction, EngineSecret::Proxy)?;
        }
        SignIn::FollowTheProxy(address) => {
            let the_same = matches!(
                stored_proxy(&transaction)?,
                Some(StoredProxy::Named { address: before, .. }) if before == *address
            );
            if !the_same {
                secrets::remove_for_engine(&transaction, EngineSecret::Proxy)?;
            }
        }
    }
    {
        let mut put = transaction.prepare_cached(
            "INSERT INTO settings (key, value, updated_at) VALUES (?1, ?2, ?3)
             ON CONFLICT (key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
        )?;
        let mut remove = transaction.prepare_cached("DELETE FROM settings WHERE key = ?1")?;
        for (key, value) in changes {
            match value {
                Some(value) => put.execute(params![key, value, now_milliseconds])?,
                None => remove.execute(params![key])?,
            };
        }
    }
    transaction.commit()?;
    Ok(())
}

/// The prefix of the rows that hold the user's own copies of the tools of the media manager
/// (Phase 8, subphase 8C; docs/phase-8-plan.md, section 4.4): `tools.own.<tool>`, the value
/// the path as JSON text. Read and written on their own, beside the settings: the Media page
/// names a copy, and the engine judges it before the row is written.
pub(crate) const KEY_OWN_TOOL_PREFIX: &str = "tools.own.";

/// Every own copy of a tool, by the tool's name (the part of the key after the prefix) and
/// its path. A row whose value is not a JSON text is left out.
pub(crate) fn own_tools(connection: &Connection) -> Result<Vec<(String, String)>, StorageError> {
    let mut statement =
        connection.prepare_cached("SELECT key, value FROM settings WHERE key LIKE ?1 ORDER BY key")?;
    let pattern = format!("{KEY_OWN_TOOL_PREFIX}%");
    let rows = statement.query_map(params![pattern], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
    })?;
    let mut found = Vec::new();
    for row in rows {
        let (key, value) = row?;
        let Some(tool) = key.strip_prefix(KEY_OWN_TOOL_PREFIX) else {
            continue;
        };
        if let Ok(path) = serde_json::from_str::<String>(&value) {
            found.push((tool.to_owned(), path));
        }
    }
    Ok(found)
}

/// Writes, or removes, the row of the user's own copy of `tool`. A deliberate action of the
/// user's: synced before it is acknowledged, as a settings change is.
pub(crate) fn set_own_tool(
    connection: &mut Connection,
    tool: &str,
    path: Option<&str>,
    now_milliseconds: i64,
) -> Result<(), StorageError> {
    let key = format!("{KEY_OWN_TOOL_PREFIX}{tool}");
    let value = path.map(serde_json::to_string).transpose()?;
    if let Some(value) = &value
        && value.len() > VALUE_LIMIT
    {
        return Err(StorageError::TooLong {
            column: "tools.own",
            limit: VALUE_LIMIT,
            length: value.len(),
        });
    }
    connection.pragma_update(None, "synchronous", "FULL")?;
    let written = (|| -> Result<(), StorageError> {
        let transaction = connection.transaction()?;
        match &value {
            Some(value) => {
                transaction
                    .prepare_cached(
                        "INSERT INTO settings (key, value, updated_at) VALUES (?1, ?2, ?3)
                         ON CONFLICT (key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
                    )?
                    .execute(params![key, value, now_milliseconds])?;
            }
            None => {
                transaction
                    .prepare_cached("DELETE FROM settings WHERE key = ?1")?
                    .execute(params![key])?;
            }
        }
        transaction.commit()?;
        Ok(())
    })();
    connection.pragma_update(None, "synchronous", "NORMAL")?;
    written
}

/// The row of the proxy as it is, if there is one that can be read.
fn stored_proxy(transaction: &Transaction<'_>) -> Result<Option<StoredProxy>, StorageError> {
    let value: Option<String> = transaction
        .prepare_cached("SELECT value FROM settings WHERE key = ?1")?
        .query_row(params![KEY_PROXY], |row| row.get(0))
        .optional()?;
    Ok(value.and_then(|value| serde_json::from_str(&value).ok()))
}
