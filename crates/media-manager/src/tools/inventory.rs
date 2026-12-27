//! The inventory of the tools (docs/phase-8-plan.md, section 4.4): for each tool, where a copy
//! is and what version it says, as `tools.list` reports it; the user's own copies, judged
//! before they are accepted; what is fetched, removed and checked on the user's click; and
//! which copy a run would use. A tool is found in this order: the copy the user named, the
//! newest the program fetched, the first on the user's `PATH`; the first that answers
//! `--version` is the one reported. Versions are cached by the file's size and time of
//! modification, so that a tool is asked once and not at every listing; what the encoders
//! and the H.264 probe of a copy of FFmpeg say is kept beside its version under the same key
//! (Phase 9), and the three words that change a tool's copies, `tools.install`,
//! `tools.remove` and `tools.use_own`, forget every entry of the tool, with those of the
//! tool that shares its folder (FFmpeg's and FFprobe's are one install), so that a copy
//! replaced in place within one tick of the clock cannot answer with the version of the file
//! before it (Phase 10, subphase 10B; docs/phase-10-plan.md, section 4.2). An install
//! remembers the version it verified the fetched program by, and the listing after it starts
//! the program no second time.

use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use ipc_protocol::{
    JsRuntime, JsRuntimeChoice, Tool, ToolCheck, ToolPin, ToolSource, ToolState, ToolsResult,
};

use super::check::{self, CheckError};
use super::encoders::{Encoders, H264Probe, ask_encoders, probe_h264};
use super::fetch::{self, Fetcher, InstallError, Installed, OnProgress, Release, Unanswered, ask_version};
use super::find::{self, Found, is_too_old, program_name, runtime_of_name};
use super::pins::pin_of;
use super::run::make_folders;
use super::starter::Starter;

/// Why the user's own copy was not accepted (`tools.use_own`).
#[derive(Debug, thiserror::Error)]
pub enum OwnError {
    #[error("the path is not absolute")]
    NotAbsolute,
    #[error("the path is not a file")]
    NotAFile,
    #[error("the file is not named as the tool's program is ({expected})")]
    NotTheProgram { expected: String },
    #[error("the file is under the program's own tools folder")]
    UnderTheToolsFolder,
    #[error("the program did not say its version: {0}")]
    NotAnswering(#[source] Unanswered),
}

#[derive(Debug, Clone)]
struct Known {
    /// The tool the program was asked as, by which the entry is forgotten.
    tool: Tool,
    size: u64,
    modified: Option<SystemTime>,
    version: Option<String>,
    /// What a copy of FFmpeg can encode, read once beside its version (Phase 9, subphase 9A);
    /// `None` until it is asked for.
    encoders: Option<Encoders>,
    /// What the probe of the H.264 encoders found (subphase 9C): `None` until it ran.
    h264: Option<H264Probe>,
}

/// The inventory.
pub struct Inventory {
    folder: PathBuf,
    starter: Arc<dyn Starter>,
    own: Mutex<HashMap<Tool, PathBuf>>,
    known: Mutex<HashMap<PathBuf, Known>>,
    /// The `PATH` the engine was started with, read once.
    path_variable: std::ffi::OsString,
    working_folder: PathBuf,
}

impl std::fmt::Debug for Inventory {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Inventory")
            .field("folder", &self.folder)
            .finish_non_exhaustive()
    }
}

impl Inventory {
    /// An inventory over `folder`, the tools folder (`<data folder>/tools`), with the user's
    /// `PATH` as the process has it.
    pub fn new(folder: PathBuf, starter: Arc<dyn Starter>) -> Self {
        Self::with_path(
            folder,
            starter,
            std::env::var_os("PATH").unwrap_or_default(),
            std::env::current_dir().unwrap_or_default(),
        )
    }

    /// The same, with the `PATH` and the working folder given: for the tests.
    pub fn with_path(
        folder: PathBuf,
        starter: Arc<dyn Starter>,
        path_variable: std::ffi::OsString,
        working_folder: PathBuf,
    ) -> Self {
        Self {
            folder,
            starter,
            own: Mutex::new(HashMap::new()),
            known: Mutex::new(HashMap::new()),
            path_variable,
            working_folder,
        }
    }

    /// The tools folder.
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// The starter.
    pub fn starter(&self) -> &Arc<dyn Starter> {
        &self.starter
    }

    /// Names, or forgets, the user's own copy of `tool`, as the settings hold it. The path is
    /// not judged here: `judge_own` judges one before it is kept.
    pub fn set_own(&self, tool: Tool, path: Option<PathBuf>) {
        {
            let mut own = self.own.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            match &path {
                Some(path) => {
                    own.insert(tool, path.clone());
                }
                None => {
                    own.remove(&tool);
                }
            }
        }
        // The copy named is the one `judge_own` just asked, and is remembered; a copy
        // forgotten takes what was known of the tool with it (`tools.use_own` without a
        // path is one of the three words that forget, section 4.2 of the Phase 10 plan).
        if path.is_none() {
            self.forget_tool(tool);
        }
    }

    /// The user's own copy of `tool`, as named.
    pub fn own(&self, tool: Tool) -> Option<PathBuf> {
        self.own
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(&tool)
            .cloned()
    }

    /// Judges a path the user named as their own copy of `tool`: absolute, a plain file, named
    /// as the tool's program is (for the runtime, as one of the three is), not under the tools
    /// folder, and answering `--version` through the wrapper.
    ///
    /// # Errors
    ///
    /// [`OwnError`].
    pub async fn judge_own(&self, tool: Tool, path: &Path) -> Result<Found, OwnError> {
        if !path.is_absolute() {
            return Err(OwnError::NotAbsolute);
        }
        if !path.is_file() {
            return Err(OwnError::NotAFile);
        }
        if path.starts_with(&self.folder) {
            return Err(OwnError::UnderTheToolsFolder);
        }
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let runtime = match tool {
            Tool::JsRuntime => Some(runtime_of_name(&name).ok_or_else(|| OwnError::NotTheProgram {
                expected: expected_names(tool),
            })?),
            Tool::YtDlp | Tool::Ffmpeg | Tool::Ffprobe => {
                if !program_name(tool, None).eq_ignore_ascii_case(&name) {
                    return Err(OwnError::NotTheProgram {
                        expected: expected_names(tool),
                    });
                }
                None
            }
        };
        // Every entry of the tool is forgotten, this path's among them: a file replaced in
        // place within one tick of the clock, with the same size, is asked anew all the same.
        self.forget_tool(tool);
        let (size, modified) = marks_of(path).ok_or(OwnError::NotAFile)?;
        let version = self
            .ask(tool, runtime, path, size, modified)
            .await
            .map_err(OwnError::NotAnswering)?;
        Ok(Found {
            tool,
            path: path.to_path_buf(),
            too_old: is_too_old(tool, runtime, &version),
            version,
            source: ToolSource::Own,
            runtime,
        })
    }

    /// The version the program at `path` says, through the wrapper, cached by the file's size
    /// and time of modification; `None` for one that does not answer as the tool does.
    pub async fn version_of(&self, tool: Tool, runtime: Option<JsRuntime>, path: &Path) -> Option<String> {
        let (size, modified) = marks_of(path)?;
        if let Some(version) = self.known_of(path, size, modified, |entry| Some(entry.version.clone())) {
            return version;
        }
        self.ask(tool, runtime, path, size, modified).await.ok()
    }

    /// What is known of the program at `path` as the file is now (`size` and `modified`, its
    /// marks): `read` of the entry, where the entry is of this very file. The one way the
    /// version, the encoders and the H.264 probe read the cache (the Phase 10 plan, section
    /// 4.2): a file that changed in size or in time has no entry, whatever was known of the
    /// path before.
    fn known_of<T>(
        &self,
        path: &Path,
        size: u64,
        modified: Option<SystemTime>,
        read: impl FnOnce(&Known) -> Option<T>,
    ) -> Option<T> {
        let known = self
            .known
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        known
            .get(path)
            .filter(|entry| entry.size == size && entry.modified == modified)
            .and_then(read)
    }

    /// `write` to the entry of the program at `path` as the file is now, where there is one;
    /// nothing where the file changed since it was asked.
    fn with_known(
        &self,
        path: &Path,
        size: u64,
        modified: Option<SystemTime>,
        write: impl FnOnce(&mut Known),
    ) {
        let mut known = self
            .known
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(entry) = known.get_mut(path)
            && entry.size == size
            && entry.modified == modified
        {
            write(entry);
        }
    }

    /// Remembers `version` as what the program at `path` said, as the file is now, in place
    /// of whatever was known of the path.
    fn remember(
        &self,
        tool: Tool,
        path: &Path,
        size: u64,
        modified: Option<SystemTime>,
        version: Option<String>,
    ) {
        self.known
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(
                path.to_path_buf(),
                Known {
                    tool,
                    size,
                    modified,
                    version,
                    encoders: None,
                    h264: None,
                },
            );
    }

    /// Asks the program at `path` for its version through the wrapper and remembers the answer
    /// under the file's `size` and `modified`: the version, or why there is none.
    async fn ask(
        &self,
        tool: Tool,
        runtime: Option<JsRuntime>,
        path: &Path,
        size: u64,
        modified: Option<SystemTime>,
    ) -> Result<String, Unanswered> {
        let _ = make_folders(&self.folder);
        let asked = ask_version(self.starter.as_ref(), &self.folder, tool, runtime, path).await;
        self.remember(tool, path, size, modified, asked.as_ref().ok().cloned());
        asked
    }

    /// What the copy of FFmpeg at `path` can encode (Phase 9, subphase 9A; docs/phase-9-plan.md,
    /// section 4.1): asked once through the wrapper and remembered beside the version, under
    /// the file's size and time of modification, so that a copy is asked at most once in a run
    /// of the engine while it does not change. `None` for a copy that does not answer as
    /// FFmpeg does, or has no version.
    pub async fn encoders_of(&self, path: &Path) -> Option<Encoders> {
        let (size, modified) = marks_of(path)?;
        if let Some(encoders) = self.known_of(path, size, modified, |entry| entry.encoders.clone()) {
            return Some(encoders);
        }
        // A copy that says no version is not FFmpeg, whatever it lists.
        self.version_of(Tool::Ffmpeg, None, path).await?;
        let encoders = ask_encoders(self.starter.as_ref(), &self.folder, path)
            .await
            .ok()?;
        self.with_known(path, size, modified, |entry| {
            entry.encoders = Some(encoders.clone())
        });
        Some(encoders)
    }

    /// The H.264 encoder of the copy of FFmpeg at `path` that works on this machine (Phase 9,
    /// subphase 9C; docs/phase-9-plan.md, section 4.1): of the encoders the copy lists, in
    /// their order, the first that passes a null-sink encode of one frame; probed at most once
    /// a copy in a run of the engine, the answer remembered beside the encoders, with why each
    /// encoder before it was refused, for the service's log. `None` where the copy is not
    /// FFmpeg; a probe with nothing passed where it lists no H.264 encoder, or none passed.
    pub async fn h264_encoder_of(&self, path: &Path) -> Option<H264Probe> {
        let encoders = self.encoders_of(path).await?;
        let (size, modified) = marks_of(path)?;
        if let Some(probed) = self.known_of(path, size, modified, |entry| entry.h264.clone()) {
            return Some(probed);
        }
        let probed = if encoders.h264_encoders().is_empty() {
            H264Probe::default()
        } else {
            probe_h264(
                self.starter.as_ref(),
                &self.folder,
                path,
                encoders.h264_encoders(),
            )
            .await
        };
        self.with_known(path, size, modified, |entry| entry.h264 = Some(probed.clone()));
        Some(probed)
    }

    /// Forgets what was known of every copy of `tool`, and of the tool that shares its
    /// folder (FFmpeg and FFprobe, one install): the version, the encoders and the H.264
    /// probe together, so that each is asked again. The three words that change a tool's
    /// copies call it (the Phase 10 plan, section 4.2); `tools.check`, which asks the
    /// release page and not the file, does not.
    pub fn forget_tool(&self, tool: Tool) {
        let home = super::pins::home_of(tool);
        self.known
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .retain(|_, entry| super::pins::home_of(entry.tool) != home);
    }

    /// How many copies are known, for the tests.
    #[cfg(test)]
    fn known_count(&self) -> usize {
        self.known
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .len()
    }

    /// The copy of `tool` a run would use, under the runtime `choice` for the runtime: the
    /// first candidate that answers `--version`, in the order own, fetched, `PATH`. For the
    /// runtime under `auto`, Deno, then Node, then QuickJS, a copy that is too old passed over
    /// where a later one is not.
    pub async fn find(&self, tool: Tool, choice: JsRuntimeChoice) -> Option<Found> {
        match tool {
            Tool::JsRuntime => {
                let runtimes: &[JsRuntime] = match choice {
                    JsRuntimeChoice::Auto => &[JsRuntime::Deno, JsRuntime::Node, JsRuntime::Quickjs],
                    JsRuntimeChoice::Deno => &[JsRuntime::Deno],
                    JsRuntimeChoice::Node => &[JsRuntime::Node],
                    JsRuntimeChoice::Quickjs => &[JsRuntime::Quickjs],
                };
                let mut too_old: Option<Found> = None;
                for runtime in runtimes {
                    if let Some(found) = self.first_answering(tool, Some(*runtime)).await {
                        if !found.too_old {
                            return Some(found);
                        }
                        too_old.get_or_insert(found);
                    }
                }
                too_old
            }
            Tool::YtDlp | Tool::Ffmpeg | Tool::Ffprobe => self.first_answering(tool, None).await,
        }
    }

    /// The first copy of `tool` that answers, in the order own, fetched, `PATH`; each place
    /// is looked at only when the places before it gave no answer, so that a listing with
    /// an own or a fetched copy walks the `PATH` not at all (Phase 10, subphase 10B, M1).
    async fn first_answering(&self, tool: Tool, runtime: Option<JsRuntime>) -> Option<Found> {
        let name = program_name(tool, runtime);
        if let Some(own) = self.own(tool)
            && own
                .file_name()
                .is_some_and(|file_name| file_name.to_string_lossy().eq_ignore_ascii_case(&name))
            && let Some(found) = self.answering(tool, runtime, ToolSource::Own, own).await
        {
            return Some(found);
        }
        let fetched_is_this_kind = match tool {
            Tool::JsRuntime => runtime.unwrap_or(JsRuntime::Deno) == JsRuntime::Deno,
            Tool::YtDlp | Tool::Ffmpeg | Tool::Ffprobe => true,
        };
        if fetched_is_this_kind
            && let Some(fetched) = find::newest_fetched(&self.folder, tool)
            && let Some(found) = self
                .answering(tool, runtime, ToolSource::Fetched, fetched.program)
                .await
        {
            return Some(found);
        }
        if let Some(on_path) = find::on_path(&self.path_variable, &self.working_folder, &name)
            && let Some(found) = self.answering(tool, runtime, ToolSource::Path, on_path).await
        {
            return Some(found);
        }
        None
    }

    /// The copy at `path` as found, where it answers as `tool` does.
    async fn answering(
        &self,
        tool: Tool,
        runtime: Option<JsRuntime>,
        source: ToolSource,
        path: PathBuf,
    ) -> Option<Found> {
        let version = self.version_of(tool, runtime, &path).await?;
        Some(Found {
            tool,
            too_old: is_too_old(tool, runtime, &version),
            version,
            source,
            runtime,
            path,
        })
    }

    /// One tool as `tools.list` reports it.
    pub async fn state_of(&self, tool: Tool, choice: JsRuntimeChoice) -> ToolState {
        let pin = pin_of(tool);
        let found = self.find(tool, choice).await;
        ToolState {
            tool,
            found: found.is_some(),
            path: found
                .as_ref()
                .map(|found| found.path.to_string_lossy().into_owned()),
            version: found.as_ref().map(|found| found.version.clone()),
            source: found.as_ref().map(|found| found.source),
            runtime: found.as_ref().and_then(|found| found.runtime),
            too_old: found.as_ref().is_some_and(|found| found.too_old),
            pin: ToolPin {
                version: pin.version.to_owned(),
                size: pin.size,
                fetchable: pin.fetchable,
            },
        }
    }

    /// Every tool as it stands: the answer to `tools.list` and what `tools.changed` carries.
    pub async fn list(&self, choice: JsRuntimeChoice) -> ToolsResult {
        let mut tools = Vec::with_capacity(Tool::ALL.len());
        for tool in Tool::ALL {
            tools.push(self.state_of(*tool, choice).await);
        }
        ToolsResult {
            tools,
            folder: self.folder.to_string_lossy().into_owned(),
            folder_bytes: fetch::folder_bytes(&self.folder),
        }
    }

    /// Fetches `tool` at `version`, or the pin without one (`tools.install`).
    ///
    /// # Errors
    ///
    /// [`InstallError`].
    pub async fn install(
        &self,
        fetcher: &dyn Fetcher,
        tool: Tool,
        version: Option<&str>,
        progress: OnProgress<'_>,
    ) -> Result<Installed, InstallError> {
        let release = match version {
            Some(version) => Release::named(fetcher, tool, version).await?,
            None => Release::pinned(tool).ok_or(InstallError::NotFetchable)?,
        };
        let installed =
            fetch::install(fetcher, self.starter.as_ref(), &self.folder, &release, progress).await?;
        // Every copy of the tool is forgotten, and of the tool that shares its folder (an
        // install of FFmpeg puts a new FFprobe beside it); the program the install verified
        // is remembered by what it said, as the file is now, so that the listing after the
        // install starts it no second time (M1 of the Phase 10 plan: the official yt-dlp
        // unpacks 30.8 MB at each start).
        self.forget_tool(tool);
        if let Some((size, modified)) = marks_of(&installed.program) {
            self.remember(
                tool,
                &installed.program,
                size,
                modified,
                Some(installed.said.clone()),
            );
        }
        Ok(installed)
    }

    /// Removes a version the program fetched (`tools.remove`).
    ///
    /// # Errors
    ///
    /// As [`fetch::remove_fetched`].
    pub fn remove(&self, tool: Tool, version: &str) -> io::Result<()> {
        fetch::remove_fetched(&self.folder, tool, version)?;
        self.forget_tool(tool);
        Ok(())
    }

    /// Asks the project's release page for its latest release (`tools.check`), and says
    /// whether it is newer than the copy in use, or than the pin where none is.
    ///
    /// # Errors
    ///
    /// [`CheckError`].
    pub async fn check(
        &self,
        fetcher: &dyn Fetcher,
        tool: Tool,
        choice: JsRuntimeChoice,
    ) -> Result<ToolCheck, CheckError> {
        let latest = check::check(fetcher, tool).await?;
        let in_use = self.find(tool, choice).await;
        let compared_with = in_use
            .as_ref()
            .map_or_else(|| pin_of(tool).version.to_owned(), |found| found.version.clone());
        Ok(ToolCheck {
            tool,
            newer: latest.is_newer_than(&compared_with),
            latest: latest.version,
            installed: in_use.map(|found| found.version),
        })
    }
}

/// The names a copy of `tool` may have, for the refusal's words.
fn expected_names(tool: Tool) -> String {
    match tool {
        Tool::JsRuntime => [JsRuntime::Deno, JsRuntime::Node, JsRuntime::Quickjs]
            .iter()
            .map(|runtime| program_name(tool, Some(*runtime)))
            .collect::<Vec<String>>()
            .join(", "),
        Tool::YtDlp | Tool::Ffmpeg | Tool::Ffprobe => program_name(tool, None),
    }
}

/// What a program's file is known by, for the cache of versions: its size and its time of
/// modification. `None` for a path that is not a plain file.
fn marks_of(path: &Path) -> Option<(u64, Option<SystemTime>)> {
    let metadata = std::fs::metadata(path).ok()?;
    metadata
        .is_file()
        .then(|| (metadata.len(), metadata.modified().ok()))
}

#[cfg(test)]
mod tests {
    use super::super::fetch::tests::{ScriptedStarter, TableFetcher, sha256_hex};
    use super::*;

    fn exe(stem: &str) -> String {
        format!("{stem}{}", std::env::consts::EXE_SUFFIX)
    }

    fn path_of(folders: &[&Path]) -> std::ffi::OsString {
        let texts: Vec<String> = folders
            .iter()
            .map(|folder| folder.display().to_string())
            .collect();
        let borrowed: Vec<&str> = texts.iter().map(String::as_str).collect();
        test_support::fake_tool::search_path(&borrowed)
    }

    #[tokio::test]
    async fn the_tools_are_found_in_order_own_then_fetched_then_path_and_asked_once() {
        let scratch = test_support::scratch_dir();
        let tools = scratch.path().join("tools");
        let bin = scratch.path().join("bin");
        let mine = scratch.path().join("mine");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::create_dir_all(&mine).unwrap();
        let fetched_folder = tools.join("yt_dlp").join("2026.12.12");
        std::fs::create_dir_all(&fetched_folder).unwrap();
        std::fs::write(fetched_folder.join("yt-dlp.exe"), b"fetched").unwrap();
        std::fs::write(bin.join(exe("yt-dlp")), b"on path").unwrap();
        std::fs::write(bin.join(exe("node")), b"node").unwrap();
        std::fs::write(mine.join(exe("yt-dlp")), b"mine").unwrap();
        let starter = Arc::new(
            ScriptedStarter::default()
                .answering("yt-dlp.exe", "2026.12.12\n", 0)
                .answering(&exe("yt-dlp"), "2026.12.12\n", 0)
                .answering(&exe("node"), "v22.12.0\n", 0),
        );
        let inventory = Inventory::with_path(
            tools.clone(),
            starter.clone(),
            path_of(&[&bin]),
            scratch.path().to_path_buf(),
        );

        // Fetched before the path.
        let found = inventory.find(Tool::YtDlp, JsRuntimeChoice::Auto).await.unwrap();
        assert_eq!(found.source, ToolSource::Fetched);
        assert_eq!(found.path, fetched_folder.join("yt-dlp.exe"));
        // Asked once: a second listing asks nothing.
        let asked = starter.starts.lock().unwrap().len();
        let again = inventory.find(Tool::YtDlp, JsRuntimeChoice::Auto).await.unwrap();
        assert_eq!(again, found);
        assert_eq!(starter.starts.lock().unwrap().len(), asked);

        // The user's own copy first, once judged.
        let judged = inventory
            .judge_own(Tool::YtDlp, &mine.join(exe("yt-dlp")))
            .await
            .unwrap();
        assert_eq!(judged.source, ToolSource::Own);
        inventory.set_own(Tool::YtDlp, Some(judged.path.clone()));
        let found = inventory.find(Tool::YtDlp, JsRuntimeChoice::Auto).await.unwrap();
        assert_eq!(found.source, ToolSource::Own);
        inventory.set_own(Tool::YtDlp, None);

        // The runtime: no Deno anywhere, Node on the path.
        let runtime = inventory
            .find(Tool::JsRuntime, JsRuntimeChoice::Auto)
            .await
            .unwrap();
        assert_eq!(runtime.runtime, Some(JsRuntime::Node));
        assert_eq!(runtime.source, ToolSource::Path);
        assert_eq!(runtime.version, "22.12.0");
        assert_eq!(inventory.find(Tool::JsRuntime, JsRuntimeChoice::Deno).await, None);
        assert_eq!(inventory.find(Tool::Ffmpeg, JsRuntimeChoice::Auto).await, None);

        // The listing.
        let listed = inventory.list(JsRuntimeChoice::Auto).await;
        assert_eq!(listed.tools.len(), 4);
        assert!(
            listed.tools[0].found
                && listed.tools[1].found
                && !listed.tools[2].found
                && !listed.tools[3].found
        );
        assert_eq!(listed.tools[0].pin.version, "2026.12.12");
        // Every tool is fetchable since Phase 9 (FFmpeg and FFprobe from subphase 9A).
        assert!(listed.tools.iter().all(|tool| tool.pin.fetchable));
        assert_eq!(listed.folder, tools.to_string_lossy());
        assert_eq!(listed.folder_bytes, 7);

        // Removed: the path's copy remains.
        inventory.remove(Tool::YtDlp, "2026.12.12").unwrap();
        let found = inventory.find(Tool::YtDlp, JsRuntimeChoice::Auto).await.unwrap();
        assert_eq!(found.source, ToolSource::Path);
    }

    /// FFmpeg and FFprobe come in one zip and live in one folder (Phase 9, subphase 9A;
    /// docs/phase-9-plan.md, section 4.1): the install of either is the one fetch, the listing
    /// finds both in `ffmpeg/<version>/`, the encoders of the copy are read once, and the
    /// removal of either removes both.
    #[tokio::test]
    async fn ffmpeg_and_ffprobe_are_fetched_once_into_one_folder_and_removed_together() {
        let scratch = test_support::scratch_dir();
        let tools = scratch.path().join("tools");
        let pin = pin_of(Tool::Ffmpeg);
        assert_eq!(pin_of(Tool::Ffprobe).keep, pin.keep);
        assert_eq!(pin_of(Tool::Ffprobe).shares_the_folder_of, Some(Tool::Ffmpeg));
        assert_eq!(super::super::pins::home_of(Tool::Ffprobe), Tool::Ffmpeg);
        assert_eq!(super::super::pins::home_of(Tool::Ffmpeg), Tool::Ffmpeg);
        let archive = ffmpeg_zip_of_the_pin();
        let fetcher = TableFetcher::default().with_file(pin.address, &archive);
        let starter = Arc::new(ffmpeg_and_ffprobe_answering());
        let inventory = Inventory::with_path(
            tools.clone(),
            starter.clone(),
            path_of(&[]),
            scratch.path().to_path_buf(),
        );
        // The pin's digest is of the real asset; the fetcher of the test serves the test's zip,
        // so the release carries its digest.
        let mut release = Release::pinned(Tool::Ffmpeg).unwrap();
        release.sha256 = sha256_hex(&archive);
        release.size = Some(u64::try_from(archive.len()).unwrap());
        let installed = fetch::install(&fetcher, starter.as_ref(), &tools, &release, &|_| {})
            .await
            .unwrap();
        let version_folder = tools.join("ffmpeg").join("9.1");
        assert_eq!(installed.program, version_folder.join("ffmpeg.exe"));
        assert_eq!(installed.said, "n9.1-7-gb19b76de55-20261130");
        let mut names: Vec<String> = std::fs::read_dir(&version_folder)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        let mut kept: Vec<String> = pin.keep.iter().map(|name| (*name).to_owned()).collect();
        kept.sort();
        assert_eq!(
            names, kept,
            "the kept entries, each under its last component, and no other"
        );
        // Whether both programs of the one install may be run, on the systems that mark a
        // program so, is asked through a real start in `crates/service-host/tests/tools.rs`
        // (the ninety-fifth run of the workflow); the scripted starter here looks at no mode.
        assert!(
            !tools.join("ffprobe").exists(),
            "FFprobe has no folder of its own"
        );

        // Both are found, in the one folder, each by its own program.
        let ffmpeg = inventory.find(Tool::Ffmpeg, JsRuntimeChoice::Auto).await.unwrap();
        let ffprobe = inventory
            .find(Tool::Ffprobe, JsRuntimeChoice::Auto)
            .await
            .unwrap();
        assert_eq!(ffmpeg.path, version_folder.join("ffmpeg.exe"));
        assert_eq!(ffprobe.path, version_folder.join("ffprobe.exe"));
        assert_eq!(
            (ffmpeg.source, ffprobe.source),
            (ToolSource::Fetched, ToolSource::Fetched)
        );
        assert!(!ffmpeg.too_old && !ffprobe.too_old);
        let listed = inventory.list(JsRuntimeChoice::Auto).await;
        assert!(listed.tools[2].found && listed.tools[3].found);
        assert_eq!(
            listed.tools[3].path.as_deref(),
            Some(&*version_folder.join("ffprobe.exe").to_string_lossy())
        );

        // The install of FFprobe is the same install: the program is in place, so nothing is
        // fetched again and no digest is asked (the inventory's install carries the pin's
        // digest, which is the real asset's).
        let fetched_before = fetcher.fetched.lock().unwrap().len();
        let again = inventory
            .install(&fetcher, Tool::Ffprobe, None, &|_| {})
            .await
            .unwrap();
        assert_eq!(again.program, version_folder.join("ffprobe.exe"));
        assert_eq!(again.said, "n9.1-7-gb19b76de55-20261130");
        assert_eq!(fetcher.fetched.lock().unwrap().len(), fetched_before);

        // The encoders of the copy: asked once through the wrapper, remembered beside the
        // version. The scripted copy answers `-encoders` with its banner, which is a list of
        // none; a second ask starts nothing. (The install of FFprobe forgot FFmpeg's entry,
        // whose folder it shares, so the version is asked once more first; Phase 10,
        // subphase 10B.)
        let starts_before = starter.starts.lock().unwrap().len();
        let encoders = inventory.encoders_of(&ffmpeg.path).await.unwrap();
        assert!(encoders.is_empty());
        assert_eq!(starter.starts.lock().unwrap().len(), starts_before + 2);
        assert_eq!(starter.starts.lock().unwrap()[starts_before].1, ["-version"]);
        assert_eq!(
            starter.starts.lock().unwrap()[starts_before + 1].1,
            ["-hide_banner", "-encoders"]
        );
        assert_eq!(inventory.encoders_of(&ffmpeg.path).await.unwrap(), encoders);
        assert_eq!(starter.starts.lock().unwrap().len(), starts_before + 2);
        // A copy that says no version is not FFmpeg, whatever it would list: a starter that
        // answers the list to every ask answers it to `-version` too, which is no banner.
        let listing =
            ScriptedStarter::default().answering("ffmpeg.exe", test_support::fake_tool::USUAL_ENCODERS, 0);
        let fresh = Inventory::with_path(
            tools.clone(),
            Arc::new(listing),
            path_of(&[]),
            scratch.path().to_path_buf(),
        );
        assert!(fresh.encoders_of(&ffmpeg.path).await.is_none());
        // The fake tool of the tests answers both (`tests/wrapper.rs`).

        // The removal of either removes both.
        inventory.remove(Tool::Ffprobe, "9.1").unwrap();
        assert!(!version_folder.exists());
        assert_eq!(inventory.find(Tool::Ffmpeg, JsRuntimeChoice::Auto).await, None);
        assert_eq!(inventory.find(Tool::Ffprobe, JsRuntimeChoice::Auto).await, None);
        assert_eq!(
            inventory.remove(Tool::Ffmpeg, "9.1").unwrap_err().kind(),
            io::ErrorKind::NotFound
        );
    }

    /// A zip of the tests' own in the form of the pin's: every kept entry under `bin/` as the
    /// real one has them, the licence at the root, and what is not kept beside them.
    fn ffmpeg_zip_of_the_pin() -> Vec<u8> {
        let pin = pin_of(Tool::Ffmpeg);
        let mut entries: Vec<super::super::zip::tests::TestEntry> = pin
            .keep
            .iter()
            .map(|name| {
                let folder = if name.ends_with(".txt") { "" } else { "bin/" };
                super::super::zip::tests::TestEntry::new(
                    &format!("ffmpeg-n9.1-shared/{folder}{name}"),
                    name.as_bytes(),
                    true,
                )
            })
            .collect();
        entries.push(super::super::zip::tests::TestEntry::new(
            "ffmpeg-n9.1-shared/bin/ffplay.exe",
            b"not kept",
            true,
        ));
        super::super::zip::tests::archive(&entries, b"")
    }

    /// A starter whose FFmpeg and FFprobe answer every ask with their banners: the fetched
    /// copies by the names the pin keeps them under, and a copy of the user's by the name
    /// the program has on this system (`ffmpeg` on Linux and macOS, `ffmpeg.exe` on Windows).
    fn ffmpeg_and_ffprobe_answering() -> ScriptedStarter {
        let ffmpeg_banner =
            "ffmpeg version n9.1-7-gb19b76de55-20261130 Copyright (c) 2000-2026 the FFmpeg developers\n";
        ScriptedStarter::default()
            .answering("ffmpeg.exe", ffmpeg_banner, 0)
            .answering(&exe("ffmpeg"), ffmpeg_banner, 0)
            .answering(
                "ffprobe.exe",
                "ffprobe version n9.1-7-gb19b76de55-20261130 Copyright (c) 2007-2026 the FFmpeg developers\n",
                0,
            )
    }

    /// The version a program said is asked once a copy, and the three words that change a
    /// tool's copies forget every entry of the tool, with those of the tool that shares its
    /// folder (Phase 10, subphase 10B; docs/phase-10-plan.md, section 4.2): an install
    /// remembers the version it verified, and the listing after it starts the program no
    /// second time; a removal, a copy of the user's named or forgotten, forget FFmpeg's and
    /// FFprobe's entries together, the encoders with the version; a file of the user's
    /// replaced in place with the same size and time is asked anew when named again.
    #[tokio::test]
    async fn the_three_words_forget_a_tool_with_the_one_that_shares_its_folder_and_an_install_asks_once() {
        let scratch = test_support::scratch_dir();
        let tools = scratch.path().join("tools");
        let pin = pin_of(Tool::Ffmpeg);
        let archive = ffmpeg_zip_of_the_pin();
        let fetcher = TableFetcher::default().with_file(pin.address, &archive);
        let starter = Arc::new(ffmpeg_and_ffprobe_answering());
        let inventory = Inventory::with_path(
            tools.clone(),
            starter.clone(),
            path_of(&[]),
            scratch.path().to_path_buf(),
        );
        let starts = || starter.starts.lock().unwrap().len();
        let asked = |from: usize| -> Vec<String> {
            starter.starts.lock().unwrap()[from..]
                .iter()
                .map(|(program, arguments, _, _)| {
                    let name = program
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    format!("{name} {}", arguments.join(" "))
                })
                .collect()
        };

        // The install through the inventory: the zip is fetched by a release that carries
        // the test zip's digest (`Release::named` is the release page's; the pin's digest is
        // the real asset's), so the install is driven as `fetch::install` is, and the
        // inventory is told of it as `Inventory::install` tells itself.
        let mut release = Release::pinned(Tool::Ffmpeg).unwrap();
        release.sha256 = sha256_hex(&archive);
        release.size = Some(u64::try_from(archive.len()).unwrap());
        let before = starts();
        let installed = fetch::install(&fetcher, starter.as_ref(), &tools, &release, &|_| {})
            .await
            .unwrap();
        assert_eq!(asked(before), ["ffmpeg.exe -version"]);
        // What `Inventory::install` does once the fetch is done, without the fetch of the
        // real asset: forgets the tool and remembers the verified program.
        inventory.forget_tool(Tool::Ffmpeg);
        let (size, modified) = marks_of(&installed.program).unwrap();
        inventory.remember(
            Tool::Ffmpeg,
            &installed.program,
            size,
            modified,
            Some(installed.said.clone()),
        );
        assert_eq!(inventory.known_count(), 1);

        // The listing after the install starts FFmpeg no second time; FFprobe, found beside
        // it, is asked once; the listing after that starts nothing.
        let before = starts();
        let listed = inventory.list(JsRuntimeChoice::Auto).await;
        assert!(listed.tools[2].found && listed.tools[3].found);
        assert_eq!(asked(before), ["ffprobe.exe -version"]);
        let before = starts();
        let _ = inventory.list(JsRuntimeChoice::Auto).await;
        let _ = inventory.list(JsRuntimeChoice::Auto).await;
        assert_eq!(asked(before), Vec::<String>::new());
        assert_eq!(inventory.known_count(), 2);

        // The encoders ride the same entry: asked once, and kept with the version.
        let ffmpeg = installed.program.clone();
        let before = starts();
        assert!(inventory.encoders_of(&ffmpeg).await.is_some());
        assert!(inventory.encoders_of(&ffmpeg).await.is_some());
        assert_eq!(asked(before), ["ffmpeg.exe -hide_banner -encoders"]);

        // Forgetting FFprobe forgets FFmpeg, whose folder it shares: both are asked again,
        // the encoders with the version.
        inventory.forget_tool(Tool::Ffprobe);
        assert_eq!(inventory.known_count(), 0);
        let before = starts();
        let _ = inventory.list(JsRuntimeChoice::Auto).await;
        assert!(inventory.encoders_of(&ffmpeg).await.is_some());
        let mut again = asked(before);
        again.sort();
        assert_eq!(
            again,
            [
                "ffmpeg.exe -hide_banner -encoders",
                "ffmpeg.exe -version",
                "ffprobe.exe -version"
            ]
        );
        // The runtime is no part of that family.
        inventory.forget_tool(Tool::JsRuntime);
        assert_eq!(inventory.known_count(), 2);

        // An install of FFprobe with the program in place: the program is asked once by the
        // install, remembered, and FFmpeg, whose entry the install forgot, is asked by the
        // listing once; then nothing.
        let before = starts();
        let again = inventory
            .install(&fetcher, Tool::Ffprobe, None, &|_| {})
            .await
            .unwrap();
        assert_eq!(again.said, "n9.1-7-gb19b76de55-20261130");
        let _ = inventory.list(JsRuntimeChoice::Auto).await;
        let _ = inventory.list(JsRuntimeChoice::Auto).await;
        assert_eq!(asked(before), ["ffprobe.exe -version", "ffmpeg.exe -version"]);

        // A copy of the user's: judged by one ask, answered from memory after; replaced in
        // place with the same size and the same time, it is answered from memory still (the
        // marks are the key), and asked anew when named again (`tools.use_own` forgets the
        // tool first).
        // (Named as the program is on this system: `ffmpeg.exe` is not the program on Linux,
        // where the hundred-and-fourth run of the workflow refused it.)
        let mine = scratch.path().join("mine");
        std::fs::create_dir_all(&mine).unwrap();
        let own = mine.join(exe("ffmpeg"));
        std::fs::write(&own, b"the first build").unwrap();
        let kept_time = std::fs::metadata(&own).unwrap().modified().unwrap();
        // The own copy's asks name the program as this system names it.
        let own_asked = format!("{} -version", exe("ffmpeg"));
        let before = starts();
        inventory.judge_own(Tool::Ffmpeg, &own).await.unwrap();
        assert!(inventory.version_of(Tool::Ffmpeg, None, &own).await.is_some());
        assert_eq!(asked(before), std::slice::from_ref(&own_asked));
        std::fs::write(&own, b"the other build").unwrap();
        std::fs::File::options()
            .write(true)
            .open(&own)
            .unwrap()
            .set_modified(kept_time)
            .unwrap();
        assert_eq!(marks_of(&own).unwrap(), (15, Some(kept_time)));
        let before = starts();
        assert!(inventory.version_of(Tool::Ffmpeg, None, &own).await.is_some());
        assert_eq!(asked(before), Vec::<String>::new());
        inventory.judge_own(Tool::Ffmpeg, &own).await.unwrap();
        assert_eq!(asked(before), std::slice::from_ref(&own_asked));
        // Named, the copy is remembered (FFprobe's fetched copy, forgotten with the family
        // when the copy was judged, is asked once more); forgotten, the copy takes the
        // tool's entries with it.
        inventory.set_own(Tool::Ffmpeg, Some(own.clone()));
        let before = starts();
        let _ = inventory.list(JsRuntimeChoice::Auto).await;
        let _ = inventory.list(JsRuntimeChoice::Auto).await;
        assert_eq!(asked(before), ["ffprobe.exe -version"]);
        inventory.set_own(Tool::Ffmpeg, None);
        assert_eq!(inventory.known_count(), 0);

        // A removal forgets the tool too.
        let _ = inventory.list(JsRuntimeChoice::Auto).await;
        assert_eq!(inventory.known_count(), 2);
        inventory.remove(Tool::Ffmpeg, "9.1").unwrap();
        assert_eq!(inventory.known_count(), 0);
    }

    /// A copy whose banner names a version that is no numbers (the GPL nightly on this
    /// machine's `PATH`, `N-124716-g054dffd133-20260531`) is FFmpeg all the same: its version is
    /// the banner's third word, it is not held to the floor, and its encoders are read (D153,
    /// points 6 and 7; the owner's question at the close of 9A).
    #[tokio::test]
    async fn a_nightly_copy_whose_version_is_no_numbers_is_asked_for_its_encoders_all_the_same() {
        let scratch = test_support::scratch_dir();
        let tools = scratch.path().join("tools");
        let bin = scratch.path().join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let program = bin.join(exe("ffmpeg"));
        std::fs::write(&program, b"a nightly").unwrap();
        // The scripted starter answers every ask with the banner: the version is read from it,
        // and the encoders' list, which is the banner too, is read as a list of none; what
        // matters is that the list was asked for at all.
        let starter = Arc::new(ScriptedStarter::default().answering(
            &exe("ffmpeg"),
            "ffmpeg version N-124716-g054dffd133-20260531 Copyright (c) 2000-2026 the FFmpeg developers\nbuilt with gcc 15.1.0\n",
            0,
        ));
        let inventory = Inventory::with_path(
            tools,
            starter.clone(),
            path_of(&[&bin]),
            scratch.path().to_path_buf(),
        );
        let found = inventory.find(Tool::Ffmpeg, JsRuntimeChoice::Auto).await.unwrap();
        assert_eq!(found.version, "N-124716-g054dffd133-20260531");
        assert!(!found.too_old);
        assert_eq!(found.source, ToolSource::Path);
        let asked_before = starter.starts.lock().unwrap().len();
        assert!(inventory.encoders_of(&found.path).await.is_some());
        let starts = starter.starts.lock().unwrap();
        assert_eq!(starts.len(), asked_before + 1);
        assert_eq!(starts[asked_before].1, ["-hide_banner", "-encoders"]);
    }

    #[tokio::test]
    async fn a_copy_that_does_not_answer_is_passed_over_and_a_too_old_one_is_reported_as_such() {
        let scratch = test_support::scratch_dir();
        let tools = scratch.path().join("tools");
        let bin = scratch.path().join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let fetched_folder = tools.join("yt_dlp").join("2026.12.12");
        std::fs::create_dir_all(&fetched_folder).unwrap();
        std::fs::write(fetched_folder.join("yt-dlp.exe"), b"broken").unwrap();
        std::fs::write(bin.join(exe("yt-dlp")), b"old").unwrap();
        std::fs::write(bin.join(exe("qjs")), b"qjs").unwrap();
        // The fetched copy prints nothing; the path's copy is a year old; QuickJS is too old.
        let starter = Arc::new(
            ScriptedStarter::default()
                .answering_at(&fetched_folder.join("yt-dlp.exe"), "", 1)
                .answering(&exe("yt-dlp"), "2025.06.01\n", 0)
                .answering(&exe("qjs"), "0.10.1\n", 0),
        );
        let inventory = Inventory::with_path(tools, starter, path_of(&[&bin]), scratch.path().to_path_buf());
        let found = inventory.find(Tool::YtDlp, JsRuntimeChoice::Auto).await.unwrap();
        assert_eq!(found.source, ToolSource::Path);
        assert!(found.too_old);
        let state = inventory.state_of(Tool::YtDlp, JsRuntimeChoice::Auto).await;
        assert!(state.found && state.too_old);
        assert_eq!(state.version.as_deref(), Some("2025.06.01"));
        let runtime = inventory
            .find(Tool::JsRuntime, JsRuntimeChoice::Auto)
            .await
            .unwrap();
        assert_eq!(runtime.runtime, Some(JsRuntime::Quickjs));
        assert!(runtime.too_old);
    }

    #[tokio::test]
    async fn the_users_own_copy_is_judged_before_it_is_kept() {
        let scratch = test_support::scratch_dir();
        let tools = scratch.path().join("tools");
        std::fs::create_dir_all(tools.join("yt_dlp").join("2026.12.12")).unwrap();
        std::fs::write(tools.join("yt_dlp").join("2026.12.12").join("yt-dlp.exe"), b"x").unwrap();
        let mine = scratch.path().join("mine");
        std::fs::create_dir_all(&mine).unwrap();
        std::fs::write(mine.join(exe("yt-dlp")), b"x").unwrap();
        std::fs::write(mine.join(exe("deno")), b"x").unwrap();
        std::fs::write(mine.join("notes.txt"), b"x").unwrap();
        let starter = Arc::new(
            ScriptedStarter::default()
                .answering(&exe("yt-dlp"), "usage\n", 2)
                .answering(
                    &exe("deno"),
                    "deno 2.9.10 (stable, release, x86_64-pc-windows-msvc)\n",
                    0,
                ),
        );
        let inventory =
            Inventory::with_path(tools.clone(), starter, path_of(&[]), scratch.path().to_path_buf());
        assert!(matches!(
            inventory
                .judge_own(Tool::YtDlp, Path::new("relative/yt-dlp.exe"))
                .await,
            Err(OwnError::NotAbsolute)
        ));
        assert!(matches!(
            inventory.judge_own(Tool::YtDlp, &mine).await,
            Err(OwnError::NotAFile)
        ));
        assert!(matches!(
            inventory.judge_own(Tool::YtDlp, &mine.join("notes.txt")).await,
            Err(OwnError::NotTheProgram { .. })
        ));
        assert!(matches!(
            inventory
                .judge_own(Tool::JsRuntime, &mine.join(exe("yt-dlp")))
                .await,
            Err(OwnError::NotTheProgram { .. })
        ));
        assert!(matches!(
            inventory
                .judge_own(
                    Tool::YtDlp,
                    &tools.join("yt_dlp").join("2026.12.12").join("yt-dlp.exe")
                )
                .await,
            Err(OwnError::UnderTheToolsFolder)
        ));
        let not_answering = inventory
            .judge_own(Tool::YtDlp, &mine.join(exe("yt-dlp")))
            .await
            .unwrap_err();
        assert!(
            matches!(
                not_answering,
                OwnError::NotAnswering(Unanswered::Code { code: 2, .. })
            ),
            "{not_answering:?}"
        );
        assert_eq!(
            not_answering.to_string(),
            "the program did not say its version: the program ended with code 2"
        );
        let deno = inventory
            .judge_own(Tool::JsRuntime, &mine.join(exe("deno")))
            .await
            .unwrap();
        assert_eq!(deno.runtime, Some(JsRuntime::Deno));
        assert_eq!(deno.version, "2.9.10");
        assert!(!deno.too_old);
        inventory.set_own(Tool::JsRuntime, Some(deno.path.clone()));
        assert_eq!(inventory.own(Tool::JsRuntime), Some(deno.path.clone()));
        let found = inventory
            .find(Tool::JsRuntime, JsRuntimeChoice::Auto)
            .await
            .unwrap();
        assert_eq!(found.source, ToolSource::Own);
        // Chosen Node, the own Deno is not it.
        assert_eq!(inventory.find(Tool::JsRuntime, JsRuntimeChoice::Node).await, None);
    }

    #[tokio::test]
    async fn the_check_compares_the_latest_release_with_the_copy_in_use_or_the_pin() {
        let scratch = test_support::scratch_dir();
        let tools = scratch.path().join("tools");
        let fetcher = TableFetcher::default().with_redirect(
            "https://github.com/yt-dlp/yt-dlp/releases/latest",
            Some("https://github.com/yt-dlp/yt-dlp/releases/tag/2027.01.05"),
        );
        let starter = Arc::new(ScriptedStarter::default().answering("yt-dlp.exe", "2027.01.05\n", 0));
        let inventory =
            Inventory::with_path(tools.clone(), starter, path_of(&[]), scratch.path().to_path_buf());
        let checked = inventory
            .check(&fetcher, Tool::YtDlp, JsRuntimeChoice::Auto)
            .await
            .unwrap();
        assert_eq!(checked.latest, "2027.01.05");
        assert!(checked.newer);
        assert_eq!(checked.installed, None);
        // Installed at that version: not newer.
        let program_bytes = b"the newer one".to_vec();
        let fetcher = fetcher
            .with_text(
                "https://github.com/yt-dlp/yt-dlp/releases/download/2027.01.05/SHA2-256SUMS",
                &format!("{}  yt-dlp.exe\n", sha256_hex(&program_bytes)),
            )
            .with_file(
                "https://github.com/yt-dlp/yt-dlp/releases/download/2027.01.05/yt-dlp.exe",
                &program_bytes,
            );
        let installed = inventory
            .install(&fetcher, Tool::YtDlp, Some("2027.01.05"), &|_| {})
            .await
            .unwrap();
        assert_eq!(installed.version, "2027.01.05");
        let checked = inventory
            .check(&fetcher, Tool::YtDlp, JsRuntimeChoice::Auto)
            .await
            .unwrap();
        assert!(!checked.newer);
        assert_eq!(checked.installed.as_deref(), Some("2027.01.05"));
        // FFmpeg's release is pinned and never checked (Phase 9, Decision D); a version other
        // than the pin is not fetched, since the project's tags are no release tags.
        assert!(matches!(
            inventory
                .check(&fetcher, Tool::Ffmpeg, JsRuntimeChoice::Auto)
                .await,
            Err(CheckError::Pinned)
        ));
        assert!(matches!(
            inventory
                .install(&fetcher, Tool::Ffmpeg, Some("9.2"), &|_| {})
                .await,
            Err(InstallError::NotFetchable)
        ));
        assert!(matches!(
            inventory
                .install(
                    &fetcher,
                    Tool::Ffprobe,
                    Some("autobuild-2026-12-31-12-45"),
                    &|_| {}
                )
                .await,
            Err(InstallError::NotFetchable)
        ));
    }
}
