//! Starting a program beside the one that runs: the engine process, which the desktop program
//! starts when no engine answers at the endpoint (docs/phase-7-plan.md, section 4.3;
//! docs/roadmap.md, D117), and since Phase 8 (subphase 8C; docs/phase-8-plan.md, sections 2.6
//! and 4.5) a tool of the media manager, yt-dlp or the runtime it asks for, which the engine
//! runs for a probe or a transfer the user asked for.
//!
//! Only this crate may start another program (docs/architecture.md, section 4, rule 9: the
//! media crate asks, this file starts), and this is the one file of the crate that does. What
//! is started is a program of the product's own, found beside the executable of the program
//! that starts it, or a tool at an absolute path the media manager judged (its own tools
//! folder, the user's named copy, or an entry of the user's `PATH` it walked itself): no name
//! is looked up on a path here, and nothing the user typed is run. The engine process is
//! detached from the console and the standard streams of its starter and has the environment
//! of its starter, which is the user's own session. A tool has no window, its input closed,
//! its output piped to the caller, the working folder the caller names, and the environment
//! the caller builds and no other: nothing of the user's session reaches it that the media
//! manager did not put there.
#![allow(clippy::disallowed_types)]

use std::ffi::OsStr;
#[cfg(feature = "tools")]
use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

/// Where a program of the product that stands beside this one is: in the folder of this
/// program's own executable, under `name` with the executable suffix of the system.
///
/// # Errors
///
/// If the system cannot say where this program's executable is, or the program is not beside it.
pub fn program_beside(name: &str) -> io::Result<PathBuf> {
    let own = std::env::current_exe()?;
    let folder = own
        .parent()
        .ok_or_else(|| io::Error::other("this program's executable has no folder"))?;
    let path = folder.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
    if !path.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!("{} is not beside this program", path.display()),
        ));
    }
    Ok(path)
}

/// A program that was started beside this one.
pub struct Started {
    child: Child,
}

impl Started {
    /// The process identifier the system gave it.
    pub fn id(&self) -> u32 {
        self.child.id()
    }

    /// Whether the process has ended, and with what code where the system says one. Asking
    /// lets the system forget a process that has ended.
    pub fn has_ended(&mut self) -> Option<Option<i32>> {
        match self.child.try_wait() {
            Ok(Some(status)) => Some(status.code()),
            Ok(None) => None,
            // A process the system cannot be asked about is one it has forgotten: it is over.
            Err(_) => Some(None),
        }
    }

    /// Ends the process by force. For a process that will not end in order: what the engine
    /// holds is safe against it (docs/download-engine.md, section 9).
    pub fn end_by_force(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Starts `program` with `arguments`, detached: without a console or window of its own, with
/// no stream of this program's, and with this program's environment and working folder.
///
/// # Errors
///
/// If the system cannot start it.
pub fn start_detached(program: &Path, arguments: &[impl AsRef<OsStr>]) -> io::Result<Started> {
    let mut command = Command::new(program);
    command
        .args(arguments)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    detach(&mut command);
    Ok(Started {
        child: command.spawn()?,
    })
}

/// Windows: no console window for the process, and a process group of its own, so that a
/// Ctrl+C in a console the starter may have does not reach it.
#[cfg(windows)]
fn detach(command: &mut Command) {
    use std::os::windows::process::CommandExt;

    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    command.creation_flags(CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP);
}

/// Linux and macOS: a process group of its own, so that the signals of the starter's terminal
/// do not reach it. The signals that are its own end it in order.
#[cfg(unix)]
fn detach(command: &mut Command) {
    use std::os::unix::process::CommandExt;

    command.process_group(0);
}

/// A tool of the media manager that was started: its process, and its two outputs, which the
/// caller reads. Whoever started it ends it ([`Tool::end`]) or waits for it ([`Tool::wait`]);
/// one that is dropped while it runs is ended by the system, since nobody reads it any more.
/// With the feature `tools`, which the media manager asks for and the desktop shell does not.
#[cfg(feature = "tools")]
pub struct Tool {
    child: tokio::process::Child,
    /// Windows: the job object the process is under (Phase 9, Decision B), held for as long as
    /// the tool is, and closed with it, which ends the tool's whole tree.
    #[cfg(windows)]
    _job: crate::windows::JobObject,
}

/// How often a tool that is waited for is asked whether it has ended, beside the word of the
/// runtime ([`Tool::wait`]).
#[cfg(feature = "tools")]
const LOOK_FOR_THE_END: std::time::Duration = std::time::Duration::from_millis(100);

/// How many ends of tools were found by asking, not told by the runtime ([`Tool::wait`]),
/// since the program started. This crate writes no log of its own; the host reads the count
/// through [`ends_found_by_asking`] and says it beside a tool's end.
#[cfg(feature = "tools")]
static ENDS_FOUND_BY_ASKING: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// How many ends of tools were found by asking the system, not told by the runtime, since the
/// program started: one more than before means a signal of the tool's end was missed, or
/// came after [`LOOK_FOR_THE_END`] (the record of Phase 11A, docs/roadmap.md, D162).
#[cfg(feature = "tools")]
#[must_use]
pub fn ends_found_by_asking() -> u64 {
    ENDS_FOUND_BY_ASKING.load(std::sync::atomic::Ordering::Relaxed)
}

#[cfg(feature = "tools")]
impl std::fmt::Debug for Tool {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Tool")
            .field("id", &self.child.id())
            .finish_non_exhaustive()
    }
}

/// How a tool is held back while it runs (Phase 9, Decision B; docs/phase-9-plan.md, section
/// 4.10): the share of the machine's processor time its whole tree may use at most, as a hard
/// cap, where the mode names one. On Windows the cap is that of the job object the tool is put
/// under; on Linux and macOS no cap is set (a cap there would need calls that need `unsafe`,
/// which no file of the project that is compiled there may contain), and the tool is held back
/// by the threads it is told to use alone.
#[cfg(feature = "tools")]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Restraint {
    /// The cap, in percent of the whole machine, 1 to 100; `None` for no cap.
    pub cap_percent: Option<u8>,
}

#[cfg(feature = "tools")]
impl Restraint {
    /// No cap: Performance.
    pub const NONE: Self = Self { cap_percent: None };

    /// A cap of `percent` of the machine.
    #[must_use]
    pub const fn capped(percent: u8) -> Self {
        Self {
            cap_percent: Some(percent),
        }
    }
}

#[cfg(feature = "tools")]
impl Tool {
    /// The process identifier the system gave it.
    pub fn id(&self) -> Option<u32> {
        self.child.id()
    }

    /// The standard output of the tool, to be read by the caller; once.
    pub fn take_stdout(&mut self) -> Option<tokio::process::ChildStdout> {
        self.child.stdout.take()
    }

    /// The standard error of the tool, to be read by the caller; once.
    pub fn take_stderr(&mut self) -> Option<tokio::process::ChildStderr> {
        self.child.stderr.take()
    }

    /// Waits for the tool to end by itself, and says its exit code, where the system says one.
    ///
    /// The runtime tells the end of a child by what the system gives it: on Linux a descriptor
    /// of the child, on Windows a wait on its handle, and on macOS the signal `SIGCHLD`, which
    /// a process can miss (tokio-rs/tokio#8875: a thread that blocks the signal, which the
    /// system's own dispatch threads do, and the mask is inherited; the reaper that would ask
    /// the kernel instead is not released). So the process is asked every
    /// [`LOOK_FOR_THE_END`] as well, which costs nothing while the wait is short, and turns a
    /// signal that never comes into a wait of that much.
    ///
    /// # Errors
    ///
    /// If the system cannot be asked about the process.
    pub async fn wait(&mut self) -> io::Result<Option<i32>> {
        loop {
            match tokio::time::timeout(LOOK_FOR_THE_END, self.child.wait()).await {
                Ok(status) => return Ok(status?.code()),
                Err(_not_yet) => {
                    if let Some(status) = self.child.try_wait()? {
                        // Counted for the record: a tool whose end the runtime did not tell
                        // of within the wait is one whose signal was missed, or was late.
                        ENDS_FOUND_BY_ASKING.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        return Ok(status.code());
                    }
                }
            }
        }
    }

    /// Ends the tool by force and waits until the system has let go of it: on a cancel, on a
    /// pause, on a stall, and when the engine exits. A tool that has ended already is waited
    /// for all the same, and the wait looks for the end as [`Tool::wait`] does.
    pub async fn end(&mut self) {
        let _ = self.child.start_kill();
        let _ = self.wait().await;
    }

    /// Whether the tool has ended by itself, without waiting: its exit code where it has,
    /// `None` while it runs.
    ///
    /// # Errors
    ///
    /// If the system cannot be asked about the process.
    pub fn has_ended(&mut self) -> io::Result<Option<Option<i32>>> {
        Ok(self.child.try_wait()?.map(|status| status.code()))
    }

    /// The processor time the tool's process has used so far, in its own code and in the
    /// system's on its behalf (Phase 9: the measurement of a cap), while the tool is held: once
    /// it is waited for, the system has let go of it and there is nothing to read. `None` where
    /// the system does not say, or on a system where this is not read.
    pub fn processor_time(&self) -> Option<std::time::Duration> {
        #[cfg(windows)]
        {
            let handle = self.child.raw_handle()?;
            let (user, kernel) = crate::windows::process_times_of(handle).ok()?;
            Some(user + kernel)
        }
        #[cfg(not(windows))]
        {
            None
        }
    }
}

/// Starts a tool of the media manager: `program` by its absolute path, with `arguments` as
/// they are given, in `working_folder`, with `environment` as its whole environment and nothing
/// of this process's, no window on Windows, below normal priority, its standard input closed and
/// its outputs piped to the caller. The process is not detached from this one's group: it is
/// this process's child, ended by it. On Windows it is put under a job object the moment it is
/// started (Phase 9, Decision B): the job ends the tool's whole tree when the tool is let go
/// of, and holds the tree to the cap of `restraint`; a process that cannot be put under its
/// job is ended at once and the start fails, so that no tool runs outside one.
///
/// # Errors
///
/// `InvalidInput` for a program that is not an absolute path, or a working folder that is
/// not; otherwise what the system says when it cannot start the program, make the job, or put
/// the process under it.
#[cfg(feature = "tools")]
pub fn start_tool(
    program: &Path,
    arguments: &[OsString],
    environment: &[(OsString, OsString)],
    working_folder: &Path,
    restraint: Restraint,
) -> io::Result<Tool> {
    if !program.is_absolute() || !working_folder.is_absolute() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "a tool is started by an absolute path, in an absolute folder",
        ));
    }
    let mut command = tokio::process::Command::new(program);
    command
        .args(arguments)
        .env_clear()
        .envs(environment.iter().map(|(name, value)| (name, value)))
        .current_dir(working_folder)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    no_window(&mut command);
    held_back(command, restraint)
}

/// Why a tool that the system started could not be held: the process could not be put under
/// the job object made for it (Phase 9, subphase 9B; docs/phase-9-plan.md, section 4.10).
/// Carried inside the `io::Error` of [`start_tool`] (`io::Error::get_ref`), so that the
/// wrapper tells it from a program that could not be started at all, which is the one error
/// that means the tool is missing.
#[cfg(feature = "tools")]
#[derive(Debug)]
pub struct NotHeld {
    /// What the system said.
    pub reason: String,
}

#[cfg(feature = "tools")]
impl std::fmt::Display for NotHeld {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "the tool could not be placed under the engine's control (job object): {}",
            self.reason
        )
    }
}

#[cfg(feature = "tools")]
impl std::error::Error for NotHeld {}

/// Windows: the job is made before the process, with the limits of `restraint`, and the process
/// is put under it the moment `CreateProcessW` has returned. In the moment between, the process
/// runs under no job, which is accepted (docs/phase-9-plan.md, section 4.10): FFmpeg starts no
/// process, and yt-dlp's bootloader unpacks itself for a second before it starts its interpreter.
/// An assignment that fails ends the process by force (`start_kill`) and fails the start with
/// [`NotHeld`]; the process is waited for by nobody here, since the handle goes with this
/// function and the runtime reaps the process (`kill_on_drop`).
#[cfg(all(feature = "tools", windows))]
fn held_back(mut command: tokio::process::Command, restraint: Restraint) -> io::Result<Tool> {
    let job = crate::windows::JobObject::new(restraint.cap_percent)?;
    let mut child = command.spawn()?;
    let Some(handle) = child.raw_handle() else {
        let _ = child.start_kill();
        return Err(io::Error::other(NotHeld {
            reason: "the system gave no handle of the process".to_owned(),
        }));
    };
    if let Err(error) = job.assign(handle) {
        let _ = child.start_kill();
        return Err(io::Error::other(NotHeld {
            reason: error.to_string(),
        }));
    }
    Ok(Tool { child, _job: job })
}

/// Linux and macOS: no job object, and no cap; the tool is this process's child, ended by it.
#[cfg(all(feature = "tools", not(windows)))]
fn held_back(mut command: tokio::process::Command, _restraint: Restraint) -> io::Result<Tool> {
    Ok(Tool {
        child: command.spawn()?,
    })
}

/// The names of the variables a tool's environment is built from on this system
/// ([`tool_environment`]): where it may write, and what it needs of the system.
#[cfg(feature = "tools")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ToolEnvironmentNames {
    /// The variable that names the folders programs are found in: the tool's own folder alone.
    pub path: &'static str,
    /// The variable that names the user's profile: a folder of the tools folder.
    pub home: &'static str,
    /// The variables that name the temporary folder: a folder of the tools folder.
    pub temporary: &'static [&'static str],
    /// The variables of this process that are passed on as they are: what a program needs
    /// of the system, and nothing of the user.
    pub system: &'static [&'static str],
    /// The variables set to a fixed value of this file's own, whatever this process has.
    pub fixed: &'static [(&'static str, &'static str)],
}

/// The names on Windows: the root folder of the system and the system's drive are passed on,
/// the profile is `USERPROFILE` with its two application-data folders, the temporary folder
/// `TEMP` and `TMP`.
#[cfg(all(feature = "tools", windows))]
pub const TOOL_ENVIRONMENT: ToolEnvironmentNames = ToolEnvironmentNames {
    path: "PATH",
    home: "USERPROFILE",
    temporary: &["TEMP", "TMP"],
    system: &["SYSTEMROOT", "SystemDrive"],
    fixed: &[],
};

/// The names on Linux and macOS: `HOME`, `TMPDIR`, a `LANG` of UTF-8 so that the tool reads
/// and writes its names as the engine does, and nothing of this process's own.
#[cfg(all(feature = "tools", not(windows)))]
pub const TOOL_ENVIRONMENT: ToolEnvironmentNames = ToolEnvironmentNames {
    path: "PATH",
    home: "HOME",
    temporary: &["TMPDIR"],
    system: &[],
    fixed: &[("LANG", "C.UTF-8")],
};

/// The environment of a tool at `program`, built fresh (docs/phase-8-plan.md, Decision F):
/// what the system needs, a path of the tool's own folder alone, the temporary folder and the
/// profile pointed into `tools_folder`, so that nothing of the user's is read or written by
/// the tool. Nothing of this process's environment is in it but what [`TOOL_ENVIRONMENT`]
/// names as the system's.
#[cfg(feature = "tools")]
pub fn tool_environment(program: &Path, tools_folder: &Path) -> Vec<(OsString, OsString)> {
    let own_folder = program.parent().map(Path::to_path_buf).unwrap_or_default();
    let temporary = tools_folder.join("tmp");
    let home = tools_folder.join("home");
    let mut environment: Vec<(OsString, OsString)> = Vec::new();
    for name in TOOL_ENVIRONMENT.system {
        if let Some(value) = std::env::var_os(name) {
            environment.push((OsString::from(name), value));
        }
    }
    environment.push((OsString::from(TOOL_ENVIRONMENT.path), own_folder.into_os_string()));
    for name in TOOL_ENVIRONMENT.temporary {
        environment.push((OsString::from(name), temporary.clone().into_os_string()));
    }
    environment.push((
        OsString::from(TOOL_ENVIRONMENT.home),
        home.clone().into_os_string(),
    ));
    for (name, value) in TOOL_ENVIRONMENT.fixed {
        environment.push((OsString::from(name), OsString::from(value)));
    }
    #[cfg(windows)]
    {
        environment.push((
            "APPDATA".into(),
            home.join("AppData").join("Roaming").into_os_string(),
        ));
        environment.push((
            "LOCALAPPDATA".into(),
            home.join("AppData").join("Local").into_os_string(),
        ));
    }
    environment
}

/// Marks `program`, a tool the media manager fetched and verified, as one the system may run:
/// on Linux and macOS the execute bit is set for the user who runs the program, beside the
/// bits the file has; on Windows nothing is marked, since what runs is decided by the name.
/// A file written by the engine has no such bit on Unix, and a program without it cannot be
/// started (Phase 8, subphase 8C; the eighty-third run of the workflow).
///
/// # Errors
///
/// If the file's permissions cannot be read or written.
#[cfg(feature = "tools")]
pub fn mark_executable(program: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;

        let mut permissions = std::fs::metadata(program)?.permissions();
        permissions.set_mode(permissions.mode() | 0o100);
        std::fs::set_permissions(program, permissions)?;
    }
    #[cfg(not(unix))]
    {
        let _ = program;
    }
    Ok(())
}

/// Windows: no console window for the tool, which is a console program, and a priority below
/// normal (Phase 9, Decision B), so that the window and the engine's own work come first.
#[cfg(all(feature = "tools", windows))]
fn no_window(command: &mut tokio::process::Command) {
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x0000_4000;
    command.creation_flags(CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS);
}

#[cfg(all(feature = "tools", not(windows)))]
fn no_window(_: &mut tokio::process::Command) {}

/// For the tests of the endpoint (docs/phase-7-plan.md, section 7): what the security
/// descriptor of the pipe `name` grants, as Windows writes it in the language of `sddl.h`, read
/// by Windows PowerShell as a client of the pipe that asks to read its descriptor. Never part of
/// a product build: a program is looked up on the path here, which the product never does.
#[cfg(all(test, windows))]
pub(crate) fn pipe_descriptor_for_a_test(name: &str) -> io::Result<String> {
    let pipe = name.strip_prefix(r"\\.\pipe\").unwrap_or(name);
    if !pipe
        .chars()
        .all(|character| character.is_ascii_alphanumeric() || ".-".contains(character))
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "not a name of a door",
        ));
    }
    let script = format!(
        "$rights = [System.IO.Pipes.PipeAccessRights]::ReadData -bor [System.IO.Pipes.PipeAccessRights]::WriteData -bor \
         [System.IO.Pipes.PipeAccessRights]::ReadPermissions; \
         $client = New-Object System.IO.Pipes.NamedPipeClientStream('.', '{pipe}', $rights, \
         [System.IO.Pipes.PipeOptions]::None, [System.Security.Principal.TokenImpersonationLevel]::Identification, \
         [System.IO.HandleInheritability]::None); \
         $client.Connect(10000); \
         $client.GetAccessControl().GetSecurityDescriptorSddlForm('Access'); \
         $client.Dispose()"
    );
    let output = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .stdin(Stdio::null())
        .output()?;
    if !output.status.success() {
        return Err(io::Error::other(
            String::from_utf8_lossy(&output.stderr).into_owned(),
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_beside_this_one_is_found_by_its_name_and_nothing_else_is() {
        // The test program itself stands beside itself.
        let own = std::env::current_exe().unwrap();
        let stem = own.file_stem().unwrap().to_str().unwrap().to_owned();
        assert_eq!(program_beside(&stem).unwrap(), own);
        let missing = program_beside("no-such-program-of-the-product").unwrap_err();
        assert_eq!(missing.kind(), io::ErrorKind::NotFound);
    }

    #[test]
    fn a_program_that_is_not_there_is_not_started() {
        let kind = match start_detached(Path::new("no-such-program-of-the-product"), &["--version"]) {
            Ok(_) => panic!("a program that is not there was started"),
            Err(error) => error.kind(),
        };
        assert_eq!(kind, io::ErrorKind::NotFound);
    }

    /// A tool is started by an absolute path, in an absolute folder, and by nothing else.
    #[tokio::test]
    async fn a_tool_is_started_by_an_absolute_path_alone() {
        let folder = test_support::scratch_dir();
        let relative = start_tool(Path::new("yt-dlp.exe"), &[], &[], folder.path(), Restraint::NONE);
        assert_eq!(relative.unwrap_err().kind(), io::ErrorKind::InvalidInput);
        let own = std::env::current_exe().unwrap();
        let relative_folder = start_tool(&own, &[], &[], Path::new("tools"), Restraint::NONE);
        assert_eq!(relative_folder.unwrap_err().kind(), io::ErrorKind::InvalidInput);
        let missing = start_tool(
            &folder.path().join("no-such-tool.exe"),
            &[],
            &[],
            folder.path(),
            Restraint::NONE,
        );
        assert_eq!(missing.unwrap_err().kind(), io::ErrorKind::NotFound);
    }

    /// The test program itself, started as a tool: it ends at once, and is waited for twice over.
    #[tokio::test]
    async fn a_tool_that_has_ended_is_waited_for_and_ended_again_without_harm() {
        let folder = test_support::scratch_dir();
        let own = std::env::current_exe().unwrap();
        // The test program with a filter that matches no test: it lists nothing and ends.
        let arguments = [
            OsString::from("no_such_test_of_this_program"),
            OsString::from("--list"),
        ];
        let environment = [(
            OsString::from("SYSTEMROOT"),
            std::env::var_os("SYSTEMROOT").unwrap_or_default(),
        )];
        let mut tool = start_tool(
            &own,
            &arguments,
            &environment,
            folder.path(),
            Restraint::capped(50),
        )
        .unwrap();
        assert!(tool.id().is_some());
        let mut stdout = tool.take_stdout().unwrap();
        assert!(tool.take_stdout().is_none());
        let mut read = Vec::new();
        tokio::io::AsyncReadExt::read_to_end(&mut stdout, &mut read)
            .await
            .unwrap();
        let code = tool.wait().await.unwrap();
        assert_eq!(code, Some(0), "{}", String::from_utf8_lossy(&read));
        tool.end().await;
    }

    /// Windows (Phase 9, Decision B): a tool is under a job object that ends its whole tree when
    /// the tool is let go of. The tool is PowerShell, told to start a second PowerShell that
    /// sleeps and to print its number; when the tool is dropped, the job is closed and the
    /// second process is gone with it.
    #[cfg(windows)]
    #[tokio::test]
    async fn the_tree_of_a_tool_ends_when_the_tool_is_let_go_of() {
        let folder = test_support::scratch_dir();
        let powershell = powershell_of_the_system();
        let script = "$second = Start-Process -PassThru -WindowStyle Hidden -FilePath $env:SYSTEMROOT\\System32\\WindowsPowerShell\\v1.0\\powershell.exe \
                      -ArgumentList '-NoProfile','-NonInteractive','-Command','Start-Sleep -Seconds 120'; \
                      [Console]::Out.WriteLine($second.Id); [Console]::Out.Flush(); Start-Sleep -Seconds 120";
        let arguments = [
            OsString::from("-NoProfile"),
            OsString::from("-NonInteractive"),
            OsString::from("-Command"),
            OsString::from(script),
        ];
        let mut tool = start_tool(
            &powershell,
            &arguments,
            &system_environment(),
            folder.path(),
            Restraint::NONE,
        )
        .unwrap();
        let mut stdout = tool.take_stdout().unwrap();
        let mut line = Vec::new();
        let mut byte = [0u8; 1];
        while tokio::io::AsyncReadExt::read(&mut stdout, &mut byte)
            .await
            .unwrap()
            == 1
        {
            if byte[0] == b'\n' {
                break;
            }
            line.push(byte[0]);
        }
        let second: u32 = String::from_utf8_lossy(&line).trim().parse().unwrap();
        assert!(is_running(second), "the second process was started");
        drop(tool);
        // The job is closed with the tool: the system ends the tree. A moment is allowed.
        let mut gone = false;
        for _ in 0..50 {
            if !is_running(second) {
                gone = true;
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
        assert!(gone, "the second process ended with the job");
    }

    /// Windows (Phase 9, Decision B): under a hard cap, a tool that burns processor time gets
    /// no more than the cap's share of the machine. The tool is PowerShell with a busy thread
    /// on every logical processor for two seconds (a class compiled in the script, so that the
    /// work can take the whole machine, which one thread never could on a machine of more than
    /// four processors); its processor time is read from its process while it runs and held
    /// to the cap with a margin. The cap of the test is a tenth of the machine, below the
    /// share one processor is of any machine of up to ten, so that the check can fail: the
    /// same tool is run once more under no cap, and must use more than the cap allows (the
    /// audit of 9B found the test vacuous with one thread under a cap of a quarter). Both are
    /// measured over the burn alone, between the script's words `burn` and `done` on its
    /// standard output: the compiling of the class (`csc.exe`, seconds on a slow machine) and
    /// the start of PowerShell are outside the measure, so that a slow compile cannot stretch
    /// the elapsed time and with it what the cap allows (the audit of 9C, M-d).
    #[cfg(windows)]
    #[tokio::test]
    async fn a_tool_under_a_cap_uses_no_more_than_the_caps_share_of_the_machine() {
        let folder = test_support::scratch_dir();
        let script = folder.path().join("burn.ps1");
        std::fs::write(&script, BURN_SCRIPT).unwrap();
        let cores = std::thread::available_parallelism().map_or(1, |cores| cores.get() as u32);
        let capped = busy_on_every_processor(folder.path(), &script, Restraint::capped(10)).await;
        let free = busy_on_every_processor(folder.path(), &script, Restraint::NONE).await;
        // The cap: a tenth of the machine over the burn, with a margin of a half for the
        // system's way of holding a job to its rate (over this machine's sixteen processors
        // the burn under the cap read 4.4 s of 2.0 s, a seventh of the machine for a tenth
        // asked: the rate is held over intervals, and the processor time is sampled) and a
        // little for the words said around it. A free run uses the whole machine, many times
        // this, on two processors as on sixteen.
        let allowed = |burn: &Burn| {
            burn.elapsed.mul_f64(0.10 * f64::from(cores) * 1.5) + std::time::Duration::from_millis(400)
        };
        // The measurements, for the record of a run (`--nocapture`).
        println!(
            "the burn on {cores} cores: capped {:?} of {:?} (allowed {:?}); free {:?} of {:?} (allowed {:?})",
            capped.used,
            capped.elapsed,
            allowed(&capped),
            free.used,
            free.elapsed,
            allowed(&free)
        );
        assert!(
            capped.used <= allowed(&capped),
            "capped: used {:?} of {:?} on {cores} cores, allowed {:?}",
            capped.used,
            capped.elapsed,
            allowed(&capped)
        );
        assert!(
            capped.used >= std::time::Duration::from_millis(50),
            "the loops ran under the cap: {:?}",
            capped.used
        );
        assert!(
            capped.elapsed >= std::time::Duration::from_millis(1_900),
            "the burn is two seconds of the clock: {:?}",
            capped.elapsed
        );
        assert!(
            free.used > allowed(&free),
            "without the cap the same tool used {:?} of {:?} on {cores} cores, which is within what the cap allows ({:?}): the check could not fail",
            free.used,
            free.elapsed,
            allowed(&free)
        );
    }

    /// A busy thread on every logical processor for two seconds, as a class the script
    /// compiles (a script block of PowerShell runs on no thread but a runspace's), the word
    /// `burn` said and flushed just before and `done` just after, so that the test measures
    /// the burn alone.
    #[cfg(windows)]
    const BURN_SCRIPT: &str = r#"$ErrorActionPreference = 'Stop'
Add-Type -TypeDefinition @"
using System.Collections.Generic;
using System.Diagnostics;
using System.Threading;
public static class Burn {
    public static void Run(int count, int milliseconds) {
        List<Thread> threads = new List<Thread>();
        for (int i = 0; i < count; i++) {
            Thread thread = new Thread(() => {
                Stopwatch watch = Stopwatch.StartNew();
                long x = 0;
                while (watch.ElapsedMilliseconds < milliseconds) { x++; }
            });
            thread.Start();
            threads.Add(thread);
        }
        foreach (Thread thread in threads) { thread.Join(); }
    }
}
"@
[Console]::Out.WriteLine('burn')
[Console]::Out.Flush()
[Burn]::Run([System.Environment]::ProcessorCount, 2000)
[Console]::Out.WriteLine('done')
[Console]::Out.Flush()
"#;

    /// What a run of the burn measured: the processor time the tool's process used between
    /// its words `burn` and `done`, and the time of the clock between them.
    #[cfg(windows)]
    struct Burn {
        used: std::time::Duration,
        elapsed: std::time::Duration,
    }

    /// Starts PowerShell on `script`, under `restraint`, and measures its burn: the processor
    /// time its process used and the time it took between the script's `burn` and `done`.
    #[cfg(windows)]
    async fn busy_on_every_processor(folder: &Path, script: &Path, restraint: Restraint) -> Burn {
        use tokio::io::AsyncBufReadExt;
        let powershell = powershell_of_the_system();
        let arguments = [
            OsString::from("-NoProfile"),
            OsString::from("-NonInteractive"),
            OsString::from("-ExecutionPolicy"),
            OsString::from("Bypass"),
            OsString::from("-File"),
            script.as_os_str().to_owned(),
        ];
        // The class is compiled in a temporary folder: the script's own, in the scratch folder.
        let mut environment = system_environment();
        for name in ["TEMP", "TMP"] {
            environment.push((OsString::from(name), folder.as_os_str().to_owned()));
        }
        let mut tool = start_tool(&powershell, &arguments, &environment, folder, restraint).unwrap();
        let mut lines = tokio::io::BufReader::new(tool.take_stdout().unwrap()).lines();
        // Read while the tool is held: once it is waited for, there is nothing to read. The
        // reading of the processor time is taken at each of the two words.
        let mut at_burn: Option<(std::time::Duration, std::time::Instant)> = None;
        let mut at_done: Option<(std::time::Duration, std::time::Instant)> = None;
        let began = std::time::Instant::now();
        loop {
            let line = tokio::time::timeout(std::time::Duration::from_secs(120), lines.next_line())
                .await
                .expect("the script says its words within two minutes")
                .unwrap();
            let Some(line) = line else {
                break;
            };
            match line.trim() {
                "burn" => at_burn = Some((tool.processor_time().unwrap(), std::time::Instant::now())),
                "done" => at_done = Some((tool.processor_time().unwrap(), std::time::Instant::now())),
                _ => {}
            }
        }
        let code = tool.wait().await.unwrap();
        assert_eq!(code, Some(0), "{restraint:?} after {:?}", began.elapsed());
        let (used_at_burn, burn_began) = at_burn.expect("the script said `burn`");
        let (used_at_done, burn_ended) = at_done.expect("the script said `done`");
        Burn {
            used: used_at_done.saturating_sub(used_at_burn),
            elapsed: burn_ended.saturating_duration_since(burn_began),
        }
    }

    #[cfg(windows)]
    fn powershell_of_the_system() -> PathBuf {
        PathBuf::from(std::env::var_os("SYSTEMROOT").unwrap())
            .join("System32")
            .join("WindowsPowerShell")
            .join("v1.0")
            .join("powershell.exe")
    }

    #[cfg(windows)]
    fn system_environment() -> Vec<(OsString, OsString)> {
        vec![(
            OsString::from("SYSTEMROOT"),
            std::env::var_os("SYSTEMROOT").unwrap_or_default(),
        )]
    }

    /// Whether a process of that number is running, by the system's own list (a test alone
    /// starts a program by its name).
    #[cfg(windows)]
    fn is_running(id: u32) -> bool {
        let output = Command::new("tasklist.exe")
            .args(["/FI", &format!("PID eq {id}"), "/NH", "/FO", "CSV"])
            .stdin(Stdio::null())
            .output()
            .unwrap();
        String::from_utf8_lossy(&output.stdout).contains(&format!("\"{id}\""))
    }
}
