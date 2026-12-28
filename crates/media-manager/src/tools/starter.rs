//! How a tool is started: behind a trait, so that the wrapper is tested with a starter of the
//! tests' own and the product's starter asks `platform-services` (docs/architecture.md,
//! section 4, rule 9), the one crate that starts a program.

use std::ffi::OsString;
use std::future::Future;
use std::io;
use std::path::Path;
use std::pin::Pin;

use tokio::io::AsyncRead;

pub use platform_services::processes::{Reach, Restraint, ends_found_by_asking};
pub use platform_services::sandbox::floor_of_this_system;

/// A pipe of a started tool, read by the wrapper.
pub type Output = Box<dyn AsyncRead + Send + Unpin>;

/// A tool that was started: its outputs, taken once each, and its end.
pub trait Started: Send {
    /// The standard output, once.
    fn take_stdout(&mut self) -> Option<Output>;
    /// The standard error, once.
    fn take_stderr(&mut self) -> Option<Output>;
    /// Waits for the tool to end by itself: its exit code, where the system says one.
    fn wait(&mut self) -> Pin<Box<dyn Future<Output = io::Result<Option<i32>>> + Send + '_>>;
    /// Ends the tool by force and waits until the system has let go of it.
    fn end(&mut self) -> Pin<Box<dyn Future<Output = ()> + Send + '_>>;
}

/// Starts a tool: `program` by its absolute path, `arguments` as given, `environment` as its
/// whole environment, in `working_folder`, held back as `restraint` says (Phase 9, Decision B:
/// the cap of the mode on the tool's processor time, where there is one), and held to `reach`
/// by the floor of the system's sandbox (Phase 11, subphase 11C, Decision E: the folders it
/// may write, and whether it may reach the network).
pub trait Starter: Send + Sync {
    /// # Errors
    ///
    /// What the system says when it cannot start the program; `InvalidInput` for a path that
    /// is not absolute.
    fn start(
        &self,
        program: &Path,
        arguments: &[OsString],
        environment: &[(OsString, OsString)],
        working_folder: &Path,
        restraint: Restraint,
        reach: &Reach,
    ) -> io::Result<Box<dyn Started>>;
}

/// The product's starter: `platform_services::processes::start_tool`.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemStarter;

impl Starter for SystemStarter {
    fn start(
        &self,
        program: &Path,
        arguments: &[OsString],
        environment: &[(OsString, OsString)],
        working_folder: &Path,
        restraint: Restraint,
        reach: &Reach,
    ) -> io::Result<Box<dyn Started>> {
        let tool = platform_services::processes::start_tool(
            program,
            arguments,
            environment,
            working_folder,
            restraint,
            reach,
        )?;
        Ok(Box::new(SystemTool { tool }))
    }
}

struct SystemTool {
    tool: platform_services::processes::Tool,
}

impl Started for SystemTool {
    fn take_stdout(&mut self) -> Option<Output> {
        self.tool.take_stdout().map(|stdout| Box::new(stdout) as Output)
    }

    fn take_stderr(&mut self) -> Option<Output> {
        self.tool.take_stderr().map(|stderr| Box::new(stderr) as Output)
    }

    fn wait(&mut self) -> Pin<Box<dyn Future<Output = io::Result<Option<i32>>> + Send + '_>> {
        Box::pin(self.tool.wait())
    }

    fn end(&mut self) -> Pin<Box<dyn Future<Output = ()> + Send + '_>> {
        Box::pin(self.tool.end())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The product's starter refuses what `platform-services` refuses: a program that is not
    /// an absolute path.
    #[test]
    fn the_system_starter_starts_by_an_absolute_path_alone() {
        let folder = test_support::scratch_dir();
        let refused = SystemStarter.start(
            Path::new("yt-dlp.exe"),
            &[],
            &[],
            folder.path(),
            Restraint::NONE,
            &Reach::NOWHERE,
        );
        assert_eq!(
            refused.err().map(|error| error.kind()),
            Some(io::ErrorKind::InvalidInput)
        );
    }
}
