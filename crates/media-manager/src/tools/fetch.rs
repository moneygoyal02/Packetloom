//! Fetching a tool on the user's click (docs/phase-8-plan.md, Decision D, points 3 and 4, and
//! section 4.4): the pinned release, or a newer one the check named, from the project's own
//! release host and nowhere else, through the engine's own network code behind a trait; the
//! asset written beside its final place, verified against the digest the project published,
//! renamed or unpacked on a match and deleted on a mismatch; then asked for its version once,
//! through the wrapper, before it counts as installed. `remove_fetched` deletes a version the
//! program fetched and nothing of the user's.

use std::future::Future;
use std::io;
use std::path::{Path, PathBuf};
use std::pin::Pin;

use ipc_protocol::{JsRuntime, Tool};

use super::find::{is_version_text, tool_folder, version_in};
use super::output::redacted;
use super::pins::{self, pin_of};
use super::run::{Argument, Limits, Run, RunError, execute};
use super::starter::Starter;
use super::zip;

/// A future of the fetcher's.
pub type FetchFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, FetchError>> + Send + 'a>>;

/// What the fetcher is told as bytes arrive: how many so far.
pub type OnProgress<'a> = &'a (dyn Fn(u64) + Send + Sync);

/// What a fetch of a file came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fetched {
    pub bytes: u64,
    /// The SHA-256 of the bytes, in lower-case hexadecimal.
    pub sha256: String,
}

/// Why a fetch failed.
#[derive(Debug, thiserror::Error)]
pub enum FetchError {
    /// The engine's address rules refused the address, or the proxy in force cannot be used.
    #[error("the address was refused: {0}")]
    Refused(String),
    /// The server answered with a status that is no answer.
    #[error("the server answered {0}")]
    Status(u16),
    /// More bytes than the cap arrived, or the server stated more.
    #[error("the file is larger than {cap} bytes")]
    TooLarge { cap: u64 },
    /// The request failed on the way.
    #[error("the fetch failed: {0}")]
    Failed(String),
    #[error("the file could not be written: {0}")]
    Io(#[from] io::Error),
}

/// The engine's network code, as the tools see it: every request passes the engine's address
/// rules, its TLS verification and the proxy of the settings. `media-manager` opens no
/// connection itself (docs/architecture.md, section 4, rule 7).
pub trait Fetcher: Send + Sync {
    /// One `GET` of `address`, redirects followed as the engine follows them, the body written
    /// to `file` and hashed as it arrives, at most `cap` bytes; `progress` is told the bytes so
    /// far as they come.
    fn fetch_to_file<'a>(
        &'a self,
        address: &'a str,
        file: &'a Path,
        cap: u64,
        progress: OnProgress<'a>,
    ) -> FetchFuture<'a, Fetched>;

    /// One `GET` of `address` read as text, at most `cap` bytes.
    fn fetch_text<'a>(&'a self, address: &'a str, cap: usize) -> FetchFuture<'a, String>;

    /// One `GET` of `address` with no redirect followed: the address the server redirects to,
    /// whole, if it redirects; `None` if it answers itself.
    fn redirect_target<'a>(&'a self, address: &'a str) -> FetchFuture<'a, Option<String>>;
}

/// A release the program fetches: the pin, or a newer one the check named, with the digest
/// read from that release's own checksum file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub tool: Tool,
    pub version: String,
    pub asset: String,
    pub address: String,
    /// The SHA-256 the project published, in lower-case hexadecimal.
    pub sha256: String,
    /// The asset's size in bytes, where known: the cap of the fetch.
    pub size: Option<u64>,
}

/// The cap of a fetch of a release whose size the project does not publish.
pub const LARGEST_ASSET: u64 = 256 * 1024 * 1024;

/// The most bytes of a checksum file.
pub const LONGEST_CHECKSUMS: usize = 64 * 1024;

impl Release {
    /// The pinned release of `tool`; `None` for a tool this build does not fetch.
    pub fn pinned(tool: Tool) -> Option<Self> {
        let pin = pin_of(tool);
        pin.fetchable.then(|| Self {
            tool,
            version: pin.version.to_owned(),
            asset: pin.asset.to_owned(),
            address: pin.address.to_owned(),
            sha256: pin.sha256.to_owned(),
            size: Some(pin.size),
        })
    }

    /// The release `version` of `tool`, other than the pin: its checksum file is fetched from
    /// the project's release host and the asset's digest read from it.
    ///
    /// # Errors
    ///
    /// [`InstallError::NotFetchable`] for a tool this build does not fetch, or a version that
    /// is not written as one; [`InstallError::Fetch`] for a checksum file that could not be
    /// fetched; [`InstallError::NoDigest`] for one that names no digest for the asset.
    pub async fn named(fetcher: &dyn Fetcher, tool: Tool, version: &str) -> Result<Self, InstallError> {
        if !pin_of(tool).fetchable
            || !is_version_text(version)
            || !pins::is_release_tag(tool, &pins::tag_of_version(tool, version))
        {
            return Err(InstallError::NotFetchable);
        }
        if version == pin_of(tool).version {
            return Self::pinned(tool).ok_or(InstallError::NotFetchable);
        }
        let checksums = pins::checksums_address(tool, version).ok_or(InstallError::NotFetchable)?;
        let text = fetcher
            .fetch_text(&checksums, LONGEST_CHECKSUMS)
            .await
            .map_err(InstallError::Fetch)?;
        let sha256 = pins::digest_in_checksums(tool, &text).ok_or(InstallError::NoDigest)?;
        Ok(Self {
            tool,
            version: version.to_owned(),
            asset: pin_of(tool).asset.to_owned(),
            address: pins::asset_address(tool, version).ok_or(InstallError::NotFetchable)?,
            sha256,
            size: None,
        })
    }

    /// The folder the release is kept in: `<tools>/<tool>/<version>`.
    pub fn folder(&self, tools_folder: &Path) -> PathBuf {
        tool_folder(tools_folder, self.tool).join(&self.version)
    }

    /// The program, once it is in place.
    pub fn program(&self, tools_folder: &Path) -> PathBuf {
        self.folder(tools_folder).join(pin_of(self.tool).program)
    }
}

/// A tool that was installed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Installed {
    pub tool: Tool,
    pub version: String,
    /// The program, by its absolute path.
    pub program: PathBuf,
    /// The version the program said when asked.
    pub said: String,
}

/// Why a tool was not installed.
#[derive(Debug, thiserror::Error)]
pub enum InstallError {
    #[error("this build does not fetch that tool, or that version")]
    NotFetchable,
    #[error(transparent)]
    Fetch(FetchError),
    #[error("the release's checksum file names no digest for the asset")]
    NoDigest,
    #[error("the file that arrived is not the one the project published: its digest differs")]
    ChecksumMismatch,
    #[error("the asset could not be unpacked: {0}")]
    Zip(#[from] zip::ZipError),
    #[error("the program that arrived did not say its version: {0}")]
    NotAnswering(#[source] Unanswered),
    #[error("the tools folder could not be written: {0}")]
    Io(#[from] io::Error),
}

/// Why a program did not say its version when asked through the wrapper, so that a copy that
/// is refused can be told apart from one that could not be started, one that hung, and one
/// that is another program: each is answered and logged with its reason.
#[derive(Debug)]
pub enum Unanswered {
    /// The run came to no outcome: the program could not be started, or it passed a limit of
    /// the run and was ended.
    Run(RunError),
    /// The program ended with a code other than 0; `last` is the last line it printed to its
    /// standard error, addresses and paths left out, or nothing.
    Code { code: i32, last: String },
    /// The program was ended by the system, which gave no code.
    NoCode,
    /// The program ended well and printed nothing.
    Silent,
    /// The program ended well, but what it printed is not read as the tool's version; `began`
    /// is the first line, addresses and paths left out.
    NotAVersion { began: String },
}

impl std::fmt::Display for Unanswered {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Run(error) => write!(formatter, "{error}"),
            Self::Code { code, last } if last.is_empty() => {
                write!(formatter, "the program ended with code {code}")
            }
            Self::Code { code, last } => {
                write!(formatter, "the program ended with code {code}, saying {last:?}")
            }
            Self::NoCode => formatter.write_str("the program was ended by the system, with no code"),
            Self::Silent => formatter.write_str("the program printed nothing"),
            Self::NotAVersion { began } => write!(
                formatter,
                "what the program printed is not read as the tool's version: it began {began:?}"
            ),
        }
    }
}

impl std::error::Error for Unanswered {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Run(error) => Some(error),
            Self::Code { .. } | Self::NoCode | Self::Silent | Self::NotAVersion { .. } => None,
        }
    }
}

/// The most characters of a program's output an error names.
const EXCERPT: usize = 80;

/// A line of a program's output as an error may name it: addresses, paths and names of files
/// left out, control characters dropped, at most [`EXCERPT`] characters.
fn excerpt(line: &str) -> String {
    redacted(line.trim())
        .chars()
        .filter(|character| !character.is_control())
        .take(EXCERPT)
        .collect()
}

/// The first line of `printed` that is not empty, as an excerpt.
fn first_line_of(printed: &str) -> String {
    printed
        .lines()
        .find(|line| !line.trim().is_empty())
        .map(excerpt)
        .unwrap_or_default()
}

/// The first line of `printed` that is not empty, redacted as every excerpt is and held to
/// `most` characters: for the reason an encoder gives the probe, whose numbers come after
/// the eightieth character ("Driver does not support the required nvenc API version.
/// Required: 13.1 Found: 12.1").
pub(crate) fn first_line_within(printed: &str, most: usize) -> String {
    printed
        .lines()
        .find(|line| !line.trim().is_empty())
        .map(|line| {
            redacted(line.trim())
                .chars()
                .filter(|character| !character.is_control())
                .take(most)
                .collect()
        })
        .unwrap_or_default()
}

/// The last line of `printed` that is not empty, as an excerpt.
pub(crate) fn last_line_of(printed: &str) -> String {
    printed
        .lines()
        .rev()
        .find(|line| !line.trim().is_empty())
        .map(excerpt)
        .unwrap_or_default()
}

/// The most entries a zip asset may list.
pub const MOST_ENTRIES: usize = 4_096;

/// Fetches `release` into `tools_folder` and verifies it: the asset to `<folder>/<asset>.part`
/// under the cap, the digest compared, the file renamed to the program's name or unpacked and
/// the zip deleted, then the program asked for its version through the wrapper. On any failure
/// the version's folder is removed, so that nothing half-fetched can be found later. A
/// release whose program is in place already is not fetched again.
///
/// # Errors
///
/// [`InstallError`].
pub async fn install(
    fetcher: &dyn Fetcher,
    starter: &dyn Starter,
    tools_folder: &Path,
    release: &Release,
    progress: OnProgress<'_>,
) -> Result<Installed, InstallError> {
    let pin = pin_of(release.tool);
    if !pin.fetchable || !is_version_text(&release.version) {
        return Err(InstallError::NotFetchable);
    }
    let folder = release.folder(tools_folder);
    let program = release.program(tools_folder);
    if program.is_file() {
        super::run::make_folders(tools_folder)?;
        let said = ask_version(starter, tools_folder, release.tool, None, &program)
            .await
            .map_err(InstallError::NotAnswering)?;
        return Ok(Installed {
            tool: release.tool,
            version: release.version.clone(),
            program,
            said,
        });
    }
    let result = fetch_and_place(
        fetcher,
        starter,
        tools_folder,
        release,
        &folder,
        &program,
        progress,
    )
    .await;
    if result.is_err() {
        let _ = std::fs::remove_dir_all(&folder);
    }
    result
}

async fn fetch_and_place(
    fetcher: &dyn Fetcher,
    starter: &dyn Starter,
    tools_folder: &Path,
    release: &Release,
    folder: &Path,
    program: &Path,
    progress: OnProgress<'_>,
) -> Result<Installed, InstallError> {
    let pin = pin_of(release.tool);
    std::fs::create_dir_all(folder)?;
    let part = folder.join(format!("{}.part", release.asset));
    let cap = release.size.unwrap_or(LARGEST_ASSET);
    let fetched = fetcher
        .fetch_to_file(&release.address, &part, cap, progress)
        .await
        .map_err(InstallError::Fetch)?;
    let size_differs = release.size.is_some_and(|size| size != fetched.bytes);
    if size_differs || !fetched.sha256.eq_ignore_ascii_case(&release.sha256) {
        let _ = std::fs::remove_file(&part);
        return Err(InstallError::ChecksumMismatch);
    }
    if release.asset.ends_with(".zip") {
        let limits = zip::Limits {
            entries: MOST_ENTRIES,
            bytes: pin.unpacked,
        };
        let (zip_path, into) = (part.clone(), folder.to_path_buf());
        let keep: Vec<String> = pin.keep.iter().map(|name| (*name).to_owned()).collect();
        tokio::task::spawn_blocking(move || {
            let names: Vec<&str> = keep.iter().map(String::as_str).collect();
            zip::unpack(&zip_path, &into, &names, limits)
        })
        .await
        .map_err(|_| InstallError::Io(io::Error::other("the unpacking was interrupted")))??;
        std::fs::remove_file(&part)?;
    } else {
        std::fs::rename(&part, program)?;
    }
    if !program.is_file() {
        return Err(InstallError::NotAnswering(Unanswered::Run(RunError::NotStarted(
            io::Error::new(
                io::ErrorKind::NotFound,
                "the program is not where the asset put it",
            ),
        ))));
    }
    // A file the engine wrote is not one the system may run, on the systems that mark it so:
    // the program asked for, and every other program the asset put beside it (FFprobe's zip is
    // FFmpeg's, and the one install serves both; Phase 9, subphase 9A, the ninety-fifth run of
    // the workflow, on which the second program could not be started on Linux).
    for kept in programs_kept_with(release.tool) {
        let path = folder.join(kept);
        if path.is_file() {
            platform_services::processes::mark_executable(&path)?;
        }
    }
    super::run::make_folders(tools_folder)?;
    let said = ask_version(starter, tools_folder, release.tool, None, program)
        .await
        .map_err(InstallError::NotAnswering)?;
    Ok(Installed {
        tool: release.tool,
        version: release.version.clone(),
        program: program.to_path_buf(),
        said,
    })
}

/// The programs an install of `tool` puts in its version's folder: its own, and those of every
/// tool kept in the same folder (`pins::home_of`), each by the name the pin gives it.
fn programs_kept_with(tool: Tool) -> Vec<&'static str> {
    let home = pins::home_of(tool);
    pins::PINS
        .iter()
        .filter(|pin| pins::home_of(pin.tool) == home)
        .map(|pin| pin.program)
        .collect()
}

/// Asks the program at `program` for its version through the wrapper, with `tools_folder` as
/// its working folder (made before, with [`super::run::make_folders`]): what it said, read as
/// the tool says it (for the runtime, as `runtime` says it; Deno when none is named), or why
/// there is no version.
///
/// # Errors
///
/// [`Unanswered`].
pub async fn ask_version(
    starter: &dyn Starter,
    tools_folder: &Path,
    tool: Tool,
    runtime: Option<JsRuntime>,
    program: &Path,
) -> Result<String, Unanswered> {
    let run = Run::new(
        tool,
        program.to_path_buf(),
        tools_folder.to_path_buf(),
        tools_folder.to_path_buf(),
    )
    .with(Argument::Version)
    .within(Limits::VERSION);
    let outcome = execute(starter, &run).await.map_err(Unanswered::Run)?;
    match outcome.code {
        Some(0) => {}
        Some(code) => {
            return Err(Unanswered::Code {
                code,
                last: last_line_of(&outcome.stderr_tail),
            });
        }
        None => return Err(Unanswered::NoCode),
    }
    let printed = String::from_utf8_lossy(&outcome.stdout);
    if printed.trim().is_empty() {
        return Err(Unanswered::Silent);
    }
    version_in(tool, runtime, &printed).ok_or_else(|| Unanswered::NotAVersion {
        began: first_line_of(&printed),
    })
}

/// Removes the version `version` of `tool` that the program fetched: the folder
/// `<tools>/<tool>/<version>` and what is in it, and nothing else. A path of the user's own is
/// never under the tools folder, and a version that is not written as one is refused.
///
/// # Errors
///
/// `InvalidInput` for a version that is not written as one; `NotFound` for one that is not
/// there; otherwise what the system says.
pub fn remove_fetched(tools_folder: &Path, tool: Tool, version: &str) -> io::Result<()> {
    if !is_version_text(version) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "not a version"));
    }
    let folder = tool_folder(tools_folder, tool).join(version);
    if !folder.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "that version is not there",
        ));
    }
    std::fs::remove_dir_all(folder)
}

/// The bytes under the tools folder, every file counted.
pub fn folder_bytes(tools_folder: &Path) -> u64 {
    fn walk(folder: &Path, depth: u8) -> u64 {
        let Ok(entries) = std::fs::read_dir(folder) else {
            return 0;
        };
        let mut sum = 0;
        for entry in entries.filter_map(Result::ok) {
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_file() {
                sum += entry.metadata().map(|metadata| metadata.len()).unwrap_or(0);
            } else if kind.is_dir() && depth < 8 {
                sum += walk(&entry.path(), depth + 1);
            }
        }
        sum
    }
    walk(tools_folder, 0)
}

/// The arguments of a run, as a starter of the tests sees them.
#[cfg(test)]
pub(crate) fn rendered(arguments: &[std::ffi::OsString]) -> Vec<String> {
    arguments
        .iter()
        .map(|argument| argument.to_string_lossy().into_owned())
        .collect()
}

#[cfg(test)]
pub(crate) mod tests {
    use std::collections::HashMap;
    use std::ffi::OsString;
    use std::sync::{Arc, Mutex};

    use super::super::starter::{Output, Started};
    use super::*;

    /// A fetcher of the tests: addresses answered from a table, with the bytes written and
    /// hashed as the engine's would be.
    #[derive(Default)]
    pub(crate) struct TableFetcher {
        pub files: Mutex<HashMap<String, Vec<u8>>>,
        pub texts: Mutex<HashMap<String, String>>,
        pub redirects: Mutex<HashMap<String, Option<String>>>,
        pub fetched: Mutex<Vec<String>>,
    }

    impl TableFetcher {
        pub(crate) fn with_file(self, address: &str, bytes: &[u8]) -> Self {
            self.files
                .lock()
                .unwrap()
                .insert(address.to_owned(), bytes.to_vec());
            self
        }

        pub(crate) fn with_text(self, address: &str, text: &str) -> Self {
            self.texts
                .lock()
                .unwrap()
                .insert(address.to_owned(), text.to_owned());
            self
        }

        pub(crate) fn with_redirect(self, address: &str, location: Option<&str>) -> Self {
            self.redirects
                .lock()
                .unwrap()
                .insert(address.to_owned(), location.map(str::to_owned));
            self
        }
    }

    impl Fetcher for TableFetcher {
        fn fetch_to_file<'a>(
            &'a self,
            address: &'a str,
            file: &'a Path,
            cap: u64,
            progress: OnProgress<'a>,
        ) -> FetchFuture<'a, Fetched> {
            Box::pin(async move {
                self.fetched.lock().unwrap().push(address.to_owned());
                let bytes = self
                    .files
                    .lock()
                    .unwrap()
                    .get(address)
                    .cloned()
                    .ok_or(FetchError::Status(404))?;
                if u64::try_from(bytes.len()).unwrap() > cap {
                    return Err(FetchError::TooLarge { cap });
                }
                std::fs::write(file, &bytes)?;
                progress(u64::try_from(bytes.len()).unwrap());
                Ok(Fetched {
                    bytes: u64::try_from(bytes.len()).unwrap(),
                    sha256: sha256_hex(&bytes),
                })
            })
        }

        fn fetch_text<'a>(&'a self, address: &'a str, cap: usize) -> FetchFuture<'a, String> {
            Box::pin(async move {
                self.fetched.lock().unwrap().push(address.to_owned());
                let text = self
                    .texts
                    .lock()
                    .unwrap()
                    .get(address)
                    .cloned()
                    .ok_or(FetchError::Status(404))?;
                if text.len() > cap {
                    return Err(FetchError::TooLarge {
                        cap: u64::try_from(cap).unwrap(),
                    });
                }
                Ok(text)
            })
        }

        fn redirect_target<'a>(&'a self, address: &'a str) -> FetchFuture<'a, Option<String>> {
            Box::pin(async move {
                self.fetched.lock().unwrap().push(address.to_owned());
                self.redirects
                    .lock()
                    .unwrap()
                    .get(address)
                    .cloned()
                    .ok_or(FetchError::Status(404))
            })
        }
    }

    /// SHA-256 as the engine's fetch would compute it, here from the test-support crate's
    /// digest so that this crate names no cryptography of its own.
    pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
        test_support::hex(&test_support::sha256_of(bytes))
    }

    /// One start a scripted starter recorded: the program, its arguments, its environment and
    /// its working folder.
    pub(crate) type Start = (PathBuf, Vec<String>, Vec<(String, String)>, PathBuf);

    /// A starter of the tests: every program "started" answers from a script, by the name of
    /// the program, with the words it would print and its exit code; every start is recorded.
    #[derive(Default)]
    pub(crate) struct ScriptedStarter {
        pub answers: Mutex<HashMap<String, (String, i32)>>,
        pub answers_at: Mutex<HashMap<PathBuf, (String, i32)>>,
        /// What a program of a name prints on its standard error, where a test says.
        pub complaints: Mutex<HashMap<String, String>>,
        pub starts: Mutex<Vec<Start>>,
    }

    impl ScriptedStarter {
        /// What a program of `program_name` prints, wherever it is.
        pub(crate) fn answering(self, program_name: &str, stdout: &str, code: i32) -> Self {
            self.answers
                .lock()
                .unwrap()
                .insert(program_name.to_owned(), (stdout.to_owned(), code));
            self
        }

        /// What a program of `program_name` prints on its standard error.
        pub(crate) fn complaining(self, program_name: &str, stderr: &str) -> Self {
            self.complaints
                .lock()
                .unwrap()
                .insert(program_name.to_owned(), stderr.to_owned());
            self
        }

        /// What the program at `path` prints, before its name is looked at.
        pub(crate) fn answering_at(self, path: &Path, stdout: &str, code: i32) -> Self {
            self.answers_at
                .lock()
                .unwrap()
                .insert(path.to_path_buf(), (stdout.to_owned(), code));
            self
        }
    }

    pub(crate) struct ScriptedTool {
        stdout: Option<Vec<u8>>,
        stderr: Option<Vec<u8>>,
        code: i32,
    }

    impl Started for ScriptedTool {
        fn take_stdout(&mut self) -> Option<Output> {
            self.stdout
                .take()
                .map(|bytes| Box::new(std::io::Cursor::new(bytes)) as Output)
        }

        fn take_stderr(&mut self) -> Option<Output> {
            self.stderr
                .take()
                .map(|bytes| Box::new(std::io::Cursor::new(bytes)) as Output)
        }

        fn wait(&mut self) -> Pin<Box<dyn Future<Output = io::Result<Option<i32>>> + Send + '_>> {
            let code = self.code;
            Box::pin(async move { Ok(Some(code)) })
        }

        fn end(&mut self) -> Pin<Box<dyn Future<Output = ()> + Send + '_>> {
            Box::pin(async {})
        }
    }

    impl Starter for ScriptedStarter {
        fn start(
            &self,
            program: &Path,
            arguments: &[OsString],
            environment: &[(OsString, OsString)],
            working_folder: &Path,
            _restraint: super::super::starter::Restraint,
            _reach: &super::super::starter::Reach,
        ) -> io::Result<Box<dyn Started>> {
            if !program.is_absolute() {
                return Err(io::Error::new(io::ErrorKind::InvalidInput, "not absolute"));
            }
            if !program.is_file() {
                return Err(io::Error::new(io::ErrorKind::NotFound, "not there"));
            }
            self.starts.lock().unwrap().push((
                program.to_path_buf(),
                rendered(arguments),
                environment
                    .iter()
                    .map(|(name, value)| {
                        (
                            name.to_string_lossy().into_owned(),
                            value.to_string_lossy().into_owned(),
                        )
                    })
                    .collect(),
                working_folder.to_path_buf(),
            ));
            let name = program.file_name().unwrap().to_string_lossy().into_owned();
            let at = self.answers_at.lock().unwrap().get(program).cloned();
            let (stdout, code) = at
                .or_else(|| self.answers.lock().unwrap().get(&name).cloned())
                .unwrap_or_else(|| (String::new(), 1));
            let stderr = self.complaints.lock().unwrap().get(&name).cloned();
            Ok(Box::new(ScriptedTool {
                stdout: Some(stdout.into_bytes()),
                stderr: stderr.map(String::into_bytes),
                code,
            }))
        }
    }

    fn no_progress(_: u64) {}

    #[tokio::test]
    async fn the_pinned_release_is_fetched_verified_renamed_and_asked_for_its_version() {
        let folder = test_support::scratch_dir();
        let tools = folder.path().join("tools");
        let program_bytes = b"the program".to_vec();
        let pin = pin_of(Tool::YtDlp);
        let fetcher = TableFetcher::default().with_file(pin.address, &program_bytes);
        let starter = ScriptedStarter::default().answering(pin.program, "2026.12.12\n", 0);
        let mut release = Release::pinned(Tool::YtDlp).unwrap();
        // The pin's digest is of the real asset; the test's release carries the test file's.
        release.sha256 = sha256_hex(&program_bytes);
        release.size = Some(u64::try_from(program_bytes.len()).unwrap());
        let seen = Arc::new(Mutex::new(Vec::new()));
        let seen_by_progress = Arc::clone(&seen);
        let progress = move |bytes: u64| seen_by_progress.lock().unwrap().push(bytes);
        let installed = install(&fetcher, &starter, &tools, &release, &progress)
            .await
            .unwrap();
        assert_eq!(installed.version, "2026.12.12");
        assert_eq!(installed.said, "2026.12.12");
        assert_eq!(
            installed.program,
            tools.join("yt_dlp").join("2026.12.12").join("yt-dlp.exe")
        );
        assert_eq!(std::fs::read(&installed.program).unwrap(), program_bytes);
        assert!(
            !tools
                .join("yt_dlp")
                .join("2026.12.12")
                .join("yt-dlp.exe.part")
                .exists()
        );
        assert_eq!(*seen.lock().unwrap(), [11]);
        // Asked for its version through the wrapper, in the fresh environment, by its path.
        {
            let starts = starter.starts.lock().unwrap();
            assert_eq!(starts.len(), 1);
            assert_eq!(starts[0].0, installed.program);
            assert_eq!(starts[0].1, ["--version"]);
            assert!(starts[0].2.iter().any(|(name, _)| name == "PATH"));
        }
        // Installed already: nothing is fetched again.
        let again = install(&fetcher, &starter, &tools, &release, &no_progress)
            .await
            .unwrap();
        assert_eq!(again, installed);
        assert_eq!(fetcher.fetched.lock().unwrap().len(), 1);
        assert_eq!(folder_bytes(&tools), 11);
        remove_fetched(&tools, Tool::YtDlp, "2026.12.12").unwrap();
        assert!(!installed.program.exists());
        assert_eq!(
            remove_fetched(&tools, Tool::YtDlp, "2026.12.12")
                .unwrap_err()
                .kind(),
            io::ErrorKind::NotFound
        );
        assert_eq!(
            remove_fetched(&tools, Tool::YtDlp, "../2026").unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
    }

    #[tokio::test]
    async fn a_digest_that_differs_leaves_nothing_behind() {
        let folder = test_support::scratch_dir();
        let tools = folder.path().join("tools");
        let pin = pin_of(Tool::YtDlp);
        let fetcher = TableFetcher::default().with_file(pin.address, b"not the program");
        let starter = ScriptedStarter::default().answering(pin.program, "2026.12.12\n", 0);
        let release = Release::pinned(Tool::YtDlp).unwrap();
        let refused = install(&fetcher, &starter, &tools, &release, &no_progress).await;
        assert!(
            matches!(refused, Err(InstallError::ChecksumMismatch)),
            "{refused:?}"
        );
        assert!(!tools.join("yt_dlp").join("2026.12.12").exists());
        assert!(starter.starts.lock().unwrap().is_empty());

        // A file of the right size whose digest differs is refused the same: the digest is
        // judged on its own, and not through the size (a mistake made on purpose in 8H passed
        // this test while it had the wrong size alone).
        let bytes = b"the program".to_vec();
        let fetcher = TableFetcher::default().with_file(pin.address, &bytes);
        let mut right_size = Release::pinned(Tool::YtDlp).unwrap();
        right_size.size = Some(u64::try_from(bytes.len()).unwrap());
        right_size.sha256 = sha256_hex(b"another program of the same size");
        let refused = install(&fetcher, &starter, &tools, &right_size, &no_progress).await;
        assert!(
            matches!(refused, Err(InstallError::ChecksumMismatch)),
            "{refused:?}"
        );
        assert!(!tools.join("yt_dlp").join("2026.12.12").exists());
        assert!(starter.starts.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn a_program_that_does_not_say_its_version_is_removed_again() {
        let folder = test_support::scratch_dir();
        let tools = folder.path().join("tools");
        let pin = pin_of(Tool::YtDlp);
        let bytes = b"something else".to_vec();
        let fetcher = TableFetcher::default().with_file(pin.address, &bytes);
        let starter = ScriptedStarter::default().answering(pin.program, "usage: something\n", 2);
        let mut release = Release::pinned(Tool::YtDlp).unwrap();
        release.sha256 = sha256_hex(&bytes);
        release.size = None;
        let refused = install(&fetcher, &starter, &tools, &release, &no_progress).await;
        // The reason is carried: the code it ended with.
        assert!(
            matches!(
                refused,
                Err(InstallError::NotAnswering(Unanswered::Code { code: 2, .. }))
            ),
            "{refused:?}"
        );
        assert_eq!(
            refused.unwrap_err().to_string(),
            "the program that arrived did not say its version: the program ended with code 2"
        );
        assert!(!tools.join("yt_dlp").join("2026.12.12").exists());
    }

    /// Each way of not answering is told apart: another program that ends well, one that
    /// prints nothing, and one that cannot be started; what was printed is named without
    /// addresses or paths, and cut short.
    #[tokio::test]
    async fn why_a_program_did_not_say_its_version_is_told_with_what_it_printed_left_safe() {
        let folder = test_support::scratch_dir();
        let tools = folder.path().join("tools");
        let program = tools.join("yt_dlp").join("2026.12.12").join("yt-dlp.exe");
        std::fs::create_dir_all(program.parent().unwrap()).unwrap();
        std::fs::write(&program, b"a program").unwrap();
        let long_line = format!(
            "usage: see https://x.example/help or C:\\x\\y.exe {}",
            "z".repeat(200)
        );
        let another = ScriptedStarter::default().answering("yt-dlp.exe", &format!("\n{long_line}\n"), 0);
        let why = ask_version(&another, &tools, Tool::YtDlp, None, &program)
            .await
            .unwrap_err();
        let Unanswered::NotAVersion { began } = &why else {
            panic!("{why:?}");
        };
        assert!(began.starts_with("usage: see <address> or <path> z"), "{began}");
        assert_eq!(began.chars().count(), EXCERPT);
        assert!(why.to_string().starts_with(
            "what the program printed is not read as the tool's version: it began \"usage: see <address>"
        ));
        let silent = ScriptedStarter::default().answering("yt-dlp.exe", " \n", 0);
        let why = ask_version(&silent, &tools, Tool::YtDlp, None, &program)
            .await
            .unwrap_err();
        assert!(matches!(why, Unanswered::Silent), "{why:?}");
        assert_eq!(why.to_string(), "the program printed nothing");
        let not_there = tools.join("yt_dlp").join("2026.12.12").join("missing.exe");
        let why = ask_version(&silent, &tools, Tool::YtDlp, None, &not_there)
            .await
            .unwrap_err();
        assert!(matches!(why, Unanswered::Run(RunError::NotStarted(_))), "{why:?}");
        assert!(
            why.to_string().starts_with("the tool could not be started: "),
            "{why}"
        );
        // A code with the last line of the standard error, as the display shows it.
        let with_last = Unanswered::Code {
            code: 1,
            last: "error while loading <file>".to_owned(),
        };
        assert_eq!(
            with_last.to_string(),
            "the program ended with code 1, saying \"error while loading <file>\""
        );
        assert_eq!(last_line_of("one\n\ntwo \n \n"), "two");
        assert_eq!(first_line_of("\n \n"), "");
    }

    #[tokio::test]
    async fn a_zip_asset_is_unpacked_to_the_kept_entries_and_the_zip_deleted() {
        let folder = test_support::scratch_dir();
        let tools = folder.path().join("tools");
        let pin = pin_of(Tool::JsRuntime);
        let program_bytes = vec![0x5Au8; 50_000];
        let archive = zip::tests::archive(
            &[
                zip::tests::TestEntry::new("deno.exe", &program_bytes, true),
                zip::tests::TestEntry::new("LICENSE.md", b"MIT", true),
            ],
            b"",
        );
        let fetcher = TableFetcher::default().with_file(pin.address, &archive);
        let starter = ScriptedStarter::default().answering(
            pin.program,
            "deno 2.9.10 (stable, release, x86_64-pc-windows-msvc)\n",
            0,
        );
        let mut release = Release::pinned(Tool::JsRuntime).unwrap();
        release.sha256 = sha256_hex(&archive);
        release.size = Some(u64::try_from(archive.len()).unwrap());
        let installed = install(&fetcher, &starter, &tools, &release, &no_progress)
            .await
            .unwrap();
        assert_eq!(installed.said, "2.9.10");
        let version_folder = tools.join("js_runtime").join("2.9.10");
        assert_eq!(installed.program, version_folder.join("deno.exe"));
        assert_eq!(std::fs::read(&installed.program).unwrap(), program_bytes);
        let names: Vec<String> = std::fs::read_dir(&version_folder)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, ["deno.exe"]);
    }

    #[tokio::test]
    async fn a_newer_release_takes_its_digest_from_the_projects_checksum_file() {
        let fetcher = TableFetcher::default()
            .with_text(
                "https://github.com/yt-dlp/yt-dlp/releases/download/2027.01.05/SHA2-256SUMS",
                "0000000000000000000000000000000000000000000000000000000000000001  yt-dlp\n\
                 00000000000000000000000000000000000000000000000000000000000000ab  yt-dlp.exe\n",
            )
            .with_text(
                "https://github.com/yt-dlp/yt-dlp/releases/download/2027.02.01/SHA2-256SUMS",
                "nothing for the asset\n",
            );
        let release = Release::named(&fetcher, Tool::YtDlp, "2027.01.05").await.unwrap();
        assert_eq!(
            release.sha256,
            "00000000000000000000000000000000000000000000000000000000000000ab"
        );
        assert_eq!(
            release.address,
            "https://github.com/yt-dlp/yt-dlp/releases/download/2027.01.05/yt-dlp.exe"
        );
        assert_eq!(release.size, None);
        assert!(matches!(
            Release::named(&fetcher, Tool::YtDlp, "2027.02.01").await,
            Err(InstallError::NoDigest)
        ));
        assert!(matches!(
            Release::named(&fetcher, Tool::YtDlp, "2027.03.01").await,
            Err(InstallError::Fetch(FetchError::Status(404)))
        ));
        assert!(matches!(
            Release::named(&fetcher, Tool::YtDlp, "latest").await,
            Err(InstallError::NotFetchable)
        ));
        assert!(matches!(
            Release::named(&fetcher, Tool::Ffmpeg, "9.1").await,
            Err(InstallError::NotFetchable)
        ));
        // The pin's own version is the pin.
        assert_eq!(
            Release::named(&fetcher, Tool::YtDlp, "2026.12.12").await.unwrap(),
            Release::pinned(Tool::YtDlp).unwrap()
        );
    }
}
