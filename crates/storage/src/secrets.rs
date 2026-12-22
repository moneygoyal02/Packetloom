//! Secrets, as the database holds them: sealed (docs/phase-5a-plan.md, section 4.6;
//! docs/database.md, section 3.4; docs/security.md, section 8).
//!
//! A secret of Phase 5A is a user and a password: for the server of a download, or for the
//! proxy. Since Phase 8 (subphase 8B; docs/phase-8-plan.md, section 4.2) the secret of a download
//! may hold the browser's session beside them: the cookies the browser would have sent to the
//! address, as records, and the browser's user agent. Each is given to this crate as typed fields
//! and is stored as a nonce and sealed bytes, a row of `download_secrets` or of `engine_secrets`;
//! a download has one row, which holds whatever it has of the two. No other table, no event and
//! no log line of this crate holds one, and nothing here prints one.
//!
//! What seals and opens is the cipher of `cipher.rs`. This file is the rest: the two fields,
//! the row a sealed value belongs to, and the statements that write and read the two tables. A
//! database that has not been given a key seals nothing and opens nothing, and says so
//! ([`StorageError::NoKey`]): nothing is ever stored as it was given.

use ipc_protocol::CookieRecord;
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use zeroize::Zeroize;

use crate::StorageError;

/// The longest user name and the longest password that are sealed, in bytes: the length of the
/// longest address the engine reads, because a user and a password can be written into an
/// address, and whatever the engine takes from one can be stored. Given by themselves, the
/// protocol takes a quarter of that of each (docs/api.md, section 1.9). Two fields of this
/// length, sealed, are half of what a row takes (docs/database.md, section 3.1).
pub const SECRET_FIELD_LIMIT: usize = 16 * 1024;

/// A user and a password. One of the two may be empty.
///
/// It does not print what it holds, and both texts are wiped when the value is let go of.
#[derive(Clone, PartialEq, Eq)]
pub struct Credentials {
    pub user: String,
    pub password: String,
}

impl Credentials {
    pub fn new(user: impl Into<String>, password: impl Into<String>) -> Self {
        Self {
            user: user.into(),
            password: password.into(),
        }
    }
}

impl std::fmt::Debug for Credentials {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("Credentials(..)")
    }
}

impl Drop for Credentials {
    fn drop(&mut self) {
        self.user.zeroize();
        self.password.zeroize();
    }
}

impl Credentials {
    /// Whether anything was given: a user, a password, or both.
    pub fn is_given(&self) -> bool {
        !self.user.is_empty() || !self.password.is_empty()
    }
}

/// The browser's session of a captured download (Phase 8, subphase 8B): the cookies the
/// browser would have sent to the address, as the extension read them, and the browser's user
/// agent. The engine sends them to the hosts they were given for and to no other; here they are
/// sealed and opened, and nothing else.
///
/// It does not print what it holds, and every text is wiped when the value is let go of.
#[derive(Clone, PartialEq, Eq)]
pub struct Session {
    pub user_agent: Option<String>,
    pub cookies: Vec<CookieRecord>,
}

impl std::fmt::Debug for Session {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "Session({} cookies)", self.cookies.len())
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        if let Some(agent) = self.user_agent.as_mut() {
            agent.zeroize();
        }
        for record in &mut self.cookies {
            record.name.zeroize();
            record.value.zeroize();
            record.domain.zeroize();
            record.path.zeroize();
        }
    }
}

/// The secret of a download, whole: a user and a password, either or both of which may be
/// empty, and the browser's session where the download has one.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret {
    pub credentials: Credentials,
    pub session: Option<Session>,
}

impl Secret {
    /// A user and a password, and no session: what Phase 5A stored.
    pub fn of_credentials(credentials: Credentials) -> Self {
        Self {
            credentials,
            session: None,
        }
    }

    /// A session alone: what a capture stores where no user and no password were given.
    pub fn of_session(session: Session) -> Self {
        Self {
            credentials: Credentials::new("", ""),
            session: Some(session),
        }
    }

    /// Whether anything is in it at all.
    pub fn is_empty(&self) -> bool {
        !self.credentials.is_given() && self.session.is_none()
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "Secret(credentials: {}, session: {})",
            if self.credentials.is_given() {
                "given"
            } else {
                "none"
            },
            if self.session.is_some() { "given" } else { "none" }
        )
    }
}

/// What a row of `download_secrets` holds, as far as a reader may say: that a user and a
/// password are stored, that a session is, or that a row is there which this key does not open.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct StoredKinds {
    /// A user and a password are stored, or a row is there that could not be opened to say.
    pub credentials: bool,
    /// The browser's session is stored.
    pub session: bool,
}

/// A secret that belongs to no download. Each is a row of `engine_secrets` under its name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EngineSecret {
    /// The user and the password the proxy is given.
    Proxy,
}

impl EngineSecret {
    /// The name of its row.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Proxy => "proxy",
        }
    }
}

/// The row a sealed value belongs to. It is part of what is authenticated when the value is
/// sealed, so a sealed value that is moved to another row, of the same table or of the other,
/// does not open there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Place {
    /// The row of `download_secrets` of this download.
    Download(i64),
    /// The row of `engine_secrets` of this name.
    Engine(EngineSecret),
}

impl Place {
    /// What is authenticated with the sealed bytes: the name of the table, a zero byte, and the
    /// key of the row, a download's number in decimal digits or a secret's name.
    pub(crate) fn bound_to(self) -> Vec<u8> {
        let (table, row) = match self {
            Self::Download(id) => ("download_secrets", id.to_string()),
            Self::Engine(which) => ("engine_secrets", which.name().to_owned()),
        };
        let mut bound = Vec::with_capacity(table.len() + 1 + row.len());
        bound.extend_from_slice(table.as_bytes());
        bound.push(0);
        bound.extend_from_slice(row.as_bytes());
        bound
    }
}

/// A secret as a row holds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Sealed {
    pub(crate) nonce: Vec<u8>,
    pub(crate) ciphertext: Vec<u8>,
}

/// What seals a secret for a row and opens it again. The one that exists is the cipher of
/// `cipher.rs`, under the key the database was given.
///
/// `bound_to` is what [`Place::bound_to`] says of the row: the statements of this file are
/// the only callers, and each names its row that way.
pub(crate) trait Seal: Send + Sync {
    /// Seals `secret` for a row, with a nonce of its own.
    fn seal(&self, bound_to: &[u8], secret: &Secret) -> Result<Sealed, StorageError>;

    /// Opens what a row holds. `None` if it does not open: it was sealed under another key or
    /// for another row, it was changed, or it is not what this build writes.
    fn open(&self, bound_to: &[u8], sealed: &Sealed) -> Option<Secret>;
}

/// What a change to a record does to the secret of its download.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum SecretChange {
    /// These are sealed and stored in place of the user and the password that were stored; a
    /// session that was stored with them stays.
    StoreCredentials(Credentials),
    /// This is sealed and stored in place of the session that was stored; a user and a
    /// password that were stored with it stay.
    StoreSession(Session),
    /// What was stored goes, whole.
    Remove,
}

/// What opening the secrets of the downloads found ([`crate::Database::open_download_secrets`]).
#[derive(Debug, Default, PartialEq, Eq)]
pub struct OpenedSecrets {
    /// The secrets that opened, each with the number of its download, in the order of the
    /// numbers.
    pub opened: Vec<(i64, Secret)>,
    /// The downloads whose sealed secret did not open. Those rows were removed.
    pub removed: Vec<i64>,
}

/// What was removed when every sealed secret was let go of
/// ([`crate::Database::forget_secrets`]).
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ForgottenSecrets {
    /// The downloads whose sealed secret was removed, in the order of their numbers.
    pub downloads: Vec<i64>,
    /// The names of the secrets of the engine that were removed.
    pub engine: Vec<String>,
}

impl ForgottenSecrets {
    pub fn is_empty(&self) -> bool {
        self.downloads.is_empty() && self.engine.is_empty()
    }
}

/// Seals `secret` and stores it as the secret of download `id`, in place of what was stored
/// for it. A secret that holds nothing removes the row instead.
pub(crate) fn store_for_download(
    transaction: &Transaction<'_>,
    sealer: Option<&dyn Seal>,
    id: i64,
    secret: &Secret,
) -> Result<(), StorageError> {
    if secret.is_empty() {
        return remove_for_download(transaction, id);
    }
    let sealed = sealer
        .ok_or(StorageError::NoKey)?
        .seal(&Place::Download(id).bound_to(), secret)?;
    transaction
        .prepare_cached(
            "INSERT INTO download_secrets (download_id, nonce, ciphertext) VALUES (?1, ?2, ?3)
             ON CONFLICT (download_id) DO UPDATE
               SET nonce = excluded.nonce, ciphertext = excluded.ciphertext",
        )?
        .execute(params![id, sealed.nonce, sealed.ciphertext])?;
    Ok(())
}

/// The secret of download `id` as it is stored and opens under `sealer`: `None` where none is
/// stored, and where what is stored does not open. Nothing is removed here.
fn open_one(
    transaction: &Transaction<'_>,
    sealer: &dyn Seal,
    id: i64,
) -> Result<Option<Secret>, StorageError> {
    let sealed = transaction
        .prepare_cached("SELECT nonce, ciphertext FROM download_secrets WHERE download_id = ?1")?
        .query_row(params![id], |row| {
            Ok(Sealed {
                nonce: row.get(0)?,
                ciphertext: row.get(1)?,
            })
        })
        .optional()?;
    Ok(sealed.and_then(|sealed| sealer.open(&Place::Download(id).bound_to(), &sealed)))
}

/// Applies a change to the secret of download `id`: what the change names is stored in place
/// of its part, and the other part stays as it was stored, where it opens.
pub(crate) fn change_for_download(
    transaction: &Transaction<'_>,
    sealer: Option<&dyn Seal>,
    id: i64,
    change: &SecretChange,
) -> Result<(), StorageError> {
    let sealer_for_the_rest = match change {
        SecretChange::Remove => return remove_for_download(transaction, id),
        SecretChange::StoreCredentials(_) | SecretChange::StoreSession(_) => {
            sealer.ok_or(StorageError::NoKey)?
        }
    };
    let was = open_one(transaction, sealer_for_the_rest, id)?;
    let whole = match change {
        SecretChange::StoreCredentials(credentials) => Secret {
            credentials: credentials.clone(),
            session: was.and_then(|was| was.session.clone()),
        },
        SecretChange::StoreSession(session) => Secret {
            credentials: was.map_or_else(|| Credentials::new("", ""), |was| was.credentials.clone()),
            session: Some(session.clone()),
        },
        SecretChange::Remove => unreachable!("answered above"),
    };
    store_for_download(transaction, sealer, id, &whole)
}

/// What is stored for download `id`, as far as it can be said: with a sealer that opens the
/// row, which of the two parts are there; without one, that a row is there, as a user and a
/// password.
pub(crate) fn stored_for_download(
    connection: &Connection,
    sealer: Option<&dyn Seal>,
    id: i64,
) -> Result<StoredKinds, StorageError> {
    let sealed = connection
        .prepare_cached("SELECT nonce, ciphertext FROM download_secrets WHERE download_id = ?1")?
        .query_row(params![id], |row| {
            Ok(Sealed {
                nonce: row.get(0)?,
                ciphertext: row.get(1)?,
            })
        })
        .optional()?;
    let Some(sealed) = sealed else {
        return Ok(StoredKinds::default());
    };
    let opened = sealer.and_then(|sealer| sealer.open(&Place::Download(id).bound_to(), &sealed));
    Ok(match opened {
        Some(secret) => StoredKinds {
            credentials: secret.credentials.is_given(),
            session: secret.session.is_some(),
        },
        None => StoredKinds {
            credentials: true,
            session: false,
        },
    })
}

/// Removes the secret of download `id`, if one is stored.
pub(crate) fn remove_for_download(transaction: &Transaction<'_>, id: i64) -> Result<(), StorageError> {
    transaction
        .prepare_cached("DELETE FROM download_secrets WHERE download_id = ?1")?
        .execute(params![id])?;
    Ok(())
}

/// Opens the secret of every download that has one. A row that does not open is removed, in
/// the same transaction: nothing is kept that nobody can read.
pub(crate) fn open_for_downloads(
    connection: &mut Connection,
    sealer: &dyn Seal,
) -> Result<OpenedSecrets, StorageError> {
    let transaction = connection.transaction()?;
    let rows: Vec<(i64, Sealed)> = {
        let mut statement = transaction.prepare_cached(
            "SELECT download_id, nonce, ciphertext FROM download_secrets ORDER BY download_id",
        )?;
        let rows = statement.query_map([], |row| {
            Ok((
                row.get(0)?,
                Sealed {
                    nonce: row.get(1)?,
                    ciphertext: row.get(2)?,
                },
            ))
        })?;
        rows.collect::<Result<_, _>>()?
    };
    let mut found = OpenedSecrets::default();
    for (id, sealed) in rows {
        match sealer.open(&Place::Download(id).bound_to(), &sealed) {
            Some(secret) => found.opened.push((id, secret)),
            None => {
                remove_for_download(&transaction, id)?;
                found.removed.push(id);
            }
        }
    }
    transaction.commit()?;
    Ok(found)
}

/// Seals `credentials` and stores them as the secret `which` of the engine, in place of what
/// was stored under that name.
pub(crate) fn store_for_engine(
    connection: &Connection,
    sealer: Option<&dyn Seal>,
    which: EngineSecret,
    credentials: &Credentials,
) -> Result<(), StorageError> {
    let sealed = sealer.ok_or(StorageError::NoKey)?.seal(
        &Place::Engine(which).bound_to(),
        &Secret::of_credentials(credentials.clone()),
    )?;
    connection
        .prepare_cached(
            "INSERT INTO engine_secrets (name, nonce, ciphertext) VALUES (?1, ?2, ?3)
             ON CONFLICT (name) DO UPDATE
               SET nonce = excluded.nonce, ciphertext = excluded.ciphertext",
        )?
        .execute(params![which.name(), sealed.nonce, sealed.ciphertext])?;
    Ok(())
}

/// Opens the secret `which` of the engine. `None` if none is stored, and if what is stored does
/// not open: such a row is removed.
pub(crate) fn open_for_engine(
    connection: &Connection,
    sealer: &dyn Seal,
    which: EngineSecret,
) -> Result<Option<Credentials>, StorageError> {
    let sealed = connection
        .prepare_cached("SELECT nonce, ciphertext FROM engine_secrets WHERE name = ?1")?
        .query_row(params![which.name()], |row| {
            Ok(Sealed {
                nonce: row.get(0)?,
                ciphertext: row.get(1)?,
            })
        })
        .optional()?;
    let Some(sealed) = sealed else {
        return Ok(None);
    };
    // A secret of the engine is a user and a password; a session sealed into its row is no
    // secret of this build's writing, and is let go of with the rest.
    let opened = sealer
        .open(&Place::Engine(which).bound_to(), &sealed)
        .filter(|secret| secret.session.is_none())
        .map(|secret| secret.credentials.clone());
    if opened.is_none() {
        remove_for_engine(connection, which)?;
    }
    Ok(opened)
}

/// Whether the secret `which` of the engine is stored. That it is stored is all that is said
/// of it.
pub(crate) fn is_stored_for_engine(
    connection: &Connection,
    which: EngineSecret,
) -> Result<bool, StorageError> {
    Ok(connection
        .prepare_cached("SELECT EXISTS (SELECT 1 FROM engine_secrets WHERE name = ?1)")?
        .query_row(params![which.name()], |row| row.get(0))?)
}

/// Removes the secret `which` of the engine. Returns whether one was stored.
pub(crate) fn remove_for_engine(connection: &Connection, which: EngineSecret) -> Result<bool, StorageError> {
    let removed = connection
        .prepare_cached("DELETE FROM engine_secrets WHERE name = ?1")?
        .execute(params![which.name()])?;
    Ok(removed > 0)
}

/// Removes every sealed secret, of the downloads and of the engine, in one transaction: what a
/// database does whose key is gone, and with it every way to read them.
pub(crate) fn forget_all(connection: &mut Connection) -> Result<ForgottenSecrets, StorageError> {
    let transaction = connection.transaction()?;
    let downloads = {
        let mut statement =
            transaction.prepare_cached("SELECT download_id FROM download_secrets ORDER BY download_id")?;
        let rows = statement.query_map([], |row| row.get(0))?;
        rows.collect::<Result<Vec<i64>, _>>()?
    };
    let engine = {
        let mut statement = transaction.prepare_cached("SELECT name FROM engine_secrets ORDER BY name")?;
        let rows = statement.query_map([], |row| row.get(0))?;
        rows.collect::<Result<Vec<String>, _>>()?
    };
    transaction.execute("DELETE FROM download_secrets", [])?;
    transaction.execute("DELETE FROM engine_secrets", [])?;
    transaction.commit()?;
    Ok(ForgottenSecrets { downloads, engine })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_user_and_a_password_do_not_print() {
        let credentials = Credentials::new("carol", "pa55word-7f3a");
        assert_eq!(format!("{credentials:?}"), "Credentials(..)");
        let change = SecretChange::StoreCredentials(credentials);
        let printed = format!("{change:?}");
        assert!(
            !printed.contains("carol") && !printed.contains("pa55word"),
            "{printed}"
        );
        let session = Session {
            user_agent: Some("Mozilla/5.0 Edge/159".to_owned()),
            cookies: vec![CookieRecord {
                name: "sid".to_owned(),
                value: "s3cr3t".to_owned(),
                domain: "files.example.org".to_owned(),
                host_only: true,
                path: "/".to_owned(),
                secure: true,
            }],
        };
        assert_eq!(format!("{session:?}"), "Session(1 cookies)");
        let secret = Secret::of_session(session);
        assert_eq!(format!("{secret:?}"), "Secret(credentials: none, session: given)");
        let printed = format!(
            "{:?}",
            SecretChange::StoreSession(secret.session.clone().unwrap())
        );
        assert!(
            !printed.contains("s3cr3t") && !printed.contains("Edge"),
            "{printed}"
        );
    }

    #[test]
    fn what_an_address_can_hold_of_a_user_and_a_password_can_be_sealed_and_fits_a_row() {
        // A user and a password can be written into an address, and an address is as long as
        // its place in a record at the most.
        assert_eq!(Some(SECRET_FIELD_LIMIT), crate::text_limit("url"));
        // The byte of the form, two fields of the longest kind, each with its two bytes of
        // length, and the tag of sixteen bytes: within the 64 KiB a row takes.
        let longest = 1 + 2 * (2 + SECRET_FIELD_LIMIT) + 16;
        assert!(longest <= 64 * 1024, "{longest}");
    }

    #[test]
    fn what_a_sealed_value_is_bound_to_names_its_table_and_its_row() {
        assert_eq!(Place::Download(17).bound_to(), b"download_secrets\x0017");
        assert_eq!(
            Place::Engine(EngineSecret::Proxy).bound_to(),
            b"engine_secrets\x00proxy"
        );
        // No number of a download reads as another row: the digits are the number, and the
        // table stands before them.
        assert_ne!(Place::Download(1).bound_to(), Place::Download(11).bound_to());
        assert_ne!(Place::Download(-1).bound_to(), Place::Download(1).bound_to());
    }
}
