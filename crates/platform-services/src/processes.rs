//! Starting a program of the product beside the one that runs: the engine process, which the
//! desktop program starts when no engine answers at the endpoint (docs/phase-7-plan.md,
//! section 4.3; docs/roadmap.md, D117).
//!
//! Only this crate and the media crates may start another program (docs/architecture.md,
//! section 4, rule 9), and this is the one file of the crate that does. What is started is a
//! program of the product's own, found beside the executable of the program that starts it
//! and nowhere else: no name is looked up on a path, and nothing the user typed is run. The
//! process is detached from the console and the standard streams of its starter, has the
//! environment of its starter, which is the user's own session, and the arguments it is
//! given and nothing else.
#![allow(clippy::disallowed_types)]

use std::ffi::OsStr;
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
}
