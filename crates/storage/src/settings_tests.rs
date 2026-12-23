//! The settings of the download engine as the database holds them: each in its row, what was
//! never set as whoever reads says it holds, and the user and the password of the proxy beside
//! the settings and never in them (docs/phase-5a-plan.md, sections 4.6 and 4.8;
//! docs/database.md, sections 3.4 and 8). And what the interface remembers of its list, which
//! is kept the same way (docs/phase-5b-plan.md, section 4.9).

use std::path::{Path, PathBuf};

use ipc_protocol::{
    AttentionKind, BrowserRules, BrowserSettings, BrowserSettingsPatch, ChangedSource, ColumnSetting,
    ConflictPolicy, Credentials as GivenCredentials, DownloadState, EngineSettings, EngineSettingsPatch,
    ErrorCode, GeneralSettings, GeneralSettingsPatch, HistoryRetention, InterfaceSettings,
    InterfaceSettingsPatch, JsRuntimeChoice, ListColumn, ListOrder, ListSort, MediaSettings,
    MediaSettingsPatch, NamedProxy, PlaylistPolicy, Priority, ProxyChange, ProxyChoice, ResourceMode,
    Settings, SettingsClear, SettingsPatch, Theme,
};
use rusqlite::Connection;

use crate::{Database, DownloadPatch, Durability, NewDownload, RequestedBy, SourceKind, StorageError};

fn scratch_database() -> (test_support::TempDir, PathBuf) {
    let folder = test_support::scratch_dir();
    let path = folder.path().join("test.sqlite3");
    (folder, path)
}

/// Opens the file directly, outside the crate's own threads, to inspect or change it.
fn raw(path: &Path) -> Connection {
    Connection::open(path).unwrap()
}

/// What an engine does that has been told nothing, as whoever runs it says.
fn told_nothing() -> Settings {
    Settings {
        general: GeneralSettings::default(),
        engine: Some(EngineSettings {
            mode: ResourceMode::Balanced,
            download_folder: None,
            proxy: ProxyChoice::None,
            changed_source: ChangedSource::StartOver,
            max_active_downloads: None,
            max_connections_per_download: None,
            history: HistoryRetention::default(),
            snapshots: true,
            background: false,
            speed_limit: None,
        }),
        interface: None,
        in_force: None,
        browser: None,
        media: None,
    }
}

/// A patch for the engine alone.
fn for_the_engine(engine: EngineSettingsPatch) -> SettingsPatch {
    SettingsPatch {
        general: None,
        engine: Some(engine),
        interface: None,
        browser: None,
        media: None,
    }
}

/// A proxy at `address`, with these hosts reached without it and nothing said of a sign-in.
fn named(address: &str, exceptions: &str) -> ProxyChange {
    ProxyChange::Named(NamedProxy {
        address: address.to_owned(),
        exceptions: Some(exceptions.to_owned()),
        credentials: None,
    })
}

/// The rows of `settings` as they are stored, in the order of their keys.
fn rows(path: &Path) -> Vec<(String, String)> {
    let connection = raw(path);
    let mut statement = connection
        .prepare("SELECT key, value FROM settings ORDER BY key")
        .unwrap();
    statement
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect()
}

/// Writes a row of `settings` as no build of this program writes it.
fn write_row(path: &Path, key: &str, value: &str) {
    raw(path)
        .execute(
            "INSERT INTO settings (key, value, updated_at) VALUES (?1, ?2, 0)
             ON CONFLICT (key) DO UPDATE SET value = excluded.value",
            [key, value],
        )
        .unwrap();
}

async fn engine_of(database: &Database, defaults: Settings) -> EngineSettings {
    database
        .load_settings_over(defaults)
        .await
        .unwrap()
        .engine
        .expect("the settings of the engine were asked for")
}

#[tokio::test]
async fn the_settings_of_the_engine_are_what_is_stored_and_for_the_rest_what_holds_by_default() {
    let (_folder, path) = scratch_database();
    let database = Database::open(&path).unwrap();

    // Nothing is stored: what holds is what whoever runs the engine says.
    assert_eq!(
        database.load_settings_over(told_nothing()).await.unwrap(),
        told_nothing()
    );
    assert!(rows(&path).is_empty());
    // Whoever runs no engine asks for no settings of one, and is given none.
    assert_eq!(database.load_settings().await.unwrap(), Settings::default());

    let everything = SettingsPatch {
        general: Some(GeneralSettingsPatch {
            theme: Some(Theme::Dark),
            close_button: None,
        }),
        engine: Some(EngineSettingsPatch {
            mode: Some(ResourceMode::Economy),
            download_folder: Some("D:\\Downloads".to_owned()),
            proxy: Some(named("http://proxy.example:3128", "localhost, .example.org")),
            changed_source: Some(ChangedSource::Ask),
            max_active_downloads: Some(2),
            max_connections_per_download: Some(4),
            history: Some(HistoryRetention {
                days: 7,
                entries: 500,
            }),
            snapshots: Some(false),
            background: Some(true),
            clear: None,
            speed_limit: None,
        }),
        interface: None,
        browser: None,
        media: None,
    };
    let written = database
        .update_settings_over(everything, told_nothing())
        .await
        .unwrap();
    let expected = Settings {
        general: GeneralSettings {
            theme: Theme::Dark,
            ..GeneralSettings::default()
        },
        engine: Some(EngineSettings {
            mode: ResourceMode::Economy,
            download_folder: Some("D:\\Downloads".to_owned()),
            proxy: ProxyChoice::Named {
                address: "http://proxy.example:3128".to_owned(),
                exceptions: "localhost, .example.org".to_owned(),
                credentials_stored: false,
            },
            changed_source: ChangedSource::Ask,
            max_active_downloads: Some(2),
            max_connections_per_download: Some(4),
            history: HistoryRetention {
                days: 7,
                entries: 500,
            },
            snapshots: false,
            background: true,
            speed_limit: None,
        }),
        interface: None,
        in_force: None,
        browser: None,
        media: None,
    };
    assert_eq!(written, expected);

    // One row for each setting, each a small JSON value under the name of its setting.
    assert_eq!(
        rows(&path),
        [
            ("engine.background", "true"),
            ("engine.changed_source", r#""ask""#),
            ("engine.download_folder", r#""D:\\Downloads""#),
            ("engine.history", r#"{"days":7,"entries":500}"#),
            ("engine.max_active_downloads", "2"),
            ("engine.max_connections_per_download", "4"),
            ("engine.mode", r#""economy""#),
            (
                "engine.proxy",
                r#"{"kind":"named","address":"http://proxy.example:3128","exceptions":"localhost, .example.org"}"#
            ),
            ("engine.snapshots", "false"),
            ("general.theme", r#""dark""#),
        ]
        .map(|(key, value)| (key.to_owned(), value.to_owned()))
    );

    // They outlast the database being closed, and are read over whatever holds by default.
    database.close();
    let database = Database::open(&path).unwrap();
    assert_eq!(
        database.load_settings_over(told_nothing()).await.unwrap(),
        expected
    );
    let other_defaults = Settings {
        general: GeneralSettings::default(),
        engine: Some(EngineSettings {
            mode: ResourceMode::Performance,
            download_folder: Some("/home/me/Downloads".to_owned()),
            proxy: ProxyChoice::System,
            changed_source: ChangedSource::StartOver,
            max_active_downloads: Some(5),
            max_connections_per_download: Some(1),
            history: HistoryRetention { days: 1, entries: 1 },
            snapshots: true,
            background: false,
            speed_limit: None,
        }),
        interface: None,
        in_force: None,
        browser: None,
        media: None,
    };
    assert_eq!(
        database.load_settings_over(other_defaults.clone()).await.unwrap(),
        expected
    );
    // The settings of the window are the same ones for whoever asks for them alone.
    assert_eq!(
        database.load_settings().await.unwrap(),
        Settings {
            general: expected.general,
            engine: None,
            interface: None,
            in_force: None,
            browser: None,
            media: None,
        }
    );

    // What is taken away has no row any more, and is what holds by default again: by these
    // defaults, or by those.
    let taken_away = for_the_engine(EngineSettingsPatch {
        clear: Some(vec![
            SettingsClear::DownloadFolder,
            SettingsClear::MaxActiveDownloads,
            SettingsClear::MaxConnectionsPerDownload,
        ]),
        ..EngineSettingsPatch::default()
    });
    let cleared = database
        .update_settings_over(taken_away, told_nothing())
        .await
        .unwrap()
        .engine
        .unwrap();
    assert_eq!(
        (
            cleared.download_folder.as_deref(),
            cleared.max_active_downloads,
            cleared.max_connections_per_download
        ),
        (None, None, None)
    );
    let over_the_others = engine_of(&database, other_defaults).await;
    assert_eq!(
        (
            over_the_others.download_folder.as_deref(),
            over_the_others.max_active_downloads,
            over_the_others.max_connections_per_download
        ),
        (Some("/home/me/Downloads"), Some(5), Some(1))
    );
    // The rest is as it was stored.
    assert_eq!(over_the_others.mode, ResourceMode::Economy);
    assert_eq!(over_the_others.changed_source, ChangedSource::Ask);
    let keys: Vec<String> = rows(&path).into_iter().map(|(key, _)| key).collect();
    assert_eq!(
        keys,
        [
            "engine.background",
            "engine.changed_source",
            "engine.history",
            "engine.mode",
            "engine.proxy",
            "engine.snapshots",
            "general.theme"
        ]
    );
}

#[tokio::test]
async fn a_patch_for_the_engine_changes_only_what_it_names() {
    let (_folder, path) = scratch_database();
    let database = Database::open(&path).unwrap();
    let update = |engine: EngineSettingsPatch| {
        let database = &database;
        async move {
            database
                .update_settings_over(for_the_engine(engine), told_nothing())
                .await
                .unwrap()
                .engine
                .unwrap()
        }
    };

    let first = update(EngineSettingsPatch {
        mode: Some(ResourceMode::Performance),
        max_active_downloads: Some(3),
        ..EngineSettingsPatch::default()
    })
    .await;
    assert_eq!(
        (first.mode, first.max_active_downloads),
        (ResourceMode::Performance, Some(3))
    );

    let second = update(EngineSettingsPatch {
        changed_source: Some(ChangedSource::Ask),
        ..EngineSettingsPatch::default()
    })
    .await;
    assert_eq!(
        second,
        EngineSettings {
            changed_source: ChangedSource::Ask,
            ..first.clone()
        }
    );

    // Each way of the connections is one row, written over the one before.
    for (change, choice, stored) in [
        (ProxyChange::System, ProxyChoice::System, r#"{"kind":"system"}"#),
        (
            named("socks5://127.0.0.1:1080", ""),
            ProxyChoice::Named {
                address: "socks5://127.0.0.1:1080".to_owned(),
                exceptions: String::new(),
                credentials_stored: false,
            },
            r#"{"kind":"named","address":"socks5://127.0.0.1:1080","exceptions":""}"#,
        ),
        (ProxyChange::None, ProxyChoice::None, r#"{"kind":"none"}"#),
    ] {
        let after = update(EngineSettingsPatch {
            proxy: Some(change),
            ..EngineSettingsPatch::default()
        })
        .await;
        assert_eq!(
            after,
            EngineSettings {
                proxy: choice,
                ..second.clone()
            }
        );
        let proxy: Vec<String> = rows(&path)
            .into_iter()
            .filter(|(key, _)| key == "engine.proxy")
            .map(|(_, value)| value)
            .collect();
        assert_eq!(proxy, [stored]);
    }
    // A proxy that is named without a list has an empty one.
    let without_a_list = update(EngineSettingsPatch {
        proxy: Some(ProxyChange::Named(NamedProxy {
            address: "http://proxy.example:8080".to_owned(),
            exceptions: None,
            credentials: None,
        })),
        ..EngineSettingsPatch::default()
    })
    .await;
    assert_eq!(
        without_a_list.proxy,
        ProxyChoice::Named {
            address: "http://proxy.example:8080".to_owned(),
            exceptions: String::new(),
            credentials_stored: false,
        }
    );

    // A patch that names nothing writes nothing.
    let before = rows(&path);
    let unchanged = database
        .update_settings_over(SettingsPatch::default(), told_nothing())
        .await
        .unwrap();
    assert_eq!(unchanged.engine, Some(without_a_list));
    assert_eq!(rows(&path), before);
}

#[tokio::test]
async fn a_row_that_cannot_be_read_or_is_outside_its_range_is_what_holds_by_default() {
    let (_folder, path) = scratch_database();
    let database = Database::open(&path).unwrap();
    database
        .update_settings_over(
            for_the_engine(EngineSettingsPatch {
                changed_source: Some(ChangedSource::Ask),
                ..EngineSettingsPatch::default()
            }),
            told_nothing(),
        )
        .await
        .unwrap();
    database.close();

    // Rows as no build of this program writes them: words it does not have, numbers outside
    // their range, a value of the wrong kind, and a proxy that names no address.
    for (key, value) in [
        ("engine.mode", r#""turbo""#),
        ("engine.download_folder", "17"),
        ("engine.proxy", r#"{"kind":"named","exceptions":"localhost"}"#),
        ("engine.max_active_downloads", "0"),
        ("engine.max_connections_per_download", "17"),
        ("engine.history", r#"{"days":0,"entries":5}"#),
        ("engine.snapshots", r#""daily""#),
        ("engine.background", r#""later""#),
        // A key of a build to come.
        ("engine.something_new", r#"{"of":"tomorrow"}"#),
    ] {
        write_row(&path, key, value);
    }
    let database = Database::open(&path).unwrap();
    let read = engine_of(&database, told_nothing()).await;
    assert_eq!(
        read,
        EngineSettings {
            // The one row that is as it should be is read.
            changed_source: ChangedSource::Ask,
            ..told_nothing().engine.unwrap()
        }
    );

    for (key, value) in [
        ("engine.download_folder", r#""""#),
        ("engine.proxy", r#""direct""#),
        ("engine.max_active_downloads", "6"),
        ("engine.max_connections_per_download", "0"),
        ("engine.history", r#"{"days":30,"entries":1000001}"#),
        ("engine.changed_source", "null"),
        // Whether snapshots are made is yes or no: a number is neither. The same for whether
        // the engine keeps downloading after the program is quit.
        ("engine.snapshots", "0"),
        ("engine.background", "1"),
    ] {
        write_row(&path, key, value);
    }
    assert_eq!(
        engine_of(&database, told_nothing()).await,
        told_nothing().engine.unwrap()
    );
    // The largest that are taken are taken.
    for (key, value) in [
        ("engine.max_active_downloads", "5"),
        ("engine.max_connections_per_download", "16"),
        ("engine.history", r#"{"days":3650,"entries":0}"#),
        ("engine.snapshots", "false"),
        ("engine.background", "true"),
    ] {
        write_row(&path, key, value);
    }
    let read = engine_of(&database, told_nothing()).await;
    assert_eq!(
        (
            read.max_active_downloads,
            read.max_connections_per_download,
            read.history,
            read.snapshots,
            read.background
        ),
        (
            Some(5),
            Some(16),
            HistoryRetention {
                days: 3650,
                entries: 0
            },
            false,
            true
        )
    );

    // A write leaves alone what it does not know: the row of the build to come is still there.
    database
        .update_settings_over(
            for_the_engine(EngineSettingsPatch {
                mode: Some(ResourceMode::Economy),
                ..EngineSettingsPatch::default()
            }),
            told_nothing(),
        )
        .await
        .unwrap();
    assert!(rows(&path).contains(&(
        "engine.something_new".to_owned(),
        r#"{"of":"tomorrow"}"#.to_owned()
    )));
    assert_eq!(
        engine_of(&database, told_nothing()).await.mode,
        ResourceMode::Economy
    );
}

#[tokio::test]
async fn a_value_longer_than_its_row_takes_is_refused_and_nothing_of_the_patch_is_written() {
    let (_folder, path) = scratch_database();
    let database = Database::open(&path).unwrap();
    // A text that is written with two bytes for each of its characters: 33,000 of them are
    // more than the 65,536 bytes a row takes.
    let folder = "\"".repeat(33_000);
    let patch = SettingsPatch {
        general: Some(GeneralSettingsPatch {
            theme: Some(Theme::Dark),
            close_button: None,
        }),
        engine: Some(EngineSettingsPatch {
            mode: Some(ResourceMode::Economy),
            download_folder: Some(folder),
            ..EngineSettingsPatch::default()
        }),
        interface: None,
        browser: None,
        media: None,
    };
    let refused = database
        .update_settings_over(patch, told_nothing())
        .await
        .unwrap_err();
    assert!(
        matches!(
            refused,
            StorageError::TooLong {
                column: "engine.download_folder",
                limit: 65_536,
                length: 66_002
            }
        ),
        "{refused}"
    );
    assert!(rows(&path).is_empty());
    assert_eq!(
        database.load_settings_over(told_nothing()).await.unwrap(),
        told_nothing()
    );

    // The longest that fits is written.
    let fits = "x".repeat(65_534);
    let written = database
        .update_settings_over(
            for_the_engine(EngineSettingsPatch {
                download_folder: Some(fits.clone()),
                ..EngineSettingsPatch::default()
            }),
            told_nothing(),
        )
        .await
        .unwrap();
    assert_eq!(written.engine.unwrap().download_folder, Some(fits));
}

#[tokio::test]
async fn without_a_key_no_user_and_no_password_of_a_proxy_is_stored_and_nothing_of_the_patch_is_written() {
    let (_folder, path) = scratch_database();
    let database = Database::open(&path).unwrap();
    assert!(!database.has_key());

    let patch = SettingsPatch {
        general: Some(GeneralSettingsPatch {
            theme: Some(Theme::Light),
            close_button: None,
        }),
        engine: Some(EngineSettingsPatch {
            mode: Some(ResourceMode::Economy),
            proxy: Some(ProxyChange::Named(NamedProxy {
                address: "http://proxy.example:3128".to_owned(),
                exceptions: None,
                credentials: Some(GivenCredentials {
                    user: "canary-user-1d7e".to_owned(),
                    password: "canary-password-83b2".to_owned(),
                }),
            })),
            ..EngineSettingsPatch::default()
        }),
        interface: None,
        browser: None,
        media: None,
    };
    let refused = database
        .update_settings_over(patch, told_nothing())
        .await
        .unwrap_err();
    assert!(matches!(refused, StorageError::NoKey), "{refused}");
    // Neither the secret nor any setting of the patch: all of it is written, or none.
    assert!(rows(&path).is_empty());
    let secrets: i64 = raw(&path)
        .query_row("SELECT count(*) FROM engine_secrets", [], |row| row.get(0))
        .unwrap();
    assert_eq!(secrets, 0);
    assert_eq!(
        database.load_settings_over(told_nothing()).await.unwrap(),
        told_nothing()
    );

    // The same proxy without a sign-in is a setting like any other, and is stored.
    let stored = database
        .update_settings_over(
            for_the_engine(EngineSettingsPatch {
                proxy: Some(named("http://proxy.example:3128", "")),
                ..EngineSettingsPatch::default()
            }),
            told_nothing(),
        )
        .await
        .unwrap();
    assert_eq!(
        stored.engine.unwrap().proxy,
        ProxyChoice::Named {
            address: "http://proxy.example:3128".to_owned(),
            exceptions: String::new(),
            credentials_stored: false,
        }
    );
}

#[tokio::test]
async fn the_downloads_that_wait_for_one_answer_are_found_together() {
    let (_folder, path) = scratch_database();
    let database = Database::open(&path).unwrap();
    let mut ids = Vec::new();
    for (name, priority) in [
        ("a", Priority::Normal),
        ("b", Priority::High),
        ("c", Priority::Low),
        ("d", Priority::Normal),
        ("e", Priority::Normal),
    ] {
        let id = database
            .add_download(NewDownload {
                url: format!("https://files.example/{name}"),
                wanted_name: None,
                name_from_address: None,
                destination: "C:\\Downloads".to_owned(),
                requested_by: RequestedBy::Typed,
                referrer: None,
                conflict_policy: ConflictPolicy::Ask,
                expected_digest: None,
                size_cap: None,
                max_connections: None,
                speed_limit: None,
                priority,
                paused: false,
                queue: None,
                category: None,
                browser: None,
                source_kind: SourceKind::Http,
            })
            .await
            .unwrap();
        ids.push(id);
    }
    let waits = |attention: AttentionKind, error: ErrorCode| {
        DownloadPatch::new()
            .status(DownloadState::NeedsAttention)
            .error(Some((error, "it waits")))
            .attention(Some(attention))
    };
    database
        .update_downloads(
            vec![
                // A proxy asked the first, the second and the fifth for a sign-in.
                (
                    ids[0],
                    waits(AttentionKind::Credentials, ErrorCode::ProxyAuthRequired),
                ),
                (
                    ids[1],
                    waits(AttentionKind::Credentials, ErrorCode::ProxyAuthRequired),
                ),
                // A server asked the third: the same kind of wait, for another party.
                (ids[2], waits(AttentionKind::Credentials, ErrorCode::AuthRequired)),
                // The fourth waits for something else.
                (
                    ids[3],
                    waits(AttentionKind::ProxySetting, ErrorCode::ProxySetting),
                ),
                (
                    ids[4],
                    waits(AttentionKind::Credentials, ErrorCode::ProxyAuthRequired),
                ),
            ],
            Durability::Full,
        )
        .await
        .unwrap();
    // The fifth was asked by a proxy and waits no longer: it failed since.
    database
        .update_download(
            ids[4],
            DownloadPatch::new().status(DownloadState::Failed),
            Durability::Full,
        )
        .await
        .unwrap();

    assert_eq!(
        database
            .downloads_waiting_for(AttentionKind::Credentials, ErrorCode::ProxyAuthRequired)
            .await
            .unwrap(),
        [(ids[0], Priority::Normal), (ids[1], Priority::High)]
    );
    assert_eq!(
        database
            .downloads_waiting_for(AttentionKind::Credentials, ErrorCode::AuthRequired)
            .await
            .unwrap(),
        [(ids[2], Priority::Low)]
    );
    assert!(
        database
            .downloads_waiting_for(AttentionKind::DiskFull, ErrorCode::DiskFull)
            .await
            .unwrap()
            .is_empty()
    );
}

/// What needs the cipher: the user and the password of the proxy.
mod with_a_key {
    use super::*;
    use crate::secret_tests::{folder_holds, key, open_with, sealed_rows};
    use crate::{Credentials, EngineSecret};

    // Values that exist nowhere but in these tests, so that finding one anywhere says where it
    // went.
    const USER: &str = "canary-user-4b6f";
    const PASSWORD: &str = "canary-password-c2a9";
    const ADDRESS: &str = "http://proxy.example:3128";

    fn sign_in(user: &str, password: &str) -> Option<GivenCredentials> {
        Some(GivenCredentials {
            user: user.to_owned(),
            password: password.to_owned(),
        })
    }

    /// A patch that names the proxy at `address`, with this sign-in or with nothing said of one.
    fn proxy_at(address: &str, credentials: Option<GivenCredentials>) -> SettingsPatch {
        for_the_engine(EngineSettingsPatch {
            proxy: Some(ProxyChange::Named(NamedProxy {
                address: address.to_owned(),
                exceptions: None,
                credentials,
            })),
            ..EngineSettingsPatch::default()
        })
    }

    /// Whether the settings say that a sign-in is stored for the proxy that is named.
    fn says_stored(settings: &Settings) -> bool {
        matches!(
            settings.engine.as_ref().map(|engine| &engine.proxy),
            Some(ProxyChoice::Named {
                credentials_stored: true,
                ..
            })
        )
    }

    async fn opened(database: &Database) -> Option<Credentials> {
        database.engine_secret(EngineSecret::Proxy).await.unwrap()
    }

    #[tokio::test]
    async fn the_user_and_the_password_of_the_proxy_are_sealed_beside_the_settings_and_never_in_them() {
        let (folder, path) = scratch_database();
        let key = key(7);
        let database = open_with(&path, &key);

        let written = database
            .update_settings_over(proxy_at(ADDRESS, sign_in(USER, PASSWORD)), told_nothing())
            .await
            .unwrap();
        // The settings say that a sign-in is stored, and nothing of it.
        assert_eq!(
            written.engine.as_ref().unwrap().proxy,
            ProxyChoice::Named {
                address: ADDRESS.to_owned(),
                exceptions: String::new(),
                credentials_stored: true,
            }
        );
        let printed = format!("{written:?} {}", serde_json::to_string(&written).unwrap());
        assert!(
            !printed.contains(USER) && !printed.contains(PASSWORD),
            "{printed}"
        );

        // The row of the proxy holds the proxy. No row of `settings` holds anything else of it.
        assert_eq!(
            rows(&path),
            [(
                "engine.proxy".to_owned(),
                r#"{"kind":"named","address":"http://proxy.example:3128","exceptions":""}"#.to_owned()
            )]
        );
        // The sign-in is one sealed row under the name of the secret: a nonce of twelve bytes,
        // and the two fields with their five bytes of form and lengths and the tag of sixteen.
        assert_eq!(
            sealed_rows(&path, "engine_secrets", "name"),
            [("proxy".to_owned(), 12, 5 + USER.len() + PASSWORD.len() + 16)]
        );
        assert_eq!(opened(&database).await, Some(Credentials::new(USER, PASSWORD)));

        // While the database is open, with its log beside it, and after it was closed: no file
        // of its folder holds the user, the password or the key.
        for needle in [USER.as_bytes(), PASSWORD.as_bytes(), key.expose().as_slice()] {
            assert!(!folder_holds(folder.path(), needle));
        }
        // What the test looks for is there to be found: the address of the proxy is.
        assert!(folder_holds(folder.path(), b"proxy.example"));
        database.close();
        for needle in [USER.as_bytes(), PASSWORD.as_bytes(), key.expose().as_slice()] {
            assert!(!folder_holds(folder.path(), needle));
        }

        // The next run, with the same key, is told that it is stored, and opens it.
        let database = open_with(&path, &key);
        assert!(says_stored(
            &database.load_settings_over(told_nothing()).await.unwrap()
        ));
        assert_eq!(opened(&database).await, Some(Credentials::new(USER, PASSWORD)));
    }

    #[tokio::test]
    async fn the_sign_in_of_the_proxy_stays_with_its_proxy_and_goes_when_the_proxy_does() {
        let (_folder, path) = scratch_database();
        let database = open_with(&path, &key(8));
        let update = |patch: SettingsPatch| {
            let database = &database;
            async move {
                database
                    .update_settings_over(patch, told_nothing())
                    .await
                    .unwrap()
            }
        };
        let rows_of_secrets = || sealed_rows(&path, "engine_secrets", "name").len();
        let given = || sign_in(USER, PASSWORD);

        assert!(says_stored(&update(proxy_at(ADDRESS, given())).await));

        // The same proxy is named again, with another list and no word of a sign-in: it stays.
        let same_proxy = for_the_engine(EngineSettingsPatch {
            proxy: Some(named(ADDRESS, "localhost")),
            ..EngineSettingsPatch::default()
        });
        assert!(says_stored(&update(same_proxy).await));
        // A patch that says nothing of the proxy leaves it too.
        let something_else = for_the_engine(EngineSettingsPatch {
            mode: Some(ResourceMode::Economy),
            ..EngineSettingsPatch::default()
        });
        assert!(says_stored(&update(something_else).await));
        assert_eq!(opened(&database).await, Some(Credentials::new(USER, PASSWORD)));

        // Another sign-in for the same proxy takes the place of the first: one row, as before.
        assert!(says_stored(
            &update(proxy_at(ADDRESS, sign_in("other-user", "other-password"))).await
        ));
        assert_eq!(rows_of_secrets(), 1);
        assert_eq!(
            opened(&database).await,
            Some(Credentials::new("other-user", "other-password"))
        );

        // A proxy at another address is another proxy: what was given for the first goes.
        let another = update(proxy_at("http://other.example:3128", None)).await;
        assert!(!says_stored(&another));
        assert_eq!(rows_of_secrets(), 0);
        assert_eq!(opened(&database).await, None);

        // And it goes when no proxy is named any more, whichever way is taken instead.
        for instead in [ProxyChange::None, ProxyChange::System] {
            assert!(says_stored(&update(proxy_at(ADDRESS, given())).await));
            let without = update(for_the_engine(EngineSettingsPatch {
                proxy: Some(instead.clone()),
                ..EngineSettingsPatch::default()
            }))
            .await;
            assert!(!says_stored(&without), "{instead:?}");
            assert_eq!(rows_of_secrets(), 0, "{instead:?}");
            // Naming the proxy again does not bring back what went.
            assert!(!says_stored(&update(proxy_at(ADDRESS, None)).await));
        }

        // Taken away by name, it goes and the proxy stays: whether the patch names the proxy
        // again or says nothing of it.
        for names_the_proxy in [false, true] {
            assert!(says_stored(&update(proxy_at(ADDRESS, given())).await));
            let taken_away = for_the_engine(EngineSettingsPatch {
                proxy: names_the_proxy.then(|| named(ADDRESS, "")),
                clear: Some(vec![SettingsClear::ProxyCredentials]),
                ..EngineSettingsPatch::default()
            });
            let after = update(taken_away).await;
            assert_eq!(
                after.engine.unwrap().proxy,
                ProxyChoice::Named {
                    address: ADDRESS.to_owned(),
                    exceptions: String::new(),
                    credentials_stored: false,
                },
                "{names_the_proxy}"
            );
            assert_eq!(rows_of_secrets(), 0);
        }

        // A patch that is not written changes nothing of the sign-in either: the secret and
        // the settings are one transaction.
        assert!(says_stored(&update(proxy_at(ADDRESS, given())).await));
        let too_long = for_the_engine(EngineSettingsPatch {
            proxy: Some(ProxyChange::None),
            download_folder: Some("\"".repeat(33_000)),
            ..EngineSettingsPatch::default()
        });
        let refused = database
            .update_settings_over(too_long, told_nothing())
            .await
            .unwrap_err();
        assert!(matches!(refused, StorageError::TooLong { .. }), "{refused}");
        assert!(says_stored(
            &database.load_settings_over(told_nothing()).await.unwrap()
        ));
        assert_eq!(opened(&database).await, Some(Credentials::new(USER, PASSWORD)));
    }

    #[tokio::test]
    async fn a_sign_in_that_no_key_opens_is_said_to_be_stored_until_it_is_let_go_of() {
        let (_folder, path) = scratch_database();
        let database = open_with(&path, &key(9));
        database
            .update_settings_over(proxy_at(ADDRESS, sign_in(USER, PASSWORD)), told_nothing())
            .await
            .unwrap();
        database.close();

        // The next run has no key: the row is there, and nobody can read it.
        let database = Database::open(&path).unwrap();
        assert!(says_stored(
            &database.load_settings_over(told_nothing()).await.unwrap()
        ));
        // What nobody can read is removed by whoever starts the engine. From then on the
        // settings say that nothing is stored, and the proxy is still the one that was named.
        let forgotten = database.forget_secrets().await.unwrap();
        assert_eq!(forgotten.engine, ["proxy"]);
        let after = database.load_settings_over(told_nothing()).await.unwrap();
        assert_eq!(
            after.engine.unwrap().proxy,
            ProxyChoice::Named {
                address: ADDRESS.to_owned(),
                exceptions: String::new(),
                credentials_stored: false,
            }
        );

        // Under another key the row does not open, and asking for it removes it.
        let database_with_a_key = {
            database.close();
            open_with(&path, &key(9))
        };
        database_with_a_key
            .update_settings_over(proxy_at(ADDRESS, sign_in(USER, PASSWORD)), told_nothing())
            .await
            .unwrap();
        database_with_a_key.close();
        let database = open_with(&path, &key(10));
        assert_eq!(opened(&database).await, None);
        assert!(!says_stored(
            &database.load_settings_over(told_nothing()).await.unwrap()
        ));
    }
}

// ---------------------------------------------------------------------------------------------
// What the interface remembers (docs/phase-5b-plan.md, section 4.9)
// ---------------------------------------------------------------------------------------------

/// A patch for what the interface remembers alone.
fn for_the_interface(interface: InterfaceSettingsPatch) -> SettingsPatch {
    SettingsPatch {
        general: None,
        engine: None,
        interface: Some(interface),
        browser: None,
        media: None,
    }
}

fn column(id: ListColumn, width: u32, shown: bool) -> ColumnSetting {
    ColumnSetting { id, width, shown }
}

#[tokio::test]
async fn what_the_interface_remembers_is_stored_in_rows_of_its_own_and_left_out_until_then() {
    let (_folder, path) = scratch_database();
    let database = Database::open(&path).unwrap();

    // Nothing is remembered: nothing is said of it, whoever asks, and no row is there.
    assert_eq!(database.load_settings().await.unwrap().interface, None);
    assert_eq!(
        database
            .load_settings_over(told_nothing())
            .await
            .unwrap()
            .interface,
        None
    );

    let columns = vec![
        column(ListColumn::Name, 320, true),
        column(ListColumn::Size, 96, true),
        column(ListColumn::TimeLeft, 80, false),
    ];
    let written = database
        .update_settings_over(
            for_the_interface(InterfaceSettingsPatch {
                columns: Some(columns.clone()),
                sort: Some(ListSort::Completed),
                ..InterfaceSettingsPatch::default()
            }),
            told_nothing(),
        )
        .await
        .unwrap();
    let remembered = InterfaceSettings {
        columns: Some(columns.clone()),
        sort: Some(ListSort::Completed),
        ..InterfaceSettings::default()
    };
    assert_eq!(written.interface, Some(remembered.clone()));
    // Nothing else changed by it: the settings of the engine are what holds by default.
    assert_eq!(written.engine, told_nothing().engine);
    assert_eq!(written.general, GeneralSettings::default());

    // One row for each part, each a small JSON value of words and numbers.
    assert_eq!(
        rows(&path),
        [
            (
                "interface.columns",
                concat!(
                    r#"[{"id":"name","width":320,"shown":true},{"id":"size","width":96,"shown":true},"#,
                    r#"{"id":"time_left","width":80,"shown":false}]"#
                )
            ),
            ("interface.sort", r#""completed""#),
        ]
        .map(|(key, value)| (key.to_owned(), value.to_owned()))
    );

    // A part that a patch does not name stays as it is, and one it names is replaced as a
    // whole.
    let written = database
        .update_settings_over(
            for_the_interface(InterfaceSettingsPatch {
                order: Some(ListOrder::Descending),
                ..InterfaceSettingsPatch::default()
            }),
            told_nothing(),
        )
        .await
        .unwrap();
    assert_eq!(
        written.interface,
        Some(InterfaceSettings {
            order: Some(ListOrder::Descending),
            ..remembered.clone()
        })
    );
    let narrower = vec![column(ListColumn::Address, 40, true)];
    let written = database
        .update_settings_over(
            for_the_interface(InterfaceSettingsPatch {
                columns: Some(narrower.clone()),
                ..InterfaceSettingsPatch::default()
            }),
            told_nothing(),
        )
        .await
        .unwrap();
    assert_eq!(
        written.interface.as_ref().unwrap().columns,
        Some(narrower.clone())
    );

    // It outlasts the database being closed, for whoever asks, with a part for the engine or
    // without one.
    database.close();
    let database = Database::open(&path).unwrap();
    let after_a_restart = InterfaceSettings {
        columns: Some(narrower),
        sort: Some(ListSort::Completed),
        order: Some(ListOrder::Descending),
        ..InterfaceSettings::default()
    };
    assert_eq!(
        database.load_settings().await.unwrap().interface,
        Some(after_a_restart.clone())
    );
    assert_eq!(
        database
            .load_settings_over(told_nothing())
            .await
            .unwrap()
            .interface,
        Some(after_a_restart.clone())
    );

    // A list of no columns remembers none: its row goes, and the rest stays.
    let written = database
        .update_settings_over(
            for_the_interface(InterfaceSettingsPatch {
                columns: Some(Vec::new()),
                ..InterfaceSettingsPatch::default()
            }),
            told_nothing(),
        )
        .await
        .unwrap();
    assert_eq!(
        written.interface,
        Some(InterfaceSettings {
            columns: None,
            ..after_a_restart
        })
    );
    assert_eq!(
        rows(&path),
        [
            ("interface.order", r#""descending""#),
            ("interface.sort", r#""completed""#),
        ]
        .map(|(key, value)| (key.to_owned(), value.to_owned()))
    );

    // A patch that names a part of the window, of the engine and of the interface is one
    // write: all of it is there afterwards.
    let all_three = SettingsPatch {
        general: Some(GeneralSettingsPatch {
            theme: Some(Theme::Light),
            close_button: None,
        }),
        engine: Some(EngineSettingsPatch {
            mode: Some(ResourceMode::Performance),
            ..EngineSettingsPatch::default()
        }),
        interface: Some(InterfaceSettingsPatch {
            sort: Some(ListSort::Name),
            ..InterfaceSettingsPatch::default()
        }),
        browser: None,
        media: None,
    };
    let written = database
        .update_settings_over(all_three, told_nothing())
        .await
        .unwrap();
    assert_eq!(written.general.theme, Theme::Light);
    assert_eq!(written.engine.unwrap().mode, ResourceMode::Performance);
    assert_eq!(written.interface.unwrap().sort, Some(ListSort::Name));
}

/// Phase 6, subphase 6F (docs/phase-6-plan.md, section 4.9): the last limit the user turned
/// on, and whether the groups of the queues are shown, are two rows more of the interface's,
/// written as the three of Phase 5B are and read back after a restart.
#[tokio::test]
async fn the_last_limit_and_the_groups_of_the_queues_are_remembered_for_the_interface() {
    let (_folder, path) = scratch_database();
    let database = Database::open(&path).unwrap();
    let written = database
        .update_settings_over(
            for_the_interface(InterfaceSettingsPatch {
                limit_last: Some(2 * 1024 * 1024),
                groups: Some(false),
                ..InterfaceSettingsPatch::default()
            }),
            told_nothing(),
        )
        .await
        .unwrap();
    let remembered = InterfaceSettings {
        limit_last: Some(2 * 1024 * 1024),
        groups: Some(false),
        ..InterfaceSettings::default()
    };
    assert_eq!(written.interface, Some(remembered.clone()));
    assert_eq!(
        rows(&path),
        [("interface.groups", "false"), ("interface.limit_last", "2097152"),]
            .map(|(key, value)| (key.to_owned(), value.to_owned()))
    );
    // Each is replaced by itself and leaves the other as it is.
    let written = database
        .update_settings_over(
            for_the_interface(InterfaceSettingsPatch {
                groups: Some(true),
                ..InterfaceSettingsPatch::default()
            }),
            told_nothing(),
        )
        .await
        .unwrap();
    assert_eq!(
        written.interface,
        Some(InterfaceSettings {
            groups: Some(true),
            ..remembered.clone()
        })
    );
    database.close();
    let database = Database::open(&path).unwrap();
    assert_eq!(
        database.load_settings().await.unwrap().interface,
        Some(InterfaceSettings {
            groups: Some(true),
            ..remembered
        })
    );
    // A last limit that is outside the range of a limit, as another build may have written
    // it, is not taken; the groups beside it are read.
    for strange in ["8191", "1099511627777", "-1", r#""fast""#] {
        write_row(&path, "interface.limit_last", strange);
        assert_eq!(
            database.load_settings().await.unwrap().interface,
            Some(InterfaceSettings {
                groups: Some(true),
                ..InterfaceSettings::default()
            }),
            "{strange}"
        );
    }
}

#[tokio::test]
async fn what_the_browser_is_held_to_is_stored_in_two_rows_and_read_where_the_defaults_ask_for_it() {
    let (_folder, path) = scratch_database();
    let database = Database::open(&path).unwrap();
    // Whoever serves a browser says what holds for a setting that was never set.
    let with_a_browser = Settings {
        browser: Some(BrowserSettings::default()),
        media: None,
        ..told_nothing()
    };
    let rules = BrowserRules {
        file_types: vec!["zip".to_owned(), "iso".to_owned()],
        min_size: Some(1024),
        excluded_sites: vec!["example.net".to_owned()],
        private_windows: true,
        local_network: true,
    };
    let written = database
        .update_settings_over(
            SettingsPatch {
                general: None,
                engine: None,
                interface: None,
                browser: Some(BrowserSettingsPatch {
                    enabled: Some(false),
                    rules: Some(rules.clone()),
                }),
                media: None,
            },
            with_a_browser.clone(),
        )
        .await
        .unwrap();
    assert_eq!(
        written.browser,
        Some(BrowserSettings {
            enabled: false,
            rules: rules.clone()
        })
    );
    assert_eq!(
        rows(&path),
        [
            ("browser.enabled", "false"),
            (
                "browser.rules",
                r#"{"file_types":["zip","iso"],"min_size":1024,"excluded_sites":["example.net"],"private_windows":true,"local_network":true}"#
            ),
        ]
        .map(|(key, value)| (key.to_owned(), value.to_owned()))
    );
    // Each row is read by itself: the switch alone changes, and the rules stay.
    let written = database
        .update_settings_over(
            SettingsPatch {
                general: None,
                engine: None,
                interface: None,
                browser: Some(BrowserSettingsPatch {
                    enabled: Some(true),
                    rules: None,
                }),
                media: None,
            },
            with_a_browser.clone(),
        )
        .await
        .unwrap();
    assert_eq!(
        written.browser,
        Some(BrowserSettings {
            enabled: true,
            rules: rules.clone()
        })
    );
    // Whoever serves no browser is told nothing of the rows.
    assert_eq!(
        database.load_settings_over(told_nothing()).await.unwrap().browser,
        None
    );
    // Rules outside their limits, as another build may have written them, are not taken; the
    // switch beside them is read.
    write_row(&path, "browser.rules", r#"{"file_types":["ZIP"]}"#);
    assert_eq!(
        database
            .load_settings_over(with_a_browser.clone())
            .await
            .unwrap()
            .browser,
        Some(BrowserSettings::default())
    );
    write_row(&path, "browser.rules", r#"{"private_windows":true}"#);
    assert_eq!(
        database.load_settings_over(with_a_browser).await.unwrap().browser,
        Some(BrowserSettings {
            enabled: true,
            rules: BrowserRules {
                private_windows: true,
                ..BrowserRules::default()
            }
        })
    );
}

#[tokio::test]
async fn what_is_stored_for_the_interface_and_is_not_what_a_request_could_set_is_not_taken() {
    let (_folder, path) = scratch_database();
    let database = Database::open(&path).unwrap();

    // Written by something that is not this build: a column twice, a width outside its
    // range, more columns than the settings hold, a word nobody knows, a value of another
    // kind. Each is passed over, and nothing is made up in its place.
    let seventeen: Vec<String> = (0..17)
        .map(|_| r#"{"id":"name","width":100,"shown":true}"#.to_owned())
        .collect();
    for strange in [
        r#"[{"id":"name","width":100,"shown":true},{"id":"name","width":120,"shown":true}]"#.to_owned(),
        r#"[{"id":"name","width":39,"shown":true}]"#.to_owned(),
        r#"[{"id":"name","width":2001,"shown":true}]"#.to_owned(),
        format!("[{}]", seventeen.join(",")),
        r#"[{"id":"thumbnail","width":100,"shown":true}]"#.to_owned(),
        r#"[{"id":"name","width":100}]"#.to_owned(),
        r#"[]"#.to_owned(),
        r#""name""#.to_owned(),
        "not json".to_owned(),
    ] {
        write_row(&path, "interface.columns", &strange);
        assert_eq!(
            database.load_settings().await.unwrap().interface,
            None,
            "{strange}"
        );
    }
    for (key, strange) in [
        ("interface.sort", r#""speed""#),
        ("interface.sort", "7"),
        ("interface.order", r#""sideways""#),
    ] {
        write_row(&path, key, strange);
        assert_eq!(
            database.load_settings().await.unwrap().interface,
            None,
            "{key} = {strange}"
        );
    }
    // A key of the interface that this build does not know is left alone, as every key is
    // that another build wrote; and what this build knows is read beside it.
    write_row(&path, "interface.zoom", "2");
    write_row(&path, "interface.sort", r#""size""#);
    assert_eq!(
        database.load_settings().await.unwrap().interface,
        Some(InterfaceSettings {
            sort: Some(ListSort::Size),
            ..InterfaceSettings::default()
        })
    );
    assert!(
        rows(&path)
            .iter()
            .any(|(key, value)| key == "interface.zoom" && value == "2")
    );
}

#[tokio::test]
async fn the_settings_of_the_media_manager_are_stored_in_three_rows_and_the_acknowledgement_is_a_moment() {
    let (_folder, path) = scratch_database();
    let database = Database::open(&path).unwrap();
    // Whoever serves the media manager says what holds for a setting that was never set.
    let with_media = Settings {
        media: Some(MediaSettings::default()),
        ..told_nothing()
    };
    let for_the_media = |media: MediaSettingsPatch| SettingsPatch {
        general: None,
        engine: None,
        interface: None,
        browser: None,
        media: Some(media),
    };
    assert_eq!(
        database
            .load_settings_over(with_media.clone())
            .await
            .unwrap()
            .media,
        Some(MediaSettings::default())
    );

    // The acknowledgement is recorded as the moment it was given, by the clock the update
    // was given; the runtime and the policy as their words.
    let before = unix_now();
    let written = database
        .update_settings_over(
            for_the_media(MediaSettingsPatch {
                acknowledged: Some(true),
                js_runtime: Some(JsRuntimeChoice::Node),
                playlist_policy: Some(PlaylistPolicy::AudioOnly),
            }),
            with_media.clone(),
        )
        .await
        .unwrap();
    let media = written.media.unwrap();
    let moment = media.acknowledged.unwrap();
    assert!(moment >= before && moment <= unix_now(), "{moment}");
    assert_eq!(media.js_runtime, JsRuntimeChoice::Node);
    assert_eq!(media.playlist_policy, PlaylistPolicy::AudioOnly);
    assert_eq!(
        rows(&path),
        [
            ("media.acknowledged", moment.to_string().as_str()),
            ("media.js_runtime", r#""node""#),
            ("media.playlist_policy", r#""audio_only""#),
        ]
        .map(|(key, value)| (key.to_owned(), value.to_owned()))
    );

    // Each row is read by itself: the acknowledgement is taken back alone, and the rest stays;
    // a patch that says nothing of it leaves the moment as it was.
    let written = database
        .update_settings_over(
            for_the_media(MediaSettingsPatch {
                acknowledged: Some(false),
                js_runtime: None,
                playlist_policy: None,
            }),
            with_media.clone(),
        )
        .await
        .unwrap();
    assert_eq!(
        written.media,
        Some(MediaSettings {
            acknowledged: None,
            js_runtime: JsRuntimeChoice::Node,
            playlist_policy: PlaylistPolicy::AudioOnly,
        })
    );
    assert_eq!(rows(&path).len(), 2);

    // Whoever serves no media manager is told nothing of the rows.
    assert_eq!(
        database.load_settings_over(told_nothing()).await.unwrap().media,
        None
    );
    // A word another build wrote is not taken; the rows beside it are read.
    write_row(&path, "media.js_runtime", r#""rhino""#);
    write_row(&path, "media.acknowledged", r#""yesterday""#);
    assert_eq!(
        database.load_settings_over(with_media).await.unwrap().media,
        Some(MediaSettings {
            acknowledged: None,
            js_runtime: JsRuntimeChoice::Auto,
            playlist_policy: PlaylistPolicy::AudioOnly,
        })
    );
}

/// Milliseconds since 1970, as the database records a moment.
fn unix_now() -> u64 {
    u64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis(),
    )
    .unwrap()
}
