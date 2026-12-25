//! The tools of the media manager, as the download service serves them (Phase 8, subphase 8C;
//! docs/phase-8-plan.md, sections 2.4, 2.5 and 4.4; docs/api.md, section 1.21): `tools.list`,
//! `tools.install`, `tools.remove`, `tools.use_own` and `tools.check`, the events
//! `tools.progress` and `tools.changed`, and the user's own copies kept as rows of the
//! settings (`tools.own.<tool>`).
//!
//! The inventory is `media-manager`'s ([`media_manager::tools::Inventory`]); what it fetches,
//! it fetches through the engine's own network code ([`EngineFetcher`]), by the rules of a
//! download's first request. Each word waits for a program to answer `--version`, or for a
//! server, so each is answered beside the service's task; one fetch runs at a time, and a
//! second asked meanwhile is refused as `conflict`.
//!
//! These words are served whether or not the user acknowledged the Media page's words
//! (Decision M): a tool may be fetched before the media features are used, and the
//! acknowledgement holds `media.probe`, `media.enqueue` and the playlists alone.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use download_engine::{Engine, RequestOrigin};
use ipc_protocol::{
    CheckToolParams, ErrorBody, ErrorCode, Event, InstallToolParams, JsRuntimeChoice, RemoveToolParams, Tool,
    ToolProgress, UseOwnToolParams,
};
use media_manager::tools::{
    CheckError, FetchError, FetchFuture, Fetched, Fetcher, InstallError, Inventory, OnProgress, OwnError,
    SystemStarter, sweep_temporary,
};
use storage::Database;
use tokio::sync::mpsc;

use super::{Service, encode};
use crate::router::{Responder, RouterMessage};

/// What the service holds of the tools.
pub(super) struct Tools {
    pub(super) inventory: Arc<Inventory>,
    fetcher: Arc<dyn Fetcher>,
    /// Whether a fetch is under way: one at a time.
    fetching: Arc<AtomicBool>,
}

impl Tools {
    /// The tools over `folder`, the tools folder of the data folder, fetching through
    /// `fetcher`: the engine's, unless a test gives another; looked for on the process's own
    /// `PATH`, unless a test gives another.
    pub(super) fn new(
        folder: PathBuf,
        fetcher: Arc<dyn Fetcher>,
        search_path: Option<std::ffi::OsString>,
    ) -> Self {
        let starter = Arc::new(SystemStarter);
        // What a run ended by force left in the tools' temporary folder (the unpacked copy of
        // the official yt-dlp, about 31 MB a run) goes at a start, when no tool runs.
        match sweep_temporary(&folder) {
            Ok(0) => {}
            Ok(bytes) => tracing::info!(bytes, "the temporary folder of the tools was swept"),
            Err(error) => tracing::warn!(
                error = %error,
                "the temporary folder of the tools could not be swept"
            ),
        }
        let inventory = match search_path {
            Some(path) => {
                Inventory::with_path(folder, starter, path, std::env::current_dir().unwrap_or_default())
            }
            None => Inventory::new(folder, starter),
        };
        Self {
            inventory: Arc::new(inventory),
            fetcher,
            fetching: Arc::new(AtomicBool::new(false)),
        }
    }

    /// Reads the user's own copies from the settings' rows, at a start. A row whose tool this
    /// build does not know is left alone.
    pub(super) async fn read_own_copies(&self, database: &Database) {
        let Ok(rows) = database.own_tools().await else {
            return;
        };
        for (tool, path) in rows {
            if let Some(tool) = Tool::ALL.iter().find(|known| known.as_str() == tool) {
                self.inventory.set_own(*tool, Some(PathBuf::from(path)));
            }
        }
    }
}

/// The engine's network code as the tools' fetcher: every fetch is a request by the rules of
/// a download the user typed (`RequestOrigin::Typed`, since every fetch is the user's click),
/// through the way in force.
pub(super) struct EngineFetcher {
    pub(super) engine: Engine,
}

impl Fetcher for EngineFetcher {
    fn fetch_to_file<'a>(
        &'a self,
        address: &'a str,
        file: &'a Path,
        cap: u64,
        progress: OnProgress<'a>,
    ) -> FetchFuture<'a, Fetched> {
        Box::pin(async move {
            let fetched = self
                .engine
                .fetch_to_file(address, RequestOrigin::Typed, file, cap, progress)
                .await
                .map_err(|failure| fetch_error(&failure, cap))?;
            Ok(Fetched {
                bytes: fetched.bytes,
                sha256: fetched.sha256,
            })
        })
    }

    fn fetch_text<'a>(&'a self, address: &'a str, cap: usize) -> FetchFuture<'a, String> {
        Box::pin(async move {
            let fetched = self
                .engine
                .fetch_text(address, RequestOrigin::Typed, cap)
                .await
                .map_err(|failure| fetch_error(&failure, u64::try_from(cap).unwrap_or(u64::MAX)))?;
            Ok(fetched.text)
        })
    }

    fn redirect_target<'a>(&'a self, address: &'a str) -> FetchFuture<'a, Option<String>> {
        Box::pin(async move {
            self.engine
                .redirect_target(address, RequestOrigin::Typed)
                .await
                .map_err(|failure| fetch_error(&failure, 0))
        })
    }
}

/// The engine's failure as the tools name one.
fn fetch_error(failure: &download_engine::Failure, cap: u64) -> FetchError {
    match failure.code {
        ErrorCode::UrlInvalid | ErrorCode::UrlBlocked | ErrorCode::ProxySetting => {
            FetchError::Refused(failure.detail.clone())
        }
        ErrorCode::SizeLimit => FetchError::TooLarge { cap },
        ErrorCode::Http403 => FetchError::Status(403),
        ErrorCode::Http404 => FetchError::Status(404),
        ErrorCode::Http429 => FetchError::Status(429),
        ErrorCode::Http503 => FetchError::Status(503),
        _ => FetchError::Failed(format!("{}: {}", failure.code, failure.detail)),
    }
}

/// How often `tools.progress` is sent at the most: twice a second.
const PROGRESS_INTERVAL: Duration = Duration::from_millis(500);

/// What a fetch that failed is answered with.
fn install_refusal(error: &InstallError) -> ErrorBody {
    match error {
        InstallError::NotFetchable => ErrorBody::unsupported("tools.install for that tool or version"),
        InstallError::Fetch(FetchError::Refused(reason)) => {
            ErrorBody::new(ErrorCode::UrlBlocked, reason.clone())
        }
        InstallError::Fetch(FetchError::Status(status)) => ErrorBody::new(
            ErrorCode::HttpError,
            format!("the release host answered {status}"),
        ),
        InstallError::Fetch(FetchError::TooLarge { cap }) => ErrorBody::new(
            ErrorCode::SizeLimit,
            format!("the file is larger than the {cap} bytes the release names"),
        ),
        InstallError::Fetch(FetchError::Failed(reason)) => {
            ErrorBody::new(ErrorCode::NetReset, reason.clone())
        }
        InstallError::Fetch(FetchError::Io(error)) => {
            ErrorBody::new(ErrorCode::FsPermission, error.to_string())
        }
        InstallError::NoDigest => ErrorBody::new(
            ErrorCode::HashMismatch,
            "the release's checksum file names no digest for the asset",
        ),
        InstallError::ChecksumMismatch => ErrorBody::new(
            ErrorCode::HashMismatch,
            "the file that arrived is not the one the project published: its digest differs",
        ),
        InstallError::Zip(error) => ErrorBody::new(ErrorCode::PartCorrupt, error.to_string()),
        // With its reason (could not be started, a limit passed, the code it ended with, or
        // what it printed instead), so that a broken copy is told apart from another program.
        InstallError::NotAnswering(why) => ErrorBody::new(
            ErrorCode::PartCorrupt,
            format!("the program that arrived did not say its version ({why}), and was removed"),
        ),
        InstallError::Io(error) => ErrorBody::new(ErrorCode::FsPermission, error.to_string()),
    }
}

fn own_refusal(error: &OwnError) -> ErrorBody {
    match error {
        OwnError::NotAbsolute | OwnError::NotAFile | OwnError::UnderTheToolsFolder => {
            ErrorBody::new(ErrorCode::PathInvalid, error.to_string())
        }
        OwnError::NotTheProgram { .. } | OwnError::NotAnswering(_) => {
            ErrorBody::bad_request(error.to_string())
        }
    }
}

fn check_refusal(error: &CheckError) -> ErrorBody {
    match error {
        CheckError::NotCheckable => ErrorBody::unsupported("tools.check for that tool"),
        CheckError::Pinned => ErrorBody::new(
            ErrorCode::Unsupported,
            "the release of that tool is pinned; a newer one is a change of the program",
        ),
        CheckError::Fetch(FetchError::Refused(reason)) => {
            ErrorBody::new(ErrorCode::UrlBlocked, reason.clone())
        }
        CheckError::Fetch(FetchError::Status(status)) => ErrorBody::new(
            ErrorCode::HttpError,
            format!("the release page answered {status}"),
        ),
        CheckError::Fetch(error) => ErrorBody::new(ErrorCode::NetReset, error.to_string()),
        CheckError::NoRedirect | CheckError::NotAReleasePage | CheckError::NotATag => {
            ErrorBody::new(ErrorCode::RedirectInvalid, error.to_string())
        }
    }
}

/// Publishes `event` from beside the service's task.
fn publish_from_beside(router: &mpsc::UnboundedSender<RouterMessage>, event: Event) {
    let _ = router.send(RouterMessage::Publish(Box::new(event)));
}

impl Service {
    /// The runtime the user chose, as the settings hold it.
    fn runtime_choice(&self) -> JsRuntimeChoice {
        self.settings.media.js_runtime
    }

    /// `tools.list`: every tool as it stands. Each copy is asked for its version once, so the
    /// first listing waits for the programs; it is answered beside this task.
    pub(super) fn tools_list(&mut self, respond: Responder) {
        let inventory = Arc::clone(&self.tools.inventory);
        let choice = self.runtime_choice();
        self.beside(async move {
            respond.answer(encode(inventory.list(choice).await));
        });
    }

    /// `tools.install`: fetches the pinned release, or the one named, and answers with every
    /// tool as it stands once the fetch is done; `tools.progress` meanwhile, at most twice a
    /// second, and `tools.changed` at the end. One fetch at a time.
    pub(super) fn tools_install(&mut self, params: InstallToolParams, respond: Responder) {
        if self
            .tools
            .fetching
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            respond.answer(Err(ErrorBody::conflict(
                "a tool is being fetched already; one at a time",
            )));
            return;
        }
        let inventory = Arc::clone(&self.tools.inventory);
        let fetcher = Arc::clone(&self.tools.fetcher);
        let fetching = Arc::clone(&self.tools.fetching);
        let router = self.router.clone();
        let choice = self.runtime_choice();
        self.beside(async move {
            let tool = params.tool;
            let version = params.version.clone();
            let said_version = version
                .clone()
                .unwrap_or_else(|| media_manager::tools::pin_of(tool).version.to_owned());
            let total = version.is_none().then(|| media_manager::tools::pin_of(tool).size);
            // The first report goes out at once, and the next not within half a second of it.
            let last_said = Mutex::new(Instant::now() - PROGRESS_INTERVAL);
            let progress = |bytes: u64| {
                let mut last = last_said.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                if last.elapsed() < PROGRESS_INTERVAL {
                    return;
                }
                *last = Instant::now();
                publish_from_beside(
                    &router,
                    Event::ToolsProgress(ToolProgress {
                        tool,
                        version: said_version.clone(),
                        bytes,
                        total,
                    }),
                );
            };
            let installed = inventory.install(fetcher.as_ref(), tool, version.as_deref(), &progress).await;
            fetching.store(false, Ordering::Release);
            let answer = match installed {
                Ok(installed) => {
                    tracing::info!(tool = %tool, version = installed.version, "a tool was fetched and verified");
                    let tools = inventory.list(choice).await;
                    publish_from_beside(&router, Event::ToolsChanged(tools.clone()));
                    encode(tools)
                }
                Err(error) => {
                    tracing::warn!(tool = %tool, %error, "a tool was not fetched");
                    Err(install_refusal(&error))
                }
            };
            respond.answer(answer);
        });
    }

    /// `tools.remove`: removes a version the program fetched, and nothing of the user's.
    pub(super) fn tools_remove(&mut self, params: RemoveToolParams, respond: Responder) {
        if self.tools.fetching.load(Ordering::Acquire) {
            respond.answer(Err(ErrorBody::conflict(
                "a tool is being fetched; wait for the fetch to end",
            )));
            return;
        }
        let inventory = Arc::clone(&self.tools.inventory);
        let router = self.router.clone();
        let choice = self.runtime_choice();
        self.beside(async move {
            let removed = inventory.remove(params.tool, &params.version);
            let answer = match removed {
                Ok(()) => {
                    tracing::info!(tool = %params.tool, version = params.version, "a fetched tool was removed");
                    let tools = inventory.list(choice).await;
                    publish_from_beside(&router, Event::ToolsChanged(tools.clone()));
                    encode(tools)
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => Err(ErrorBody::new(
                    ErrorCode::NotFound,
                    "no fetched copy of that tool has that version",
                )),
                Err(error) if error.kind() == std::io::ErrorKind::InvalidInput => {
                    Err(ErrorBody::bad_request("version must be written as a version"))
                }
                Err(error) => Err(ErrorBody::new(ErrorCode::FsPermission, error.to_string())),
            };
            respond.answer(answer);
        });
    }

    /// `tools.use_own`: judges the path the user named for their own copy, and keeps it as a
    /// row of the settings; without a path, forgets the copy named before.
    pub(super) fn tools_use_own(&mut self, params: UseOwnToolParams, respond: Responder) {
        let inventory = Arc::clone(&self.tools.inventory);
        let database = Arc::clone(&self.database);
        let router = self.router.clone();
        let choice = self.runtime_choice();
        let faults = self.faults.clone();
        self.beside(async move {
            let tool = params.tool;
            let judged = match &params.path {
                Some(path) => inventory
                    .judge_own(tool, Path::new(path))
                    .await
                    .map(|found| Some(found.path)),
                None => Ok(None),
            };
            let answer = match judged {
                Ok(path) => {
                    let written = database
                        .set_own_tool(tool.as_str(), path.as_deref().and_then(Path::to_str))
                        .await;
                    match written {
                        Ok(()) => {
                            inventory.set_own(tool, path);
                            let tools = inventory.list(choice).await;
                            publish_from_beside(&router, Event::ToolsChanged(tools.clone()));
                            encode(tools)
                        }
                        Err(error) => Err(faults.internal("tools.use_own", &error)),
                    }
                }
                Err(error) => Err(own_refusal(&error)),
            };
            respond.answer(answer);
        });
    }

    /// `tools.check`: asks the project's release page, once, which release is the latest.
    pub(super) fn tools_check(&mut self, params: CheckToolParams, respond: Responder) {
        let inventory = Arc::clone(&self.tools.inventory);
        let fetcher = Arc::clone(&self.tools.fetcher);
        let choice = self.runtime_choice();
        self.beside(async move {
            let answer = match inventory.check(fetcher.as_ref(), params.tool, choice).await {
                Ok(checked) => encode(checked),
                Err(error) => Err(check_refusal(&error)),
            };
            respond.answer(answer);
        });
    }

    /// Every tool as it stands, for `tools.changed` after the settings changed the runtime.
    pub(super) fn say_tools_changed(&mut self) {
        let inventory = Arc::clone(&self.tools.inventory);
        let router = self.router.clone();
        let choice = self.runtime_choice();
        self.beside(async move {
            let tools = inventory.list(choice).await;
            publish_from_beside(&router, Event::ToolsChanged(tools));
        });
    }
}
