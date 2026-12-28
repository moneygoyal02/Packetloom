//! A delegated transfer (Phase 8, subphase 8E; docs/phase-8-plan.md, section 4.8): the run of
//! yt-dlp that fetches one format of one address into a file of the program's naming, and how
//! it is followed while it runs. The tool prints its progress on its standard output in the
//! fixed template of numbers ([`Progress`]); each line is handed to whoever follows the run as
//! it arrives, and nothing of the standard output is kept but the lines that are no progress,
//! under the cap of a transfer. The run can be ended on command at any moment, which is how a
//! pause, a stop, another speed limit and the engine's own end reach the tool: the process is
//! ended by force and waited for, and what it had written stays on the disk for `--continue`
//! to take up, or is removed by whoever ended it ([`leftovers_of`]).
//!
//! A transfer has no overall limit; a stall of [`Limits::TRANSFER`] without a byte on the
//! standard output ends it, as it ends a probe.

use std::future::Future;
use std::path::{Path, PathBuf};
use std::task::Poll;

use ipc_protocol::{JsRuntime, Tool};
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::time::{Instant, timeout};

use crate::tools::output::{OutputEnd, Progress, read_tail};
use crate::tools::run::STDERR_TAIL;
use crate::tools::{Argument, Limits, Run, RunError, Starter};

/// What a delegated transfer is given of its download: where its file goes, what format it
/// is of, whether a file that was begun is taken up, and how fast at most.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransferOrder {
    /// The address of the page, which passed the engine's address rules.
    pub address: String,
    /// The format, by the source's name, or a selector of the tool's own (`best`,
    /// `bestaudio`): never a dash first (`ipc_protocol::format_id`).
    pub format: String,
    /// Where the file goes: an absolute path under the download's folder. The tool writes
    /// `<output>.part` beside it while it works, and names the file so when it is whole.
    pub output: PathBuf,
    /// Take up the part file that is there (a resume), rather than beginning anew.
    pub resume: bool,
    /// The most bytes a second, where a limit is in force for the download: the smallest of
    /// its own, its queue's and the whole's.
    pub limit: Option<u64>,
    /// The runtime yt-dlp solves a source's challenges with, where one is found.
    pub runtime: Option<(JsRuntime, PathBuf)>,
    /// The proxy of the settings, without a sign-in, where one is in force for the address.
    pub proxy: Option<String>,
}

/// The run of a delegated transfer by the yt-dlp at `program`, with its environment built
/// from `tools_folder`, in the folder of the download: the format, the output, whether to go
/// on with the part file, the limit, the runtime and the proxy where there are any, progress
/// in the fixed template, and the address last.
pub fn transfer_run(program: &Path, tools_folder: &Path, order: &TransferOrder) -> Run {
    let working_folder = order
        .output
        .parent()
        .map_or_else(|| tools_folder.to_path_buf(), Path::to_path_buf);
    let mut run = Run::new(
        Tool::YtDlp,
        program.to_path_buf(),
        working_folder,
        tools_folder.to_path_buf(),
    )
    .with(Argument::NoPlaylist)
    .with(Argument::Format(order.format.clone()))
    .with(Argument::Output(order.output.clone()))
    .with(if order.resume {
        Argument::Continue
    } else {
        Argument::NoContinue
    });
    if let Some(limit) = order.limit {
        run = run.with(Argument::LimitRate(limit));
    }
    if let Some((runtime, path)) = order.runtime.clone() {
        run = run.with(Argument::JsRuntime { runtime, path });
    }
    if let Some(proxy) = order.proxy.clone() {
        run = run.with(Argument::Proxy(proxy));
    }
    run.with(Argument::Progress)
        .for_address(&order.address)
        .within(Limits::TRANSFER)
}

/// How a transfer's run came to its end.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransferEnd {
    /// The tool ended by itself: its exit code, where the system says one, and the last part
    /// of its standard error, addresses and names of files left out.
    Ended { code: Option<i32>, stderr_tail: String },
    /// The tool was ended on command, by force, and waited for.
    Told,
}

/// Runs a transfer to its end: starts the tool through `starter`, hands every progress line to
/// `on_progress` as it arrives, and ends the tool by force when `until` completes, which is
/// how a pause, a stop or another limit reaches it. Lines of the standard output that are no
/// progress are kept under the run's cap; the standard error's tail is kept as for a probe.
///
/// # Errors
///
/// [`RunError`]: the tool could not be started, or a limit was passed (a stall without a
/// byte, the cap on what is kept).
pub async fn transfer<F>(
    starter: &dyn Starter,
    run: &Run,
    mut on_progress: impl FnMut(Progress),
    until: F,
) -> Result<TransferEnd, RunError>
where
    F: Future<Output = ()>,
{
    followed(
        starter,
        run,
        |line| take_progress(line, &mut on_progress),
        || false,
        until,
    )
    .await
}

/// Runs a tool to its end while its standard output is followed line by line (a transfer of
/// yt-dlp, a job of FFmpeg; Phase 9, subphase 9B): starts the tool through `starter`, hands
/// every line to `take`, which says whether it was a line of progress (kept nowhere) or
/// something else (counted against the run's cap), and ends the tool by force when `until`
/// completes. A stall of the standard output of the run's limit ends the tool unless
/// `still_working` says, at that moment, that the tool is at work all the same (a job that is
/// writing its output in silence, docs/phase-9-plan.md, section 4.12): the wait begins anew.
///
/// # Errors
///
/// [`RunError`]: the tool could not be started, or a limit was passed.
pub async fn followed<F>(
    starter: &dyn Starter,
    run: &Run,
    mut take: impl FnMut(&[u8]) -> bool,
    mut still_working: impl FnMut() -> bool,
    until: F,
) -> Result<TransferEnd, RunError>
where
    F: Future<Output = ()>,
{
    let arguments = run.render();
    let environment = run.environment();
    let mut started = starter
        .start(
            &run.program,
            &arguments,
            &environment,
            &run.working_folder,
            run.restraint,
            &run.reach(),
        )
        .map_err(RunError::of_a_start)?;
    let stdout = started.take_stdout();
    let stderr = started.take_stderr();
    let mut reading_stdout = Box::pin(async {
        match stdout {
            Some(reader) => read_lines(reader, run.limits, &mut take, &mut still_working).await,
            None => Ok(()),
        }
    });
    let mut reading_stderr = Box::pin(async {
        match stderr {
            Some(reader) => read_tail(reader, STDERR_TAIL).await,
            None => String::new(),
        }
    });
    let mut until = Box::pin(until);
    // The standard output decides, as in a probe, and the tail is collected after; the word
    // to end is heard between any two reads.
    let mut stderr_tail: Option<String> = None;
    let mut told = false;
    let stdout = std::future::poll_fn(|context| {
        if stderr_tail.is_none()
            && let Poll::Ready(tail) = reading_stderr.as_mut().poll(context)
        {
            stderr_tail = Some(tail);
        }
        if !told && until.as_mut().poll(context).is_ready() {
            told = true;
            return Poll::Ready(Err(OutputEnd::Io(std::io::Error::other("told to end"))));
        }
        reading_stdout.as_mut().poll(context)
    })
    .await;
    if told {
        started.end().await;
        if stderr_tail.is_none() {
            let _ = reading_stderr.await;
        }
        return Ok(TransferEnd::Told);
    }
    match stdout {
        Ok(()) => {
            let code = started.wait().await.map_err(RunError::Output)?;
            let stderr_tail = match stderr_tail {
                Some(tail) => tail,
                None => reading_stderr.await,
            };
            Ok(TransferEnd::Ended { code, stderr_tail })
        }
        Err(end) => {
            started.end().await;
            if stderr_tail.is_none() {
                let _ = reading_stderr.await;
            }
            Err(match end {
                OutputEnd::TooLarge => RunError::OutputTooLarge {
                    limit: run.limits.output,
                },
                OutputEnd::Stalled => RunError::Stalled(run.limits.stall),
                OutputEnd::TimedOut => RunError::TimedOut(run.limits.overall.unwrap_or_default()),
                OutputEnd::Io(error) => RunError::Output(error),
            })
        }
    }
}

/// The longest line of the standard output that is read as one: a line of progress is some
/// sixty bytes; one beyond this is dropped unread, since nothing the program reads is that long.
const LONGEST_LINE: usize = 4 * 1024;

/// Reads `reader` line by line under the stall limit of `limits`: each line goes to `take`,
/// which says whether it was progress (kept nowhere, since it comes for as long as a run
/// takes) or something else, which counts against the cap, so that a tool that prints a great
/// deal is ended. A stall is told to `still_working` first: where the tool is at work all the
/// same, the wait begins anew.
async fn read_lines<R>(
    mut reader: R,
    limits: Limits,
    take: &mut impl FnMut(&[u8]) -> bool,
    still_working: &mut impl FnMut() -> bool,
) -> Result<(), OutputEnd>
where
    R: AsyncRead + Unpin,
{
    let deadline = limits.overall.map(|overall| Instant::now() + overall);
    let mut kept: usize = 0;
    let mut pending: Vec<u8> = Vec::new();
    let mut chunk = vec![0u8; 16 * 1024];
    loop {
        let mut patience = limits.stall;
        let mut the_deadline_is_nearer = false;
        if let Some(deadline) = deadline {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(OutputEnd::TimedOut);
            }
            if left < patience {
                patience = left;
                the_deadline_is_nearer = true;
            }
        }
        match timeout(patience, reader.read(&mut chunk)).await {
            Ok(Ok(0)) => {
                if !pending.is_empty() {
                    take_line(&pending, &mut kept, take);
                }
                return Ok(());
            }
            Ok(Ok(read)) => {
                pending.extend_from_slice(&chunk[..read]);
                while let Some(end) = pending.iter().position(|byte| *byte == b'\n') {
                    let line: Vec<u8> = pending.drain(..=end).collect();
                    take_line(&line, &mut kept, take);
                }
                if pending.len() > LONGEST_LINE {
                    // No line of the tool's is this long: what is pending is no progress, and
                    // counts as kept text.
                    kept = kept.saturating_add(pending.len());
                    pending.clear();
                }
                if kept > limits.output {
                    return Err(OutputEnd::TooLarge);
                }
            }
            Ok(Err(error)) => return Err(OutputEnd::Io(error)),
            Err(_) if the_deadline_is_nearer => return Err(OutputEnd::TimedOut),
            Err(_) if still_working() => {}
            Err(_) => return Err(OutputEnd::Stalled),
        }
    }
}

/// One line as the tool printed it: to `take`, and counted where it says the line was no
/// progress.
fn take_line(line: &[u8], kept: &mut usize, take: &mut impl FnMut(&[u8]) -> bool) {
    if !take(line) {
        *kept = kept.saturating_add(line.len());
    }
}

/// A line of yt-dlp's progress template to whoever follows the transfer; anything else is no
/// progress.
fn take_progress(line: &[u8], on_progress: &mut impl FnMut(Progress)) -> bool {
    let text = String::from_utf8_lossy(line);
    match Progress::parse(&text) {
        Some(progress) => {
            on_progress(progress);
            true
        }
        None => false,
    }
}

/// The files the tool leaves beside `output` while it works, those that are there: the part
/// file `<output>.part`, its control file `<output>.ytdl`, and the fragments of a stream
/// `<output>.part-Frag<n>` with their own part files. Whoever stops or removes the download
/// removes them; a pause keeps them for `--continue`.
pub fn leftovers_of(output: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for suffix in [".part", ".ytdl"] {
        let path = with_suffix(output, suffix);
        if path.exists() {
            found.push(path);
        }
    }
    let (Some(folder), Some(name)) = (output.parent(), output.file_name().and_then(|name| name.to_str()))
    else {
        return found;
    };
    let fragment_prefix = format!("{name}.part-Frag");
    if let Ok(entries) = std::fs::read_dir(folder) {
        for entry in entries.flatten() {
            let entry_name = entry.file_name();
            if entry_name
                .to_str()
                .is_some_and(|entry_name| entry_name.starts_with(&fragment_prefix))
            {
                found.push(entry.path());
            }
        }
    }
    found
}

/// `path` with `suffix` added to its file name: `clip.mp4` and `.part` make `clip.mp4.part`.
pub fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path
        .file_name()
        .map(|name| name.to_os_string())
        .unwrap_or_default();
    name.push(suffix);
    path.with_file_name(name)
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;
    use std::io;
    use std::pin::Pin;
    use std::sync::{Arc, Mutex};

    use tokio::io::{AsyncWriteExt, duplex};

    use crate::tools::Started;

    use super::*;

    fn an_order(output: PathBuf) -> TransferOrder {
        TransferOrder {
            address: "https://media.example/watch?v=1".to_owned(),
            format: "137".to_owned(),
            output,
            resume: true,
            limit: Some(512 * 1024),
            runtime: Some((JsRuntime::Deno, PathBuf::from("/tools/deno/2.9.10/deno"))),
            proxy: Some("http://proxy.example:3128".to_owned()),
        }
    }

    fn texts(rendered: &[OsString]) -> Vec<String> {
        rendered
            .iter()
            .map(|argument| argument.to_string_lossy().into_owned())
            .collect()
    }

    /// The run of a transfer: the format, the output as a template with its `%` doubled, the
    /// resume, the limit, the runtime, the proxy, the progress template, and the address last;
    /// a first start says `--no-continue` and no limit where none is in force.
    #[test]
    fn the_run_of_a_transfer_renders_its_order_with_the_address_last() {
        let output = PathBuf::from("/downloads/100% done.mp4");
        let run = transfer_run(
            Path::new("/tools/yt-dlp/2026.12.12/yt-dlp.exe"),
            Path::new("/tools"),
            &an_order(output.clone()),
        );
        assert_eq!(run.working_folder, PathBuf::from("/downloads"));
        assert_eq!(run.limits, Limits::TRANSFER);
        let rendered = texts(&run.render());
        let position = |flag: &str| rendered.iter().position(|argument| argument == flag).unwrap();
        assert_eq!(rendered[position("-f") + 1], "137");
        assert_eq!(rendered[position("-o") + 1], "/downloads/100%% done.mp4");
        assert!(rendered.contains(&"--continue".to_owned()));
        assert!(!rendered.contains(&"--no-continue".to_owned()));
        assert_eq!(rendered[position("--limit-rate") + 1], "524288");
        assert_eq!(rendered[position("--proxy") + 1], "http://proxy.example:3128");
        assert!(rendered.contains(&"--no-playlist".to_owned()));
        assert!(rendered.contains(&"--progress-template".to_owned()));
        let last_two = &rendered[rendered.len() - 2..];
        assert_eq!(last_two, ["--", "https://media.example/watch?v=1"]);

        let mut first = an_order(output);
        first.resume = false;
        first.limit = None;
        first.runtime = None;
        first.proxy = None;
        let rendered = texts(&transfer_run(Path::new("/t/yt-dlp.exe"), Path::new("/t"), &first).render());
        assert!(rendered.contains(&"--no-continue".to_owned()));
        assert!(!rendered.contains(&"--continue".to_owned()));
        assert!(!rendered.contains(&"--limit-rate".to_owned()));
        assert!(!rendered.contains(&"--proxy".to_owned()));
        assert!(!rendered.contains(&"--js-runtimes".to_owned()));
    }

    /// A tool of the test's own: what it prints on each pipe, written into the pipes before it
    /// is started; when it ends by itself; and whether it was ended by force, which closes its
    /// pipes as the system closes those of a process that was ended.
    struct Scripted {
        stdout: Option<Box<dyn AsyncRead + Send + Unpin>>,
        stderr: Option<Box<dyn AsyncRead + Send + Unpin>>,
        code: Option<i32>,
        /// The writing ends of the pipes, held open until the tool ends or is ended.
        writers: Arc<Mutex<Vec<tokio::io::DuplexStream>>>,
        ended: Arc<Mutex<bool>>,
    }

    impl Started for Scripted {
        fn take_stdout(&mut self) -> Option<Box<dyn AsyncRead + Send + Unpin>> {
            self.stdout.take()
        }

        fn take_stderr(&mut self) -> Option<Box<dyn AsyncRead + Send + Unpin>> {
            self.stderr.take()
        }

        fn wait(&mut self) -> Pin<Box<dyn Future<Output = io::Result<Option<i32>>> + Send + '_>> {
            let code = self.code;
            Box::pin(async move { Ok(code) })
        }

        fn end(&mut self) -> Pin<Box<dyn Future<Output = ()> + Send + '_>> {
            let ended = Arc::clone(&self.ended);
            let writers = Arc::clone(&self.writers);
            Box::pin(async move {
                *ended.lock().unwrap() = true;
                writers.lock().unwrap().clear();
            })
        }
    }

    struct ScriptedStarter {
        make: Mutex<Option<Scripted>>,
    }

    impl Starter for ScriptedStarter {
        fn start(
            &self,
            _program: &Path,
            _arguments: &[OsString],
            _environment: &[(OsString, OsString)],
            _working_folder: &Path,
            _restraint: crate::tools::Restraint,
            _reach: &crate::tools::Reach,
        ) -> io::Result<Box<dyn Started>> {
            let scripted = self.make.lock().unwrap().take().expect("one start");
            Ok(Box::new(scripted))
        }
    }

    /// A scripted tool with `stdout` and `stderr` written into its pipes already, which stay
    /// open until it is ended, unless `ends_by_itself`, in which case they close as a tool's do
    /// when it ends with `code`.
    async fn scripted(
        stdout: &[u8],
        stderr: &[u8],
        code: Option<i32>,
        ends_by_itself: bool,
    ) -> (ScriptedStarter, Arc<Mutex<bool>>) {
        let (mut out_writer, out_reader) = duplex(256 * 1024);
        let (mut err_writer, err_reader) = duplex(64 * 1024);
        out_writer.write_all(stdout).await.unwrap();
        err_writer.write_all(stderr).await.unwrap();
        let writers = if ends_by_itself {
            Vec::new()
        } else {
            vec![out_writer, err_writer]
        };
        let ended = Arc::new(Mutex::new(false));
        let starter = ScriptedStarter {
            make: Mutex::new(Some(Scripted {
                stdout: Some(Box::new(out_reader)),
                stderr: Some(Box::new(err_reader)),
                code,
                writers: Arc::new(Mutex::new(writers)),
                ended: Arc::clone(&ended),
            })),
        };
        (starter, ended)
    }

    fn a_run() -> Run {
        let mut order = an_order(PathBuf::from("/downloads/clip.mp4"));
        order.limit = None;
        transfer_run(Path::new("/t/yt-dlp.exe"), Path::new("/t"), &order)
    }

    /// The progress lines reach whoever follows, as they arrive, and the lines of the tool's
    /// own do not; the tool's end is reported with its code and its tail, redacted.
    #[tokio::test]
    async fn progress_is_handed_on_as_it_arrives_and_the_end_says_the_code_and_the_tail() {
        let (starter, ended) = scripted(
            b"[info] clip: Downloading 1 format(s): 137\nPL 1024 NA NA NA NA\n\
              PL 301024 1048576 NA 2160446.3259557346 0\nPL 1048576 1048576 NA 76312578.2 NA\n",
            b"WARNING: [generic] https://media.example/watch?v=1: nothing to worry about\n",
            Some(0),
            true,
        )
        .await;
        let seen = Arc::new(Mutex::new(Vec::new()));
        let seen_by_progress = Arc::clone(&seen);
        let end = transfer(
            &starter,
            &a_run(),
            move |progress| seen_by_progress.lock().unwrap().push(progress),
            std::future::pending(),
        )
        .await
        .unwrap();
        let TransferEnd::Ended { code, stderr_tail } = end else {
            panic!("{end:?}");
        };
        assert_eq!(code, Some(0));
        assert!(stderr_tail.contains("<address>"), "{stderr_tail}");
        assert!(!stderr_tail.contains("media.example"), "{stderr_tail}");
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 3);
        assert_eq!(seen[0].downloaded, Some(1024));
        assert_eq!(seen[1].total, Some(1_048_576));
        assert_eq!(seen[1].speed, Some(2_160_446));
        assert_eq!(seen[2].downloaded, Some(1_048_576));
        assert!(!*ended.lock().unwrap());
    }

    /// Told to end while the tool runs, the run ends the tool by force and says it was told;
    /// the tool's own code is not waited for.
    #[tokio::test]
    async fn a_transfer_told_to_end_ends_the_tool_and_says_so() {
        let (starter, ended) = scripted(b"PL 10 100 NA 5 18\n", b"", Some(0), false).await;
        let (tell, told) = tokio::sync::oneshot::channel::<()>();
        let seen = Arc::new(Mutex::new(0usize));
        let seen_by_progress = Arc::clone(&seen);
        let running = tokio::spawn(async move {
            transfer(
                &starter,
                &a_run(),
                move |_| *seen_by_progress.lock().unwrap() += 1,
                async move {
                    let _ = told.await;
                },
            )
            .await
        });
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        assert!(!running.is_finished());
        tell.send(()).unwrap();
        let end = running.await.unwrap().unwrap();
        assert_eq!(end, TransferEnd::Told);
        assert!(*ended.lock().unwrap());
        assert_eq!(*seen.lock().unwrap(), 1);
    }

    /// A tool that prints no progress for the stall limit is ended; progress lines cost nothing
    /// against the cap, and lines of the tool's own do.
    #[tokio::test]
    async fn a_stall_ends_the_transfer_and_only_what_is_no_progress_counts_against_the_cap() {
        // Forty lines of progress, well over the cap if they were kept, then silence.
        let mut lines = Vec::new();
        for index in 0..40u64 {
            lines.extend_from_slice(format!("PL {} 4000 NA 100.5 {}\n", index * 100, 40 - index).as_bytes());
        }
        let (starter, ended) = scripted(&lines, b"", Some(0), false).await;
        let mut run = a_run();
        run.limits = Limits {
            stall: std::time::Duration::from_millis(200),
            overall: None,
            output: 2_000,
        };
        let count = Arc::new(Mutex::new(0usize));
        let count_by_progress = Arc::clone(&count);
        let stalled = transfer(
            &starter,
            &run,
            move |_| *count_by_progress.lock().unwrap() += 1,
            std::future::pending(),
        )
        .await;
        assert!(matches!(stalled, Err(RunError::Stalled(_))), "{stalled:?}");
        assert_eq!(*count.lock().unwrap(), 40);
        assert!(*ended.lock().unwrap());

        // The tool's own lines count: more than the cap ends the run as too large.
        let mut chatter = Vec::new();
        for _ in 0..50 {
            chatter.extend_from_slice(&[b'x'; 100]);
            chatter.push(b'\n');
        }
        let (starter, ended) = scripted(&chatter, b"", Some(0), true).await;
        let too_large = transfer(&starter, &run, |_| {}, std::future::pending()).await;
        assert!(
            matches!(too_large, Err(RunError::OutputTooLarge { limit: 2_000 })),
            "{too_large:?}"
        );
        assert!(*ended.lock().unwrap());
    }

    /// The leftovers of a transfer are the part file, the control file and the fragments
    /// beside the output, those that are there, and nothing else in the folder.
    #[test]
    fn the_leftovers_of_a_transfer_are_the_tools_files_beside_the_output_and_nothing_else() {
        let folder = test_support::scratch_dir();
        let output = folder.path().join("clip.mp4");
        assert!(leftovers_of(&output).is_empty());
        for name in [
            "clip.mp4.part",
            "clip.mp4.ytdl",
            "clip.mp4.part-Frag1",
            "clip.mp4.part-Frag2.part",
            "clip.mp4",
            "other.mp4.part",
            "clip.mp4.txt",
        ] {
            std::fs::write(folder.path().join(name), b"x").unwrap();
        }
        let mut found: Vec<String> = leftovers_of(&output)
            .iter()
            .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        found.sort();
        assert_eq!(
            found,
            [
                "clip.mp4.part",
                "clip.mp4.part-Frag1",
                "clip.mp4.part-Frag2.part",
                "clip.mp4.ytdl"
            ]
        );
        assert_eq!(
            with_suffix(Path::new("/a/b/clip.mp4"), ".part"),
            PathBuf::from("/a/b/clip.mp4.part")
        );
    }
}
