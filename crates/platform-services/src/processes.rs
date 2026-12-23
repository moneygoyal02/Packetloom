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
#[derive(Debug)]
pub struct Tool {
    child: tokio::process::Child,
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
    /// # Errors
    ///
    /// If the system cannot be asked about the process.
    pub async fn wait(&mut self) -> io::Result<Option<i32>> {
        Ok(self.child.wait().await?.code())
    }

    /// Ends the tool by force and waits until the system has let go of it: on a cancel, on a
    /// pause, on a stall, and when the engine exits. A tool that has ended already is waited
    /// for all the same.
    pub async fn end(&mut self) {
        let _ = self.child.start_kill();
        let _ = self.child.wait().await;
    }
}

/// Starts a tool of the media manager: `program` by its absolute path, with `arguments` as
/// they are given, in `working_folder`, with `environment` as its whole environment and nothing
/// of this process's, no window on Windows, its standard input closed and its outputs piped to
/// the caller. The process is not detached from this one's group: it is this process's child,
/// ended by it.
///
/// # Errors
///
/// `InvalidInput` for a program that is not an absolute path, or a working folder that is
/// not; otherwise what the system says when it cannot start the program.
#[cfg(feature = "tools")]
pub fn start_tool(
    program: &Path,
    arguments: &[OsString],
    environment: &[(OsString, OsString)],
    working_folder: &Path,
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

/// Windows: no console window for the tool, which is a console program.
#[cfg(all(feature = "tools", windows))]
fn no_window(command: &mut tokio::process::Command) {
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    command.creation_flags(CREATE_NO_WINDOW);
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
        let relative = start_tool(Path::new("yt-dlp.exe"), &[], &[], folder.path());
        assert_eq!(relative.unwrap_err().kind(), io::ErrorKind::InvalidInput);
        let own = std::env::current_exe().unwrap();
        let relative_folder = start_tool(&own, &[], &[], Path::new("tools"));
        assert_eq!(relative_folder.unwrap_err().kind(), io::ErrorKind::InvalidInput);
        let missing = start_tool(&folder.path().join("no-such-tool.exe"), &[], &[], folder.path());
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
        let mut tool = start_tool(&own, &arguments, &environment, folder.path()).unwrap();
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
}
