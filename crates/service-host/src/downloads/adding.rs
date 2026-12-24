//! Putting downloads on record (docs/api.md, section 1.9): the preflight for one address, one
//! download, and a batch.
//!
//! The service puts a download on record itself: it checks what was asked with the engine, as a
//! download checks it before its first request, and writes the record, with the priority and
//! the state that are not the engine's to know. The engine then runs the download by taking it
//! up. What is no part of a record, a user and a password, goes to the engine, which asks the
//! server with them; and, where a key is kept for it, into the database, sealed, in the write
//! that puts the download on record (`secrets.rs`).

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use download_engine::naming::sanitise;
use download_engine::{
    AddressParts, BrowserSession, Checked, Credentials, Digest, DownloadId, DownloadRequest, Failure,
    Reference, RequestOrigin, address_parts,
};
use ipc_protocol::{
    AddBatchParams, AddBatchResult, AddOptions, AddParams, BatchItem, BrowserName, ChecksumText,
    ConflictPolicy, DownloadSummary, ErrorBody, ErrorCode, FetchChecksumParams, MediaRow, Priority,
    ProbeParams, ProbeResult, Role, limits,
};
use serde_json::Value;
use storage::{DownloadPatch, DownloadRow, Durability, MediaMetadataRow, Secret, SourceKind, StorageError};

use super::categories::Sorted;
use super::checksums::Listed;
use super::secrets::{SessionParts, to_be_stored};
use super::waiting::Rank;
use super::{Service, encode, number, unsigned};
use crate::records::new_download;
use crate::router::Responder;

/// The field in which a request brings the text of a checksum file.
const CHECKSUM_TEXT: &str = "options.checksum_text";

/// Who asked decides which addresses a download may reach (docs/security.md, section 3): what
/// the user gave to the program, in its window or on its command line, is an address the user
/// typed; what a browser hands over was found on a page.
const fn origin_of(role: Role) -> RequestOrigin {
    match role {
        Role::Ui | Role::Cli => RequestOrigin::Typed,
        Role::Browser => RequestOrigin::Captured,
    }
}

/// What the engine says of something it does not take, as a refusal. The engine's words hold
/// nothing of an address but its host, and no secret.
pub(super) fn refusal(failure: &Failure) -> ErrorBody {
    ErrorBody::new(failure.code, failure.detail.clone())
}

/// A folder as a request names it: an absolute path. A relative one would be read from wherever
/// the engine happens to run.
pub(super) fn absolute_folder(field: &str, folder: &str) -> Result<PathBuf, ErrorBody> {
    let folder = Path::new(folder);
    if !folder.is_absolute() {
        return Err(ErrorBody::new(
            ErrorCode::PathInvalid,
            format!("{field} must be an absolute path"),
        ));
    }
    Ok(folder.to_path_buf())
}

/// A name as a request gives it, made one a file can have: the last component, without what
/// no system takes (docs/security.md, section 5). A text of which nothing is left names no file.
pub(super) fn file_name_of(field: &str, name: &str) -> Result<String, ErrorBody> {
    sanitise(name).ok_or_else(|| {
        ErrorBody::new(
            ErrorCode::PathInvalid,
            format!("{field} holds nothing that can be the name of a file"),
        )
    })
}

/// A digest as a request writes it: the name of an algorithm the engine computes, a colon,
/// and as many hexadecimal digits as a digest of it has (docs/roadmap.md, D53).
pub(super) fn digest_of(field: &str, text: &str) -> Result<Digest, ErrorBody> {
    Digest::read(field, text)
}

/// What every download of one request is given: its options as the engine and the record take
/// them, and who asked. What the request leaves to the category of each download, the folder,
/// the name and the policy, is decided for each ([`Sorted`]).
pub(super) struct Given {
    /// The folder the request names, absolute.
    folder: Option<PathBuf>,
    /// Where a download goes that names no folder, and whose category names none, if the
    /// settings name one.
    folder_of_the_settings: Option<PathBuf>,
    file_name: Option<String>,
    /// The name as the request wrote it, before it was made a name a file can have: one of
    /// the names a line of a checksum file may know the file by.
    name_as_written: Option<String>,
    /// The digest the user gave.
    digest: Option<Digest>,
    /// The text of a checksum file the request brought, read. Each download of the request
    /// finds its own line in it (`checksums.rs`).
    listed: Option<Listed>,
    /// The policy the request names for a file of the same name; `None` for the category's,
    /// and for [`Given::conflict_otherwise`] where the category names none.
    conflict: Option<ConflictPolicy>,
    /// The policy where neither the request nor the category names one: `ask` for a download
    /// somebody added, who is there to be asked; `rename` for one a browser hands over, which
    /// is what the browser itself would have done with a name that is taken, and for one the
    /// line of a playlist queues (Phase 8, subphase 8F), while nobody is there to be asked.
    pub(super) conflict_otherwise: ConflictPolicy,
    /// Whether the download may reach the machine itself and the local network without the
    /// question a download that was handed over is otherwise asked: the user's rule for the
    /// browser's captures (`browser.rules.local_network`), and `false` for every other.
    private_allowed: bool,
    referrer: Option<String>,
    size_cap: Option<u64>,
    max_connections: Option<usize>,
    priority: Priority,
    credentials: Option<Credentials>,
    paused: bool,
    again: bool,
    origin: RequestOrigin,
    /// The queue the downloads go into; `None` for the default (docs/phase-6-plan.md,
    /// section 4.2).
    queue: Option<i64>,
    /// The most bytes a second each of them takes, of its own (section 4.4).
    speed_limit: Option<u64>,
    /// The category the request names for them; `None` for the one each is sorted into by
    /// its name (section 4.6).
    category: Option<i64>,
    /// The browser a captured download came from (Phase 7, subphase 7D), for the record.
    browser: Option<BrowserName>,
    /// The browser's session a captured download goes with (Phase 8, subphase 8B): kept by the
    /// engine for the download, and sealed with it where a key is kept; never on the record.
    session: Option<SessionParts>,
    /// What kind of source the downloads are of (Phase 8, subphase 8E): an ordinary address,
    /// unless the media manager adds them.
    pub(super) source_kind: SourceKind,
    /// The metadata of the media item the media manager adds a download for (subphase 8E),
    /// written with the download before it is given a place: its row, less the download's
    /// number, and what the row of the list says of it.
    pub(super) media: Option<(MediaMetadataRow, MediaRow)>,
}

impl Given {
    /// Reads the options of a request. `folder_of_the_settings` is where a download goes
    /// that names no folder of its own, if the settings name one.
    ///
    /// # Errors
    ///
    /// `path_invalid` for a folder that is not absolute, and for a name that names no file.
    /// `bad_request` for a digest that is none, and for the text of a checksum file in which
    /// no digest can be read. Whether a download has a folder to go into is judged for each,
    /// with its category ([`Given::request`]).
    pub(super) fn read(
        role: Role,
        options: Option<AddOptions>,
        folder_of_the_settings: Option<&str>,
    ) -> Result<Self, ErrorBody> {
        let options = options.unwrap_or_default();
        let folder = options
            .folder
            .as_deref()
            .map(|folder| absolute_folder("options.folder", folder))
            .transpose()?;
        Ok(Self {
            folder,
            // Checked when it was set: absolute, and as a record names it.
            folder_of_the_settings: folder_of_the_settings.map(PathBuf::from),
            file_name: options
                .file_name
                .as_deref()
                .map(|name| file_name_of("options.file_name", name))
                .transpose()?,
            digest: options
                .digest
                .as_deref()
                .map(|digest| digest_of("options.digest", digest))
                .transpose()?,
            listed: options
                .checksum_text
                .as_deref()
                .map(|text| Listed::read(CHECKSUM_TEXT, text))
                .transpose()?,
            name_as_written: options.file_name.clone(),
            conflict: options.conflict_policy,
            conflict_otherwise: ConflictPolicy::Ask,
            private_allowed: false,
            paused: options.starts_paused(),
            again: options.adds_again(),
            referrer: options.referrer,
            size_cap: options.size_cap,
            max_connections: options
                .max_connections
                .map(|limit| usize::try_from(limit).unwrap_or(usize::MAX)),
            priority: options.priority.unwrap_or_default(),
            credentials: options
                .credentials
                .map(|credentials| Credentials::new(credentials.user, credentials.password)),
            origin: origin_of(role),
            queue: options.queue.map(number),
            speed_limit: options.speed_limit,
            category: options.category.map(number),
            browser: None,
            session: None,
            source_kind: SourceKind::Http,
            media: None,
        })
    }

    /// Whether a download of this request can have a folder to go into at all: the request
    /// names one, or the settings do, or a category might. Where none of the three can,
    /// nothing is guessed: no folder of the system is taken for the user's choice.
    fn can_have_a_folder(&self, a_category_might: bool) -> bool {
        self.folder.is_some() || self.folder_of_the_settings.is_some() || a_category_might
    }

    /// Finds the line for one download in the text of a checksum file, if the request
    /// brought one, and gives the download the digest that line states: it goes on record as
    /// the digest the file must have, with the word that it came from such a text.
    ///
    /// The file is looked for by the name its address ends with, and then by the name the
    /// request gives it; each as it was written and as the name a file can have.
    ///
    /// # Errors
    ///
    /// `bad_request` if the text holds no line for the file, or two that differ. The download
    /// is not taken without the digest it was to be compared with.
    fn with_its_line(&self, checked: Checked, only_file: bool) -> Result<Checked, ErrorBody> {
        let Some(listed) = &self.listed else {
            return Ok(checked);
        };
        let in_address = checked.name_in_address().map(str::to_owned);
        let as_a_file = in_address.as_deref().and_then(sanitise);
        let by_address: Vec<&str> = [in_address.as_deref(), as_a_file.as_deref()]
            .into_iter()
            .flatten()
            .collect();
        let by_request: Vec<&str> = [self.name_as_written.as_deref(), self.file_name.as_deref()]
            .into_iter()
            .flatten()
            .collect();
        let digest = listed.digest_for(CHECKSUM_TEXT, &by_address, &by_request, only_file)?;
        Ok(checked.compared_with(Reference::of_a_checksum_text(digest)))
    }

    /// What the engine is asked for one address, with what its category gives it where the
    /// request names nothing: the folder, in the order of the request's own, the category's
    /// and the settings'; the name the category's rule makes; the category's policy.
    ///
    /// # Errors
    ///
    /// `path_invalid` for a download that has no folder to go into: none of the three names
    /// one.
    fn request(&self, url: String, sorted: &Sorted) -> Result<DownloadRequest, ErrorBody> {
        let destination = match (&self.folder, &sorted.folder, &self.folder_of_the_settings) {
            (Some(own), _, _) => own.clone(),
            (None, Some(of_the_category), _) => PathBuf::from(of_the_category),
            (None, None, Some(of_the_settings)) => of_the_settings.clone(),
            (None, None, None) => {
                return Err(ErrorBody::new(
                    ErrorCode::PathInvalid,
                    "the download has no folder to go into: options.folder names none, its category names \
                     none, and neither do the settings (engine.download_folder)",
                ));
            }
        };
        Ok(DownloadRequest {
            url,
            destination,
            file_name: self.file_name.clone().or_else(|| sorted.file_name.clone()),
            reference: self.digest.map(Reference::of_the_user),
            conflict: self
                .conflict
                .or(sorted.conflict)
                .unwrap_or(self.conflict_otherwise),
            origin: self.origin,
            referrer: self.referrer.clone(),
            size_cap: self.size_cap,
            max_connections: self.max_connections,
            speed_limit: self.speed_limit,
            // A download that is added has been allowed nothing yet, but for one a browser
            // hands over under the user's rule for the local network.
            private_allowed: self.private_allowed,
        })
    }
}

impl Service {
    /// Writes into the records of downloads that were added a moment ago that they may reach
    /// the machine itself and the local network: the user's rule for the browser's captures
    /// stands for the answer each would otherwise wait for. Written before any of them is
    /// given a place; a record that misses it, because the engine ended between the two
    /// writes, asks the user as it would have without the rule.
    async fn allowed_the_local_network(
        &mut self,
        added: Vec<DownloadRow>,
    ) -> Result<Vec<DownloadRow>, ErrorBody> {
        let allowed = added
            .iter()
            .map(|row| (row.id, DownloadPatch::new().private_allowed(true)))
            .collect();
        let written = self
            .database
            .update_downloads(allowed, Durability::Full)
            .await
            .map_err(|error| {
                self.faults
                    .internal("allowing the local network to a capture", &error)
            })?;
        // Each row as it is now; one that is gone meanwhile, as it was.
        Ok(added
            .into_iter()
            .zip(written)
            .map(|(before, now)| now.unwrap_or(before))
            .collect())
    }

    /// Where a download goes that names no folder of its own, if the settings name one.
    pub(super) fn folder_of_the_settings(&self) -> Option<&str> {
        self.settings.now.download_folder.as_deref()
    }

    /// `downloads.probe`: asks the server about a file without fetching it. It waits for a
    /// server, so it is answered beside this task. Nothing is put on record.
    pub(super) fn probe(&mut self, role: Role, params: ProbeParams, respond: Responder) {
        let engine = self.engine.clone();
        // The categories as they are now, for the one the file would be sorted into: by the
        // ending of the name it would get, else by the kind the server states (docs/phase-6-plan.md,
        // section 4.6).
        let categories = self.categories.clone();
        self.beside(async move {
            let answer = match engine.inspect(&params.url, origin_of(role)).await {
                Ok(found) => {
                    let category = categories
                        .decide(None, Some(&found.file_name), None, found.media_type.as_deref())
                        .map(|category| unsigned(category.id));
                    encode(ProbeResult {
                        file_name: found.file_name,
                        hides_an_executable: found.hides_an_executable,
                        total_size: found.total,
                        content_type: found.media_type,
                        claims_ranges: found.claims_ranges,
                        range_support: found.range_support,
                        final_url: found.final_url,
                        redirects: u32::try_from(found.redirects).unwrap_or(u32::MAX),
                        category,
                    })
                }
                Err(failure) => Err(refusal(&failure)),
            };
            // Let go of before the answer is given: whoever has the answer finds nothing of
            // this request left in the engine.
            drop(engine);
            respond.answer(answer);
        });
    }

    /// `downloads.fetch_checksum` (docs/roadmap.md, D85; `phase-6-plan.md` §4.7, built in
    /// subphase 6G): the text of a checksum file, fetched by the engine as one request by the
    /// rules of a download's first request, through the way in force, and no longer than the
    /// text of a checksum file may be (`limits::CHECKSUM_TEXT_BYTES`). It is the dialog's and
    /// not a download: nothing is put on record, and the text is kept nowhere. It waits for a
    /// server, so it is answered beside this task.
    pub(super) fn fetch_checksum(&mut self, role: Role, params: FetchChecksumParams, respond: Responder) {
        let engine = self.engine.clone();
        self.beside(async move {
            let answer = match engine
                .fetch_text(&params.url, origin_of(role), limits::CHECKSUM_TEXT_BYTES)
                .await
            {
                Ok(fetched) => encode(ChecksumText { text: fetched.text }),
                Err(failure) => Err(refusal(&failure)),
            };
            drop(engine);
            respond.answer(answer);
        });
    }

    /// `downloads.add`: one download. It is on record when this returns, and has a place or
    /// waits for one unless it was to start paused.
    pub(super) async fn add(&mut self, role: Role, params: AddParams) -> Result<Value, ErrorBody> {
        let given = Given::read(role, params.options, self.folder_of_the_settings())?;
        self.add_one(params.url, given).await.and_then(encode)
    }

    /// One download a browser hands over (`bridge.capture`, Phase 7, subphase 7D): added as
    /// `downloads.add` adds one for the role `browser`, with the browser on its record. Where
    /// neither the request nor its category says what becomes of a file of the same name, the
    /// download takes the next free name, as the browser would have: nobody is there to be
    /// asked while the browser waits for its answer (docs/roadmap.md, D127).
    ///
    /// The download is on record when this returns, and its first answer is the capture's to
    /// hear ([`super::bridge::Captures`]): nothing of it is told until the capture is taken.
    pub(super) async fn add_captured(
        &mut self,
        params: AddParams,
        browser: BrowserName,
        session: Option<SessionParts>,
    ) -> Result<DownloadSummary, ErrorBody> {
        let mut given = Given::read(Role::Browser, params.options, self.folder_of_the_settings())?;
        given.browser = Some(browser);
        given.session = session;
        given.conflict_otherwise = ConflictPolicy::Rename;
        // The user's word for the local network, given once for the downloads the browser
        // itself began: without it such a capture ends with the question, which nobody can
        // answer in the second a capture has, and stays with the browser.
        given.private_allowed = self.settings.browser.rules.local_network;
        self.add_one(params.url, given).await
    }

    pub(super) async fn add_one(&mut self, url: String, given: Given) -> Result<DownloadSummary, ErrorBody> {
        self.must_have_the_queue(&given)?;
        self.must_have_the_category(&given)?;
        self.must_have_a_folder(&given)?;
        match self.add_all(vec![url], &given, false).await?.pop() {
            Some(BatchItem::Added { download }) => Ok(*download),
            Some(BatchItem::Refused { error }) => Err(error),
            Some(BatchItem::Accepted) | None => Err(self.faults.internal(
                "downloads.add",
                &"one address was given and no download was added",
            )),
        }
    }

    /// `downloads.add_batch`: many addresses with the same options, each taken or refused by
    /// itself; or only checked, and nothing added.
    pub(super) async fn add_batch(&mut self, role: Role, params: AddBatchParams) -> Result<Value, ErrorBody> {
        let check_only = params.checks_only();
        let given = Given::read(role, params.options, self.folder_of_the_settings())?;
        self.must_have_the_queue(&given)?;
        self.must_have_the_category(&given)?;
        self.must_have_a_folder(&given)?;
        let items = self.add_all(params.urls, &given, check_only).await?;
        encode(AddBatchResult { items })
    }

    /// A request that names a queue names one that is there: otherwise the whole request is
    /// refused, and nothing is put on record.
    fn must_have_the_queue(&self, given: &Given) -> Result<(), ErrorBody> {
        match given.queue {
            Some(queue) if self.queues.row(queue).is_none() => Err(ErrorBody::new(
                ErrorCode::NotFound,
                format!("there is no queue {}", unsigned(queue)),
            )),
            _ => Ok(()),
        }
    }

    /// A request that names a category names one that is there: otherwise the whole request
    /// is refused, and nothing is put on record.
    fn must_have_the_category(&self, given: &Given) -> Result<(), ErrorBody> {
        match given.category {
            Some(category) if self.categories.row(category).is_none() => Err(ErrorBody::new(
                ErrorCode::NotFound,
                format!("there is no category {}", unsigned(category)),
            )),
            _ => Ok(()),
        }
    }

    /// A request whose downloads could have no folder to go into at all is refused as a
    /// whole: the request names none, the settings name none, and no category could give
    /// one. Where a category might, each download is judged with its own.
    fn must_have_a_folder(&self, given: &Given) -> Result<(), ErrorBody> {
        let a_category_might = match given.category {
            Some(category) => self
                .categories
                .row(category)
                .is_some_and(|row| row.folder.is_some()),
            None => self.categories.any_has_a_folder(),
        };
        if given.can_have_a_folder(a_category_might) {
            return Ok(());
        }
        Err(ErrorBody::new(
            ErrorCode::PathInvalid,
            "the download has no folder to go into: options.folder names none, and neither do the \
             settings (engine.download_folder)",
        ))
    }

    /// Checks addresses and, unless they are only to be checked, puts on record those that are
    /// taken: all of them in one transaction. Returns what became of each, in the order given.
    ///
    /// An address is refused if the engine does not take it, or the folder; if a download on
    /// record has it already, unless the request says "again"; and if it is in the request a
    /// second time, which no word of the request asks for. Each is sorted into its category
    /// first (docs/phase-6-plan.md, section 4.6), which gives it a folder, a name and a policy
    /// where the request names none.
    async fn add_all(
        &mut self,
        urls: Vec<String>,
        given: &Given,
        check_only: bool,
    ) -> Result<Vec<BatchItem>, ErrorBody> {
        let sorted: Vec<Sorted> = urls
            .iter()
            .map(|url| {
                let parts: Option<AddressParts> = address_parts(url);
                self.sort(given.category, given.file_name.as_deref(), parts.as_ref(), None)
            })
            .collect();
        let requests: Vec<Result<DownloadRequest, ErrorBody>> = urls
            .into_iter()
            .zip(&sorted)
            .map(|(url, sorted)| given.request(url, sorted))
            .collect();
        // The engine checks those that have a folder to go into; the others are refused as
        // they stand, in their places.
        let checked = self
            .engine
            .check(
                requests
                    .iter()
                    .filter_map(|request| request.clone().ok())
                    .collect(),
            )
            .await;
        let mut checked = checked.into_iter();
        // A text that holds one digest, or digests without names, is for the file of a
        // request that asks for one file. In a request for several, each finds its line.
        let only_file = requests.len() == 1;
        let mut taken: Vec<Result<Checked, ErrorBody>> = requests
            .into_iter()
            .map(|request| {
                request?;
                let checked = checked
                    .next()
                    .ok_or_else(|| {
                        self.faults.internal(
                            "downloads.add",
                            &"the engine checked fewer addresses than it was given",
                        )
                    })?
                    .map_err(|failure| refusal(&failure))?;
                given.with_its_line(checked, only_file)
            })
            .collect();

        // An address is looked for as a record holds it: as the engine read it, without the
        // user and the password that were written into it.
        if !given.again {
            let addresses = taken
                .iter()
                .flatten()
                .map(|checked| checked.record().url.clone())
                .collect();
            let on_record = self
                .database
                .find_downloads_by_url(addresses)
                .await
                .map_err(|error| {
                    self.faults
                        .internal("looking for the addresses on record", &error)
                })?;
            // One answer for each address that was looked for, in their order.
            for (answer, found) in taken.iter_mut().filter(|answer| answer.is_ok()).zip(on_record) {
                if let Some(id) = found {
                    *answer = Err(ErrorBody::already_on_record(unsigned(id)));
                }
            }
        }
        let mut seen = HashSet::new();
        for answer in &mut taken {
            let repeated = answer
                .as_ref()
                .is_ok_and(|checked| !seen.insert(checked.record().url.clone()));
            if repeated {
                *answer = Err(ErrorBody::conflict(
                    "the address is in this request more than once",
                ));
            }
        }

        if check_only {
            return Ok(taken
                .into_iter()
                .map(|answer| match answer {
                    Ok(_) => BatchItem::Accepted,
                    Err(error) => BatchItem::Refused { error },
                })
                .collect());
        }

        // The records, and beside each what is no part of it: a user and a password, and the
        // browser's session (Phase 8, subphase 8B).
        let mut new = Vec::new();
        let mut credentials = Vec::new();
        let mut sessions: Vec<Option<BrowserSession>> = Vec::new();
        let places: Vec<Result<usize, ErrorBody>> = taken
            .into_iter()
            .zip(&sorted)
            .map(|(answer, sorted)| {
                answer.map(|checked| {
                    let session = given.session.as_ref().map(|parts| parts.for_host(checked.host()));
                    let (record, written_into_the_address) = checked.into_parts();
                    let mut download = new_download(&record);
                    download.priority = given.priority;
                    download.paused = given.paused;
                    download.queue = given.queue;
                    download.speed_limit = given.speed_limit;
                    download.category = sorted.category;
                    download.browser = given.browser.map(|browser| browser.as_str().to_owned());
                    download.source_kind = given.source_kind;
                    new.push(download);
                    // What the request gives goes before what was written into the address.
                    credentials.push(given.credentials.clone().or(written_into_the_address));
                    sessions.push(session);
                    new.len() - 1
                })
            })
            .collect();
        // A user and a password, and the browser's session, are stored with their download,
        // sealed, in the same write: where a key is kept for it. Where none is, they are the
        // engine's for this run only.
        let any_secret = credentials.iter().any(Option::is_some) || sessions.iter().any(Option::is_some);
        let stored: Vec<Option<Secret>> = if any_secret && self.can_store_a_secret().await {
            credentials
                .iter()
                .zip(&sessions)
                .map(|(credentials, session)| match (credentials, session) {
                    (None, None) => None,
                    (credentials, session) => Some(Secret {
                        credentials: credentials
                            .as_ref()
                            .map_or_else(|| storage::Credentials::new("", ""), to_be_stored),
                        session: session.as_ref().map(SessionParts::to_be_stored),
                    }),
                })
                .collect()
        } else {
            Vec::new()
        };
        let added = if new.is_empty() {
            Vec::new()
        } else {
            match self.database.add_downloads_with_secrets(new, stored).await {
                Ok(added) => added,
                // A session that does not fit a sealed row (docs/database.md, section 3.4) is
                // refused before anything is on record; the browser keeps its download.
                Err(StorageError::TooLong {
                    column: "ciphertext", ..
                }) => {
                    return Err(ErrorBody::bad_request(
                        "the browser's session is larger than can be kept with the download",
                    ));
                }
                Err(error) => return Err(self.faults.internal("putting downloads on record", &error)),
            }
        };
        let added = if given.private_allowed {
            self.allowed_the_local_network(added).await?
        } else {
            added
        };
        // The metadata of a media item stands beside its download before the download is given
        // a place: a delegated transfer reads its format from it (subphase 8E).
        if let Some((metadata, media_row)) = &given.media {
            for row in &added {
                let mut metadata = metadata.clone();
                metadata.download_id = row.id;
                if let Err(error) = self.database.write_media_metadata(metadata).await {
                    return Err(self
                        .faults
                        .internal("putting the metadata of the media on record", &error));
                }
                self.media.remember_row(unsigned(row.id), media_row.clone());
            }
        }

        for ((row, credentials), session) in added.iter().zip(credentials).zip(sessions) {
            if given.browser.is_some() {
                // A browser handed it over: what its server first answers the engine is the
                // capture's to hear, from the moment the download is given a place.
                self.captures.expect(unsigned(row.id));
            }
            if let Some(credentials) = credentials {
                self.engine.keep_credentials(DownloadId::new(row.id), credentials);
            }
            if let Some(session) = session {
                self.engine.keep_session(DownloadId::new(row.id), session);
            }
            if !given.paused {
                // The user asked for it now. It waits in its queue like any other: one that is
                // idle keeps it (docs/phase-6-plan.md, section 4.2).
                self.queues
                    .push(row.queue_id, unsigned(row.id), Rank::from(given.priority), true);
            }
        }
        self.give_places().await;

        Ok(places
            .into_iter()
            .map(|place| match place.map(|index| added.get(index)) {
                Ok(Some(row)) => BatchItem::Added {
                    download: Box::new(self.summary(row)),
                },
                Ok(None) => BatchItem::Refused {
                    error: self
                        .faults
                        .internal("putting downloads on record", &"a download has no row"),
                },
                Err(error) => BatchItem::Refused { error },
            })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use ipc_protocol::Credentials as GivenCredentials;

    use super::*;

    /// A folder that is absolute on the system the test runs on.
    fn a_folder() -> String {
        std::env::current_dir()
            .expect("a test has a current folder")
            .join("downloads")
            .to_str()
            .expect("the folder of the tests is Unicode text")
            .to_owned()
    }

    fn options() -> AddOptions {
        AddOptions {
            folder: Some(a_folder()),
            ..AddOptions::default()
        }
    }

    fn refused(options: AddOptions) -> ErrorBody {
        match Given::read(Role::Ui, Some(options), None) {
            Ok(_) => panic!("options were taken that should have been refused"),
            Err(error) => error,
        }
    }

    #[test]
    fn options_that_are_left_out_have_their_values() {
        let given = Given::read(Role::Cli, Some(options()), None).unwrap();
        assert_eq!(given.folder, Some(PathBuf::from(a_folder())));
        assert_eq!(given.file_name, None);
        assert_eq!((given.digest, &given.listed), (None, &None));
        // What the request leaves to the category, and to `ask` where the category says
        // nothing (docs/phase-6-plan.md, section 4.6).
        assert_eq!((given.conflict, given.category), (None, None));
        let request = given
            .request("https://files.example/a".to_owned(), &Sorted::default())
            .unwrap();
        assert_eq!(request.conflict, ConflictPolicy::Ask);
        assert_eq!(given.priority, Priority::Normal);
        assert_eq!((given.paused, given.again), (false, false));
        assert_eq!((given.size_cap, given.max_connections), (None, None));
        assert!(given.referrer.is_none() && given.credentials.is_none());
        assert_eq!(given.origin, RequestOrigin::Typed);
    }

    #[test]
    fn what_a_request_gives_is_what_the_engine_is_asked() {
        let digest = "ab".repeat(32);
        let given = Given::read(
            Role::Ui,
            Some(AddOptions {
                file_name: Some("..\\reports/Quarterly: report?.pdf".to_owned()),
                digest: Some(format!("sha-256:{}", digest.to_uppercase())),
                conflict_policy: Some(ConflictPolicy::Rename),
                referrer: Some("https://files.example/page".to_owned()),
                size_cap: Some(5_000_000),
                max_connections: Some(2),
                priority: Some(Priority::High),
                credentials: Some(GivenCredentials {
                    user: "carol".to_owned(),
                    password: "pa55word".to_owned(),
                }),
                start_paused: Some(true),
                again: Some(true),
                ..options()
            }),
            None,
        )
        .unwrap();
        let request = given
            .request("https://files.example/get?id=7".to_owned(), &Sorted::default())
            .unwrap();

        assert_eq!(request.url, "https://files.example/get?id=7");
        assert_eq!(request.destination, PathBuf::from(a_folder()));
        // The name is one a file can have, in the folder and nowhere else.
        assert_eq!(request.file_name.as_deref(), Some("Quarterly_ report_.pdf"));
        // The digest is the user's, read in whichever case its digits were written.
        assert_eq!(
            request.reference,
            Some(Reference::of_the_user(
                Digest::parse(&format!("sha-256:{digest}")).unwrap()
            ))
        );
        // The name as it was written is kept beside the name the file gets: a list of
        // checksums may know the file by either.
        assert_eq!(
            given.name_as_written.as_deref(),
            Some("..\\reports/Quarterly: report?.pdf")
        );
        assert_eq!(request.conflict, ConflictPolicy::Rename);
        assert_eq!(request.referrer.as_deref(), Some("https://files.example/page"));
        assert_eq!(
            (request.size_cap, request.max_connections),
            (Some(5_000_000), Some(2))
        );
        assert_eq!(request.origin, RequestOrigin::Typed);
        assert_eq!(given.priority, Priority::High);
        assert!(given.paused && given.again);
        let credentials = given.credentials.as_ref().unwrap();
        assert_eq!(
            (credentials.username(), credentials.password()),
            ("carol", "pa55word")
        );
    }

    #[test]
    fn who_asks_decides_what_the_address_is_taken_for() {
        for (role, origin) in [
            (Role::Ui, RequestOrigin::Typed),
            (Role::Cli, RequestOrigin::Typed),
            (Role::Browser, RequestOrigin::Captured),
        ] {
            assert_eq!(origin_of(role), origin, "{role:?}");
            assert_eq!(Given::read(role, Some(options()), None).unwrap().origin, origin);
        }
    }

    #[test]
    fn a_download_goes_into_its_own_folder_or_its_categorys_or_the_settings_and_nowhere_else() {
        let of_the_settings = std::env::current_dir()
            .unwrap()
            .join("of-the-settings")
            .to_str()
            .unwrap()
            .to_owned();
        let of_the_category = std::env::current_dir()
            .unwrap()
            .join("of-the-category")
            .to_str()
            .unwrap()
            .to_owned();
        let url = || "https://files.example/a.bin".to_owned();
        let sorted_into_a_folder = Sorted {
            category: Some(7),
            folder: Some(of_the_category.clone()),
            file_name: Some("by rule.bin".to_owned()),
            conflict: Some(ConflictPolicy::Rename),
        };
        // No folder of its own: the category's, and the one the settings name where the
        // category names none; with them the name the category's rule makes, and the
        // category's policy.
        for without in [None, Some(AddOptions::default())] {
            let given = Given::read(Role::Ui, without, Some(&of_the_settings)).unwrap();
            assert_eq!(given.folder, None);
            let plain = given.request(url(), &Sorted::default()).unwrap();
            assert_eq!(plain.destination, PathBuf::from(&of_the_settings));
            assert_eq!((plain.file_name, plain.conflict), (None, ConflictPolicy::Ask));
            let of_a_category = given.request(url(), &sorted_into_a_folder).unwrap();
            assert_eq!(of_a_category.destination, PathBuf::from(&of_the_category));
            assert_eq!(of_a_category.file_name.as_deref(), Some("by rule.bin"));
            assert_eq!(of_a_category.conflict, ConflictPolicy::Rename);
        }
        // A folder of its own goes before the category's and the settings'; so do its name
        // and its policy.
        let given = Given::read(
            Role::Ui,
            Some(AddOptions {
                file_name: Some("own.bin".to_owned()),
                conflict_policy: Some(ConflictPolicy::Skip),
                ..options()
            }),
            Some(&of_the_settings),
        )
        .unwrap();
        assert_eq!(given.folder, Some(PathBuf::from(a_folder())));
        let own = given.request(url(), &sorted_into_a_folder).unwrap();
        assert_eq!(own.destination, PathBuf::from(a_folder()));
        assert_eq!(own.file_name.as_deref(), Some("own.bin"));
        assert_eq!(own.conflict, ConflictPolicy::Skip);
        // And one that is not absolute is refused, whatever the settings name.
        let relative = AddOptions {
            folder: Some("downloads".to_owned()),
            ..AddOptions::default()
        };
        let Err(error) = Given::read(Role::Ui, Some(relative), Some(&of_the_settings)) else {
            panic!("a folder that is not absolute was taken");
        };
        assert_eq!(error.message, "options.folder must be an absolute path");

        // None of the three names one: nothing is guessed, and the refusal names the places.
        for without in [None, Some(AddOptions::default())] {
            let given = Given::read(Role::Ui, without, None).unwrap();
            assert!(!given.can_have_a_folder(false));
            assert!(given.can_have_a_folder(true));
            let Err(error) = given.request(url(), &Sorted::default()) else {
                panic!("a download without a folder was taken");
            };
            assert_eq!(error.code, ErrorCode::PathInvalid);
            assert!(error.message.contains("options.folder"), "{}", error.message);
            assert!(
                error.message.contains("engine.download_folder"),
                "{}",
                error.message
            );
        }
    }

    #[test]
    fn the_text_of_a_checksum_file_is_read_with_the_request_and_is_no_digest_of_the_users() {
        // Until step 9 of Phase 5A such a text was refused as `unsupported`. It is read now,
        // and one in which no digest can be read is refused as a request that is wrong.
        let error = refused(AddOptions {
            checksum_text: Some("0123  file.bin\n".to_owned()),
            ..options()
        });
        assert_eq!(error.code, ErrorCode::BadRequest);
        assert!(
            error.message.starts_with("options.checksum_text holds no digest"),
            "{}",
            error.message
        );

        let digits = "0123456789abcdef".repeat(4);
        let given = Given::read(
            Role::Ui,
            Some(AddOptions {
                checksum_text: Some(format!("{digits}  file.bin\n")),
                ..options()
            }),
            None,
        )
        .unwrap();
        assert!(given.listed.is_some());
        // What the engine is asked says nothing of a digest yet: the line for each download
        // is found when its address has been read.
        let request = given
            .request("https://files.example/file.bin".to_owned(), &Sorted::default())
            .unwrap();
        assert_eq!((given.digest, request.reference), (None, None));
    }

    #[test]
    fn a_folder_has_to_be_absolute_and_a_name_has_to_name_a_file() {
        for folder in ["downloads", ".", "..\\elsewhere", "../elsewhere"] {
            let error = refused(AddOptions {
                folder: Some(folder.to_owned()),
                ..AddOptions::default()
            });
            assert_eq!(error.code, ErrorCode::PathInvalid, "{folder}");
            assert_eq!(error.message, "options.folder must be an absolute path");
        }
        for name in ["...", " ", "/", "\\\\", "a/"] {
            let taken = Given::read(
                Role::Ui,
                Some(AddOptions {
                    file_name: Some(name.to_owned()),
                    ..options()
                }),
                None,
            );
            if name == "a/" {
                // The last component that says something is the name.
                assert_eq!(taken.unwrap().file_name.as_deref(), Some("a"));
                continue;
            }
            let Err(error) = taken else {
                panic!("{name:?} was taken as the name of a file");
            };
            assert_eq!(error.code, ErrorCode::PathInvalid, "{name:?}");
            assert_eq!(
                error.message,
                "options.file_name holds nothing that can be the name of a file"
            );
        }
    }

    #[test]
    fn a_digest_is_an_algorithm_and_its_digits_written_out_or_it_is_refused() {
        let digits = "0123456789abcdef".repeat(4);
        assert_eq!(
            digest_of("digest", &format!("sha-256:{digits}"))
                .unwrap()
                .to_string(),
            format!("sha-256:{digits}")
        );
        // Since step 9 of Phase 5A: every algorithm the engine computes, each with as many
        // digits as its digest has.
        for (name, length) in [
            ("sha-512", 128),
            ("sha-256", 64),
            ("sha-1", 40),
            ("md5", 32),
            ("crc32c", 8),
            ("crc32", 8),
        ] {
            let written = format!("{name}:{}", &digits.repeat(2)[..length]);
            assert_eq!(
                digest_of("options.digest", &written).unwrap().to_string(),
                written
            );
        }
        for wrong in [
            digits.clone(),
            format!("sha-512:{digits}"),
            format!("SHA-256:{digits}"),
            format!("sha-256:{}", &digits[..62]),
            format!("sha-256:{digits}00"),
            format!("sha-256: {}", &digits[..63]),
            format!("sha-256:{}zz", &digits[..62]),
            "sha-256:".to_owned(),
            // Of an algorithm the engine does not compute, or in another length than its own.
            format!("sha-384:{}", &digits.repeat(2)[..96]),
            format!("md5:{digits}"),
            format!("sha-1:{}", &digits[..32]),
            format!("crc32:{}", &digits[..7]),
            format!("sha256:{digits}"),
        ] {
            let error = digest_of("options.digest", &wrong).unwrap_err();
            assert_eq!(error.code, ErrorCode::BadRequest, "{wrong}");
            assert_eq!(
                error.message,
                "options.digest must be the name of an algorithm, a colon and its digest in \
                 hexadecimal, as `sha-256:` and 64 digits are; the algorithms are sha-512, sha-256, sha-1, \
                 md5, crc32c and crc32"
            );
        }
    }
}
