//! The coordinator of a download (docs/download-engine.md).
//!
//! An [`Engine`] holds the settings and the things it is given from outside: a resolver, a clock,
//! the system's setting for proxies, the folders a cloud client synchronises. [`Engine::start`]
//! begins one download and returns a [`Download`], through which the caller follows it and can
//! stop it. [`Engine::inspect`] is the advisory preflight.
//!
//! An engine that is given a place for its records ([`Engine::with_records`]) writes down what
//! each download was asked to do, what the server showed of the file, which parts of the file are
//! on the disk for sure, and where the download stands ([`records`]). An engine without one stores
//! nothing between runs, and a download of it that stops cannot be taken up again.
//!
//! This crate opens no socket and writes no byte of a file itself. Requests go through
//! `network-manager`, the only crate that can open a connection; file content goes through
//! `segment-manager`.

mod asking;
mod board;
mod checkpoints;
mod clock;
mod config;
mod coordinator;
mod files;
mod inspect;
mod limiter;
mod live;
pub mod naming;
mod placement;
mod pump;
mod ranged;
mod rate;
pub mod records;
mod restore;
mod retry;
mod running;
mod tools_fetch;
mod types;
#[cfg(feature = "testing")]
mod witness;

use std::sync::{Arc, OnceLock};

use tokio::sync::{mpsc, watch};
use tokio::task::JoinHandle;

pub use asking::{AddressParts, Checked, NewAddress, address_parts, name_from_address};
pub use clock::{Clock, Sleeping, SystemClock};
#[cfg(feature = "testing")]
pub use config::testing;
pub use config::{EngineConfig, Environment, SystemProxyReader, USER_AGENT};
pub use files::{
    NotRead, NotRemoved, Removal, digest_of_completed_file, remove_completed_file, remove_partial_file,
};
pub use inspect::{FetchedText, Inspection};
pub use ipc_protocol::{
    AttentionKind, ConflictPolicy, Digest, DigestAlgorithm, DigestOrigin, DownloadState, ErrorCode,
    IdentityStrength, IntegrityLevel, NoteKind, RangeSupport,
};
pub use limiter::{Limits, SharedLimit};
pub use network_manager::{
    BrowserSession, BypassError, BypassList, Ceilings, ConnectionCount, ConnectionManager, ConnectionRecord,
    Credentials, EnvironmentSetting, MAX_BYPASS_BYTES, MAX_PROXY_BYTES, Proxy, ProxyError, ProxyKind,
    ProxyRules, ProxySetting, RequestOrigin, Resolver, SystemProxy, TrustSummary, WindowsSetting,
};
use network_manager::{LimitHandle, parse_url};
pub use placement::PARTIAL_EXTENSION;
pub use platform_services::{OriginMark, Provenance};
pub use records::{DownloadId, Records, Recovered};
pub use resource_manager::{Mode, ModeSettings, Tuning, UnknownMode};
pub use retry::Backoff;
use segment_manager::BufferPool;
pub use segment_manager::{
    Hasher, PoolBytes, PoolStatistics, Sha256Digest, SpanLimits, StoredPart, digest_of_file, digests_of_file,
};
pub use tools_fetch::FetchedFile;
pub use types::{
    Activity, Completed, DownloadRequest, Event, Failure, Finished, LARGEST_FILE, OneConnection, Outcome,
    Progress, RecoverError, Reference, Report, Resume, ResumeError, TransferMode,
};

use checkpoints::Checkpoints;
use coordinator::{Coordinator, Membership, Resumption, Secrets, SlowFolders};
use live::Live;
use running::{Asked, Ending, Running};

/// The download engine: settings, surroundings, and the way to start a download.
///
/// An engine has one connection manager and one pool of buffers, and every download it starts
/// registers with both. Copies of an engine share them, and its settings: however many downloads
/// run, the engine's ceiling on connections is one, and so is the memory it uses for file content.
#[derive(Debug, Clone)]
pub struct Engine {
    /// The settings as they are now. A download is given a copy when it starts.
    live: Arc<Live>,
    environment: Environment,
    connections: ConnectionManager,
    pool: BufferPool,
    /// Folders in which files are written in order for the rest of the session.
    slow_folders: SlowFolders,
    /// The records of this engine and the timer that brings them up to date, if it keeps any.
    checkpoints: Option<Arc<Checkpoints>>,
    /// The downloads that are at work.
    running: Arc<Running>,
    /// Credentials that were written into the addresses of this engine's downloads. They are
    /// kept here, in memory, for as long as the engine lives, and nowhere else.
    secrets: Secrets,
    /// The limit on bytes a second for everything this engine transfers
    /// (docs/download-engine.md, section 14). Every download of the engine reserves from it.
    limit: SharedLimit,
}

impl Engine {
    /// An engine that keeps no records: its downloads leave nothing behind but their files, and
    /// one that stops cannot be taken up again.
    pub fn new(config: EngineConfig, environment: Environment) -> Self {
        let connections = ConnectionManager::new(config.ceilings_in_force());
        let pool = BufferPool::new(config.block_size.max(1), config.pool_blocks.max(1));
        let limit = SharedLimit::new(config.speed_limit);
        Self {
            live: Arc::new(Live::new(config)),
            environment,
            connections,
            pool,
            slow_folders: SlowFolders::default(),
            checkpoints: None,
            running: Arc::default(),
            secrets: Secrets::default(),
            limit,
        }
    }

    /// An engine that keeps a record of every download in `records`
    /// (docs/download-engine.md, section 9): written before a download touches its file where
    /// the record then says less, and after the file is on the disk where it then says more.
    /// While a download is at work, its record is brought up to date every
    /// [`EngineConfig::checkpoint_interval`].
    pub fn with_records(config: EngineConfig, environment: Environment, records: Arc<dyn Records>) -> Self {
        let checkpoints = Checkpoints::new(records, config.checkpoint_interval);
        Self {
            checkpoints: Some(checkpoints),
            ..Self::new(config, environment)
        }
    }

    /// The settings of the engine as they are at this moment.
    pub fn config(&self) -> EngineConfig {
        self.live.config()
    }

    /// Puts another resource mode in force, whether downloads are at work or not
    /// (docs/download-engine.md, section 16). Every copy of the engine is the same engine, and
    /// has the mode with it.
    ///
    /// The numbers of the mode hold from this moment: its ceilings on connections, the memory
    /// of the pool and the size of a block for a download that starts from now on, the numbers
    /// of every controller and how often it decides, the rate of progress, and the interval of
    /// the checkpoints. Settings that no mode sets stay as they are.
    ///
    /// Nothing is taken from a download that is at work. Connections it has beyond a ceiling
    /// that has fallen are given up one by one, each when it has finished what it is doing.
    /// Blocks it holds beyond the pool's new bound are its own until they come back, and nobody
    /// is given another until enough have. It keeps the size of block it began with.
    pub fn set_mode(&self, mode: Mode) {
        self.reconfigure(|config| config.take_mode(mode));
        tracing::info!(%mode, "the engine has another resource mode");
    }

    /// Puts a ceiling of the user's own on the connections of one download, or takes it away
    /// (`None`), whether downloads are at work or not. It holds where it is lower than the one
    /// of the mode, from this moment and under every mode that is put in force later.
    ///
    /// As with a mode, nothing is taken from a download that is at work: connections it has
    /// beyond the ceiling are given up one by one, each when it has finished what it is doing.
    /// A number of its own that a download was given holds below this one, as before.
    pub fn limit_connections_per_download(&self, limit: Option<usize>) {
        self.reconfigure(|config| config.connections_per_download_limit = limit);
        tracing::info!(?limit, "the ceiling on the connections of a download is another");
    }

    /// Puts a limit on bytes a second for everything this engine transfers, or takes it away
    /// (`None`), whether downloads are at work or not (docs/download-engine.md, section 14).
    /// It holds from the next piece every connection reads; a limit of a queue or of a
    /// download holds beside it, and the lowest holds. Every copy of the engine is the same
    /// engine, and has the limit with it.
    pub fn set_speed_limit(&self, limit: Option<u64>) {
        self.reconfigure(|config| config.speed_limit = limit);
        tracing::info!(?limit, "the engine has another limit on bytes a second");
    }

    /// The limit on bytes a second for everything, if one is set.
    pub fn speed_limit(&self) -> Option<u64> {
        self.limit.rate()
    }

    /// Puts another setting for proxies in force (docs/download-engine.md, section 12). It is
    /// read when a download starts and when one is taken up again: a download that is at work
    /// goes on the way it went, and goes the new way the next time it is taken up.
    pub fn set_proxy(&self, proxy: ProxySetting) {
        // What is logged of a proxy is its address: `Debug` of the setting prints no user and
        // no password.
        tracing::info!(?proxy, "the engine has another setting for proxies");
        self.reconfigure(|config| config.proxy = proxy);
    }

    /// Changes settings of the engine as a test or a measurement wants them, and puts them in
    /// force as [`Engine::set_mode`] puts those of a mode in force: an interval of a few
    /// milliseconds in place of one of many seconds.
    #[cfg(feature = "testing")]
    pub fn change_settings(&self, change: impl FnOnce(&mut EngineConfig)) {
        self.reconfigure(change);
    }

    /// Changes the settings, and puts in force at once what the engine keeps of them outside
    /// the copy that every download is given.
    fn reconfigure(&self, change: impl FnOnce(&mut EngineConfig)) {
        self.live.change(change, |config| {
            self.connections.set_ceilings(config.ceilings_in_force());
            self.pool
                .resize(config.block_size.max(1), config.pool_blocks.max(1));
            if let Some(checkpoints) = &self.checkpoints {
                checkpoints.set_interval(config.checkpoint_interval);
            }
            if self.limit.rate() != config.speed_limit {
                self.limit.set(config.speed_limit);
            }
        });
    }

    /// The permits of this engine: how many connections are open, and what its hosts have shown.
    pub const fn connections(&self) -> &ConnectionManager {
        &self.connections
    }

    /// The buffers of this engine at this moment, across all of its downloads: how many blocks
    /// are out, the most that ever were, and how many it holds memory for.
    pub fn buffers(&self) -> PoolStatistics {
        self.pool.statistics()
    }

    /// The memory of the engine's buffers at this moment, in bytes. After a change of mode,
    /// blocks of two sizes can be out, and the count of blocks then says less than this does.
    pub fn buffer_bytes(&self) -> PoolBytes {
        self.pool.bytes()
    }

    /// What the engine is busy with at this moment. With every download ended, paused or
    /// stopped it is at rest: nothing of it runs, and nothing of it wakes up.
    pub fn activity(&self) -> Activity {
        Activity {
            downloads: self.running.count(),
            checkpoint_timer: self
                .checkpoints
                .as_ref()
                .is_some_and(|checkpoints| checkpoints.is_ticking()),
            connections: self.connections.open(),
            blocks_in_use: self.pool.statistics().in_use,
        }
    }

    /// Whether the download that is on record as `id` is at work in this engine: started, and
    /// not ended yet.
    pub fn is_at_work(&self, id: DownloadId) -> bool {
        self.running.holds(id)
    }

    /// Ends the engine in order: every download that is at work is told to end, and this
    /// returns when each of them has handed its bytes to the disk, taken its last checkpoint,
    /// closed its file, and come to rest. A download that was at work is queued again
    /// ([`Outcome::Requeued`]) and goes on at the next start; one that the user has paused or
    /// stopped a moment before stays what the user said.
    ///
    /// From here on the engine, and every copy of it, starts nothing: a download that is
    /// started all the same is queued at once.
    pub async fn end_in_order(&self) {
        self.running.end_all().await;
    }

    /// What the start of an engine does with the records of the run before it
    /// (docs/download-engine.md, section 9): to be called once, before anything is started or
    /// taken up.
    ///
    /// A download that is on record as at work was at work when that run ended without warning.
    /// It is queued again and marked as not stopped in order, so that its partial file is not
    /// taken for one that was closed in order; a wait before its next attempt that is not over
    /// stays on record. A download whose file was being finished is named and left as it is:
    /// when it is taken up, what is on the disk decides whether the file is finished from its
    /// checks or is in place already. Nothing else is touched, and no partial file is.
    ///
    /// # Errors
    ///
    /// If the engine keeps no records, if a download of it is at work, or if the records cannot
    /// be written; nothing is changed then.
    pub async fn recover(&self) -> Result<Recovered, RecoverError> {
        let Some(checkpoints) = &self.checkpoints else {
            return Err(RecoverError::NoRecords);
        };
        let at_work = self.running.count();
        if at_work > 0 {
            return Err(RecoverError::AtWork(at_work));
        }
        checkpoints.recover().await.map_err(RecoverError::Records)
    }

    /// Starts a download. It runs as a task of the tokio runtime this is called in, so it goes on
    /// whatever the caller does next.
    ///
    /// # Panics
    ///
    /// If called outside a tokio runtime.
    pub fn start(&self, request: DownloadRequest) -> Download {
        let (progress_sender, progress) = watch::channel(Progress::initial());
        // Events are few: a state, a retry, a note. The channel has no bound, so that a download
        // never waits for a listener. A caller that does not read them holds a few hundred bytes
        // for each until it lets go of the handle.
        let (event_sender, events) = mpsc::unbounded_channel();
        let (stop, stop_receiver) = watch::channel(false);
        let stop = Arc::new(stop);
        let asked = Arc::new(Asked::default());
        let id = Arc::new(OnceLock::new());
        let place = self.running.enter(&id, &stop, &asked);
        // All weights are equal until downloads have priorities (Phase 6).
        let connections = self.connections.register(1);
        let limit = connections.limit_handle();
        // The engine's limit, no queue's, and the download's own.
        let limits = Limits::new(self.limit.clone(), None, request.speed_limit);
        let coordinator = Coordinator::new(
            Arc::clone(&self.live),
            self.environment.clone(),
            request,
            Membership {
                connections,
                // From here on two blocks of the pool are kept for this download.
                buffers: self.pool.register(),
                slow_folders: self.slow_folders.clone(),
                checkpoints: self.checkpoints.clone(),
                id: Arc::clone(&id),
                asked: Arc::clone(&asked),
                place,
                secrets: self.secrets.clone(),
                resumption: None,
                limits: limits.clone(),
            },
            progress_sender,
            event_sender,
            stop_receiver,
        );
        Download {
            progress,
            events,
            stop,
            asked,
            limit,
            limits,
            task: tokio::spawn(coordinator.run()),
            id,
        }
    }

    /// Takes up a download that is on record: one that was paused or stopped, that failed or
    /// waits for a decision, or that was at work when the program ended
    /// (docs/download-engine.md, section 10).
    ///
    /// What its partial file holds is checked against its record first. The first request then
    /// starts at the original address, so that the redirects are walked anew, and asks for bytes
    /// that are missing; with a strong entity tag it is conditional on it, and without one the
    /// last bytes that are held are fetched again and compared before anything is added. A file
    /// that is the same goes on from where it was. One that has changed starts over.
    ///
    /// A download whose record holds the whole file asks no server for anything: its file is
    /// finished from its checks. If the run before had given the file its final name already
    /// and ended before its record said so, the file is found there, and what was left to do
    /// is done (docs/download-engine.md, section 18).
    ///
    /// Credentials that were written into the address are not on record. A download continues
    /// with them in the engine that started it; in another one, a server that asks for them
    /// leaves the download waiting.
    ///
    /// # Errors
    ///
    /// If the engine keeps no records, the download is not on record, is at work in this engine,
    /// or is complete; or if the record cannot be read.
    ///
    /// # Panics
    ///
    /// If called outside a tokio runtime.
    pub async fn resume(&self, id: DownloadId, how: Resume) -> Result<Download, ResumeError> {
        self.resume_under(id, how, None).await
    }

    /// As [`Engine::resume`], with the download under the limit of its queue, where the queue
    /// has one (docs/download-engine.md, section 14): its connections reserve from it beside
    /// the engine's limit and the download's own, which its record holds.
    ///
    /// # Errors
    ///
    /// As for [`Engine::resume`].
    ///
    /// # Panics
    ///
    /// If called outside a tokio runtime.
    pub async fn resume_under(
        &self,
        id: DownloadId,
        how: Resume,
        queue_limit: Option<SharedLimit>,
    ) -> Result<Download, ResumeError> {
        let Some(checkpoints) = self.checkpoints.clone() else {
            return Err(ResumeError::NoRecords);
        };
        let (progress_sender, progress) = watch::channel(Progress::initial());
        let (event_sender, events) = mpsc::unbounded_channel();
        let (stop, stop_receiver) = watch::channel(false);
        let stop = Arc::new(stop);
        let asked = Arc::new(Asked::default());
        // Its place is taken before the record is read: of two who ask at once, one is refused.
        let Some((place, cell)) = self.running.enter_recorded(id, &stop, &asked) else {
            return Err(ResumeError::AtWork(id));
        };
        let record = checkpoints
            .load(id)
            .await
            .map_err(ResumeError::Records)?
            .ok_or(ResumeError::NotOnRecord(id))?;
        if record.state == DownloadState::Completed {
            return Err(ResumeError::Completed(id));
        }

        let request = DownloadRequest {
            url: record.url.clone(),
            destination: record.destination.clone().into(),
            // The name the file has, without the number that was added to it: the download
            // keeps its name whatever the server proposes now.
            file_name: record
                .base_name
                .clone()
                .or_else(|| Some(record.file_name.clone()).filter(|name| !name.is_empty())),
            reference: record.reference,
            conflict: how.conflict.unwrap_or(record.conflict),
            origin: record.origin,
            referrer: record.referrer.clone(),
            size_cap: record.size_cap,
            max_connections: record
                .max_connections
                .map(|limit| usize::try_from(limit).unwrap_or(usize::MAX)),
            speed_limit: record.speed_limit,
            private_allowed: record.private_allowed,
        };
        let connections = self.connections.register(1);
        let limit = connections.limit_handle();
        let limits = Limits::new(self.limit.clone(), queue_limit, record.speed_limit);
        let coordinator = Coordinator::new(
            Arc::clone(&self.live),
            self.environment.clone(),
            request,
            Membership {
                connections,
                buffers: self.pool.register(),
                slow_folders: self.slow_folders.clone(),
                checkpoints: Some(checkpoints),
                id: Arc::clone(&cell),
                asked: Arc::clone(&asked),
                place,
                secrets: self.secrets.clone(),
                resumption: Some(Resumption { record, how }),
                limits: limits.clone(),
            },
            progress_sender,
            event_sender,
            stop_receiver,
        );
        Ok(Download {
            progress,
            events,
            stop,
            asked,
            limit,
            limits,
            task: tokio::spawn(coordinator.run()),
            id: cell,
        })
    }

    /// Checks what downloads are asked to do, as each of them checks it before its first
    /// request, and puts nothing on record: the address is one the engine takes, the destination
    /// is a folder that is there, and the name is one a file can have. No server is asked
    /// anything. The answers are in the order of the requests, and each request is taken or
    /// refused by itself.
    ///
    /// A request that is taken comes back as the record its download would get
    /// ([`Checked`]). Whoever keeps the records of this engine can put it on record itself and
    /// have the download run with [`Engine::resume`]: a record that holds nothing is a download
    /// that has not begun.
    ///
    /// What a refusal says repeats nothing of the address it refuses.
    pub async fn check(&self, requests: Vec<DownloadRequest>) -> Vec<Result<Checked, Failure>> {
        let count = requests.len();
        match coordinator::blocking(move || asking::check_all(&requests)).await {
            Ok(answers) => answers,
            Err(failure) => vec![Err(failure); count],
        }
    }

    /// Looks at a folder a download is to go into, and returns it as a record names it: absolute.
    ///
    /// # Errors
    ///
    /// `path_invalid` if it is not a folder that is there.
    pub async fn check_folder(&self, folder: std::path::PathBuf) -> Result<String, Failure> {
        coordinator::blocking(move || {
            let folder = files::checked_destination(&folder)?;
            asking::recorded_path(&folder)
        })
        .await?
    }

    /// Keeps a user and a password for the download that is on record as `id`: in memory, for
    /// as long as the engine lives, and nowhere else. The download asks with them when it is
    /// taken up, as it does with credentials that were written into its address.
    pub fn keep_credentials(&self, id: DownloadId, credentials: Credentials) {
        self.secrets.keep(id, credentials);
    }

    /// Lets go of the credentials that are kept for download `id`, if any are, and of the
    /// browser's session with them.
    pub fn forget_credentials(&self, id: DownloadId) {
        self.secrets.forget(id);
    }

    /// Keeps the browser's session for the download that is on record as `id` (Phase 8,
    /// subphase 8B): in memory, for as long as the engine lives, and nowhere else. The
    /// download's requests go with its cookies and its user agent to the hosts the session
    /// covers, and to no other host (docs/security.md, section 8).
    pub fn keep_session(&self, id: DownloadId, session: BrowserSession) {
        self.secrets.keep_session(id, session);
    }

    /// Lets go of the browser's session that is kept for download `id`, if one is; credentials
    /// kept for it stay.
    pub fn forget_session(&self, id: DownloadId) {
        self.secrets.forget_session(id);
    }

    /// Whether the browser's session is kept for download `id`.
    pub fn has_session(&self, id: DownloadId) -> bool {
        self.secrets.has_session(id)
    }

    /// The numbers of the downloads the browser's session is kept for, as of now: for a list
    /// that is read beside the engine.
    pub fn with_sessions(&self) -> std::collections::HashSet<i64> {
        self.secrets.with_sessions()
    }

    /// Reads a new address for a download whose address on record is `was`, as every address
    /// is read: as a browser reads it, by the engine's rules, with a user and a password that
    /// were written into it taken out. Nothing is changed and no server is asked anything.
    ///
    /// # Errors
    ///
    /// `url_invalid` for an address the engine does not take. What the refusal says repeats
    /// nothing of the address.
    pub fn read_new_address(&self, was: &str, url: &str) -> Result<NewAddress, Failure> {
        asking::read_new_address(was, url)
    }

    /// The download on record as `id` has been given `address`, and its record says so. What
    /// the engine keeps for it in memory follows: credentials that were written into the new
    /// address are kept for it; and if the new address leads to another party than the old
    /// one and names none, those that were kept are let go of, because they were that other
    /// party's and are sent to nobody else.
    pub fn take_new_address(&self, id: DownloadId, address: NewAddress) {
        let same_origin = address.same_origin();
        match address.into_credentials() {
            Some(credentials) => self.secrets.keep(id, credentials),
            None if !same_origin => self.secrets.forget(id),
            None => {}
        }
    }

    /// Asks the server about a file without fetching it: name, size, type, and what it says or
    /// shows about ranges. Advisory; a download learns all of this again from its own first
    /// request.
    ///
    /// # Errors
    ///
    /// `url_invalid` for an address the engine does not accept; `proxy_setting` if the engine
    /// follows the system's setting for proxies and that setting cannot be followed;
    /// `size_limit` if the server states a size beyond [`LARGEST_FILE`]; otherwise the failure
    /// of the request, or what the server's status means.
    pub async fn inspect(&self, url: &str, origin: RequestOrigin) -> Result<Inspection, Failure> {
        let config = self.live.config();
        inspect::inspect(&config, &self.environment, &self.connections, url, origin).await
    }

    /// Fetches the text of a checksum file (docs/roadmap.md, D85): one request by the rules of a
    /// download's first request, through the way in force, read to its end where that lies
    /// within `most` bytes. Nothing is put on record and nothing is written to the disk.
    ///
    /// # Errors
    ///
    /// `url_invalid` for an address the engine does not accept; `proxy_setting` as for a
    /// preflight; `size_limit` for a text longer than `most`; `http_error` for an answer that is
    /// no text; otherwise the failure of the request, or what the server's status means.
    pub async fn fetch_text(
        &self,
        url: &str,
        origin: RequestOrigin,
        most: usize,
    ) -> Result<FetchedText, Failure> {
        let config = self.live.config();
        inspect::fetch_text(&config, &self.environment, &self.connections, url, origin, most).await
    }

    /// Fetches the asset of a tool's release to `file` (Phase 8, subphase 8C; docs/phase-8-plan.md,
    /// section 4.4): one `GET` by the rules of a download's first request, redirects followed as
    /// the engine follows them, the bytes written and hashed as they arrive, at most `cap` of
    /// them; `progress` is told the bytes so far. Nothing is put on record, and a file that is
    /// not fetched whole is removed.
    ///
    /// # Errors
    ///
    /// `url_invalid` for an address the engine does not accept, or one with a sign-in in it;
    /// `proxy_setting` as for a preflight; `size_limit` beyond `cap`; otherwise the failure of
    /// the request, or what the server's status means.
    pub async fn fetch_to_file(
        &self,
        url: &str,
        origin: RequestOrigin,
        file: &std::path::Path,
        cap: u64,
        progress: &(dyn Fn(u64) + Send + Sync),
    ) -> Result<FetchedFile, Failure> {
        let config = self.live.config();
        let target = tools_fetch::FileTarget { file, cap, progress };
        tools_fetch::fetch_to_file(&config, &self.environment, &self.connections, url, origin, target).await
    }

    /// Sends one `GET` to `url` and follows nothing: where the server redirects to, made
    /// absolute, or `None` for an answer that is no redirect (the check for a newer release of
    /// a tool, docs/phase-8-plan.md, section 4.4). The body of the answer is not read.
    ///
    /// # Errors
    ///
    /// `url_invalid`, `proxy_setting` and `redirect_invalid` as the fetches above; otherwise
    /// the failure of the request.
    pub async fn redirect_target(&self, url: &str, origin: RequestOrigin) -> Result<Option<String>, Failure> {
        let config = self.live.config();
        tools_fetch::redirect_target(&config, &self.environment, &self.connections, url, origin).await
    }

    /// Judges an address the media manager is to hand to a tool for a probe (Phase 8,
    /// subphase 8D; docs/phase-8-plan.md, section 4.7), and gives it as the tool is given it:
    /// read as a download's address is, with no sign-in in it and no fragment, and not an
    /// address of the local network written as one. Nothing is asked of any server.
    ///
    /// # Errors
    ///
    /// `url_invalid` for an address the engine does not accept, or one with a sign-in in it;
    /// `url_blocked` for an address of the local network written as one.
    pub fn probe_address(&self, url: &str) -> Result<String, Failure> {
        tools_fetch::probe_address(&self.environment, url)
    }

    /// What a tool is given of the proxy setting for a request of `url` (Phase 8, Decisions F
    /// and M): the proxy the setting in force names for that address, written without a user
    /// and a password, or nothing where the address goes to its source.
    ///
    /// # Errors
    ///
    /// `url_invalid` for an address the engine does not accept; `proxy_needs_sign_in` where
    /// the proxy in force has a sign-in, which is never given to a tool; `proxy_setting` where
    /// the system's setting cannot be followed.
    pub fn proxy_for_tool(&self, url: &str) -> Result<Option<String>, Failure> {
        let config = self.live.config();
        tools_fetch::proxy_for_tool(&config, &self.environment, url)
    }

    /// Holds one connection of this engine's budget for a transfer the engine does not make
    /// itself: the delegated transfer of a media item by the tool (Phase 8, subphase 8E;
    /// docs/phase-8-plan.md, section 4.8), which counts as one connection to the host of
    /// `url` for as long as the hold is kept, under the ceilings of the mode and of the host
    /// as every connection does. Waits for room where there is none.
    ///
    /// # Errors
    ///
    /// `url_invalid` for an address the engine does not accept.
    pub async fn hold_a_connection(&self, url: &str) -> Result<ConnectionHold, Failure> {
        let parsed = parse_url(url).map_err(|error| asking::url_refusal(&error))?;
        let origin = parsed.url.origin();
        let slot = self.connections.register(1);
        let permit = slot.acquire(&origin).await;
        Ok(ConnectionHold {
            _permit: permit,
            _slot: slot,
        })
    }
}

/// One connection of the engine's budget, held for a transfer the engine does not make itself
/// ([`Engine::hold_a_connection`]), and given back when this is dropped.
pub struct ConnectionHold {
    _permit: network_manager::Permit,
    _slot: network_manager::DownloadSlot,
}

impl std::fmt::Debug for ConnectionHold {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("ConnectionHold")
    }
}

/// A download that has been started.
///
/// Dropping this stops the download: a download nobody can follow or stop does not go on by
/// itself.
#[derive(Debug)]
pub struct Download {
    progress: watch::Receiver<Progress>,
    events: mpsc::UnboundedReceiver<Event>,
    /// The signal that tells the download to end. This handle is the only one to own it, so
    /// that letting go of the handle closes it.
    stop: Arc<watch::Sender<bool>>,
    /// Which end was meant.
    asked: Arc<Asked>,
    /// The limit on connections that this download has of its own. Holding it holds nothing of
    /// the download.
    limit: LimitHandle,
    /// The speed limits the download reads under: the engine's, its queue's and its own.
    limits: Limits,
    task: JoinHandle<Finished>,
    id: Arc<OnceLock<DownloadId>>,
}

impl Download {
    /// The number the download is on record under. `None` in an engine that keeps no records,
    /// and until the download is on record: it is once what it was asked to do has been found
    /// well formed, which is before its first request. A download whose address or destination
    /// cannot be used is never on record.
    pub fn id(&self) -> Option<DownloadId> {
        self.id.get().copied()
    }

    /// The numbers of the download at this moment.
    pub fn progress(&self) -> Progress {
        *self.progress.borrow()
    }

    /// A receiver that is woken whenever the numbers change. The engine publishes them at most
    /// every [`EngineConfig::progress_interval`], and only when something happened.
    pub fn watch_progress(&self) -> watch::Receiver<Progress> {
        self.progress.clone()
    }

    /// The next event. `None` when the download has ended and every event has been taken.
    pub async fn next_event(&mut self) -> Option<Event> {
        self.events.recv().await
    }

    /// Gives the download another limit on its connections than the one it began with, while
    /// it is at work: `limit` at the most, and never more than the mode allows; `None` for as
    /// many as the mode allows.
    ///
    /// A lower limit closes nothing: the connections the download has too many of are given up
    /// one by one, each when it has finished what it is doing. With a higher one the download's
    /// controller decides, at its next epoch, whether a further connection is worth trying. The
    /// record of the download is not changed by this: it says what the download is given when
    /// it is next taken up, and whoever keeps the records writes it there.
    pub fn set_max_connections(&self, limit: Option<usize>) {
        self.limit.set(limit);
    }

    /// Gives the download another limit on bytes a second of its own, or none (`None`), while
    /// it is at work (docs/download-engine.md, section 14). It holds from the next piece its
    /// connections read. The record of the download is not changed by this: whoever keeps the
    /// records writes it there.
    pub fn set_speed_limit(&self, limit: Option<u64>) {
        self.limits.set_own_limit(limit);
    }

    /// Puts the download under the limit of another queue, or under none, while it is at work:
    /// it moved to that queue. Holds from the next piece its connections read.
    pub fn set_queue_limit(&self, limit: Option<SharedLimit>) {
        self.limits.set_queue_limit(limit);
    }

    /// Tells the download to stop. What was fetched so far is kept in its partial file, and
    /// [`Download::finished`] returns soon after, with [`Outcome::Stopped`]. A download that
    /// was paused a moment before is stopped all the same.
    pub fn stop(&self) {
        self.asked.say(Ending::Stop);
        self.stop.send_replace(true);
    }

    /// Tells the download to pause. Every connection ends at once and hands the bytes it holds
    /// to the disk, a last checkpoint is taken, and the file is closed;
    /// [`Download::finished`] returns when that is done, with [`Outcome::Paused`]. A download
    /// that has ended already, or that completes before it hears of this, ends as it does.
    ///
    /// A file that arrives as one stream, from a server that sends no parts of it, can be
    /// paused and cannot be continued: it starts over when it is taken up again, and the
    /// download says so.
    pub fn pause(&self) {
        self.asked.say(Ending::Pause);
        self.stop.send_replace(true);
    }

    /// Tells the download to give its place back: it ends as a download does when the engine
    /// ends in order, at once and with everything it holds, and its record says that it is
    /// `queued`; [`Download::finished`] returns with [`Outcome::Requeued`]. For a queue that
    /// is stopped while its downloads are at work (docs/phase-6-plan.md, section 4.2): they
    /// wait for their queue, and nobody has paused them.
    pub fn give_back(&self) {
        self.asked.say(Ending::Quit);
        self.stop.send_replace(true);
    }

    /// Ends the download as a program that is ended by force ends it: at once and wherever it
    /// is, with nothing closed in order and nothing more put on record. For tests of what the
    /// next start makes of what is left.
    ///
    /// What the download had handed to the writer of its file is still written, as bytes are
    /// that the system has taken from a program before it is ended; the file is closed a moment
    /// after this returns.
    #[cfg(feature = "testing")]
    pub async fn abandon(self) {
        let Self { task, stop, .. } = self;
        task.abort();
        // The task has ended when this returns, and everything it held is let go of.
        let _ = task.await;
        drop(stop);
    }

    /// Waits for the download to end and returns its outcome and the facts about it.
    pub async fn finished(self) -> Finished {
        let Self { task, stop, .. } = self;
        let finished = task.await;
        // The download was not to be stopped by this handle going away while it was waited for.
        drop(stop);
        finished.unwrap_or_else(|error| Finished {
            outcome: Outcome::Failed(Failure::new(
                ErrorCode::Internal,
                format!("the download task did not finish: {error}"),
            )),
            report: Report::empty(DownloadState::Failed),
        })
    }
}
