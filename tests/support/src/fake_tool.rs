//! A stand-in for the tools of the media manager (Phase 8, subphase 8C; docs/phase-8-plan.md,
//! section 7): a test program that, copied under a tool's name (`yt-dlp.exe`, `deno.exe`,
//! `node.exe`, `qjs.exe`, `ffmpeg.exe`, `ffprobe.exe`; with or without the suffix on every
//! system, since the pinned assets are Windows programs and a test on another system fetches
//! one under that name), behaves as that tool would when the wrapper asks it for its version,
//! and does on command what a tool might do: print a great deal, go silent, print to its
//! standard error, show the environment it was given, or end with a code.
//!
//! A test program whose `main` is its own (`harness = false`) calls [`act`] first: under a
//! tool's name it acts and ends; under its own name it goes on to its checks. A copy that did
//! not know its name would run the checks again as the tool, each check fetching and starting
//! a copy of its own, until the wrapper's limit ended it (the eighty-fourth run of Phase 8).
//! No real tool is fetched by any test, and no test of the workspace starts one.
//!
//! What stands beside the program decides what it says: a file `says.txt` beside it is printed
//! for `--version` instead of the tool's usual line, and `exit.txt` holds the code it ends
//! with, so that a copy that is too old, or one that is broken, can be made without another
//! program. A file `probe.json` beside it is what it prints for `--dump-single-json` (the
//! probe of subphase 8D); without one it says, as the tool says of an address it does not know,
//! that the address is unsupported, and ends with code 1.

use std::io::Write;

/// The names under which this program acts as a tool, by their stems.
pub const TOOL_STEMS: &[&str] = &["yt-dlp", "deno", "node", "qjs", "ffmpeg", "ffprobe"];

/// The versions the stand-in says, by stem: the pinned releases, and a Node and a QuickJS at
/// their floors.
pub fn usual_version_line(stem: &str) -> &'static str {
    match stem {
        "yt-dlp" => "2026.12.12",
        "deno" => "deno 2.9.10 (stable, release, x86_64-pc-windows-msvc)\nv8 14.2.231.6\ntypescript 5.9.2",
        "node" => "v22.12.0",
        "qjs" => "0.12.0",
        "ffmpeg" => {
            "ffmpeg version n9.1-7-gb19b76de55-20261130 Copyright (c) 2000-2026 the FFmpeg developers\nbuilt with gcc"
        }
        "ffprobe" => {
            "ffprobe version n9.1-7-gb19b76de55-20261130 Copyright (c) 2007-2026 the FFmpeg developers\nbuilt with gcc"
        }
        _ => "",
    }
}

/// The stem of a program's file name, if it is a tool's: `yt-dlp.exe`, `YT-DLP.EXE` and
/// `yt-dlp` are all `yt-dlp`, on every system; `tools-1a2b3c` (a test program under its own
/// name) is none.
pub fn tool_stem_of(name: &str) -> Option<String> {
    let lowered = name.to_ascii_lowercase();
    let stem = lowered.strip_suffix(".exe").unwrap_or(&lowered);
    TOOL_STEMS.contains(&stem).then(|| stem.to_owned())
}

/// The stem of this program's own name, if it is a tool's.
fn tool_stem() -> Option<String> {
    let own = std::env::current_exe().ok()?;
    tool_stem_of(own.file_name()?.to_str()?)
}

/// Acts as a tool if this program runs under a tool's name: the exit code to end with. `None`
/// when it runs under its own name, and the caller goes on.
///
/// The commands, given as the address after `--` (as the wrapper puts it):
///
/// - `fake:sleep:<ms>`: nothing printed for that long, then `done` and exit 0;
/// - `fake:spew:<bytes>`: that many bytes of `x` on the standard output, then exit 0;
/// - `fake:stderr`: a line on the standard error that names an address and a file, then
///   exit 1;
/// - `fake:env`: the environment, one `NAME=value` line each, and the working folder as
///   `CWD=...`, then exit 0;
/// - `fake:progress`: four lines of the progress template, with `NA` where a tool prints it,
///   then exit 0;
/// - `fake:args`: every argument, one a line, then exit 0.
///
/// `--version` and `-version` print the tool's version line, or `says.txt` beside the program.
/// `--dump-single-json` prints `probe.json` beside the program, or fails as the tool fails for
/// an address it does not know; `fake:sleep:<ms>` and `fake:spew:<bytes>` as the address hold
/// for a probe too, since the address is looked at first.
pub fn act(arguments: &[String]) -> Option<i32> {
    let stem = tool_stem()?;
    let beside = |name: &str| -> Option<String> {
        let own = std::env::current_exe().ok()?;
        std::fs::read_to_string(own.parent()?.join(name)).ok()
    };
    let exit_code = beside("exit.txt")
        .and_then(|text| text.trim().parse::<i32>().ok())
        .unwrap_or(0);
    let mut stdout = std::io::stdout().lock();
    if arguments
        .iter()
        .any(|argument| argument == "--version" || argument == "-version")
    {
        let line = beside("says.txt").unwrap_or_else(|| usual_version_line(&stem).to_owned());
        let _ = writeln!(stdout, "{}", line.trim_end());
        let _ = stdout.flush();
        return Some(exit_code);
    }
    let address = arguments
        .iter()
        .position(|argument| argument == "--")
        .and_then(|at| arguments.get(at + 1))
        .cloned()
        .unwrap_or_default();
    let command = address.strip_prefix("fake:").unwrap_or("");
    if let Some(ms) = command.strip_prefix("sleep:") {
        let ms: u64 = ms.parse().unwrap_or(0);
        std::thread::sleep(std::time::Duration::from_millis(ms));
        let _ = writeln!(stdout, "done");
        return Some(exit_code);
    }
    if let Some(bytes) = command.strip_prefix("spew:") {
        let mut left: usize = bytes.parse().unwrap_or(0);
        let piece = vec![b'x'; 64 * 1024];
        while left > 0 {
            let now = left.min(piece.len());
            if stdout.write_all(&piece[..now]).is_err() {
                break;
            }
            left -= now;
        }
        let _ = stdout.flush();
        return Some(exit_code);
    }
    // A probe of an address that is no command of the stand-in: what stands beside the program.
    if command.is_empty() && arguments.iter().any(|argument| argument == "--dump-single-json") {
        return Some(match beside("probe.json") {
            Some(document) => {
                let _ = stdout.write_all(document.as_bytes());
                let _ = stdout.flush();
                exit_code
            }
            None => {
                let mut stderr = std::io::stderr().lock();
                let _ = writeln!(stderr, "ERROR: [generic] Unsupported URL: {address}");
                let _ = stderr.flush();
                if exit_code == 0 { 1 } else { exit_code }
            }
        });
    }
    match command {
        "stderr" => {
            let mut stderr = std::io::stderr().lock();
            let _ = writeln!(
                stderr,
                "ERROR: [generic] Unable to download https://media.example/watch?v=secret-7f3a: HTTP Error 403"
            );
            let _ = writeln!(
                stderr,
                "[download] Destination: C:\\somewhere\\private holiday.mp4"
            );
            let _ = stderr.flush();
            Some(if exit_code == 0 { 1 } else { exit_code })
        }
        "env" => {
            let mut names: Vec<(String, String)> = std::env::vars().collect();
            names.sort();
            for (name, value) in names {
                let _ = writeln!(stdout, "{name}={value}");
            }
            let cwd = std::env::current_dir()
                .map(|folder| folder.display().to_string())
                .unwrap_or_default();
            let _ = writeln!(stdout, "CWD={cwd}");
            let _ = stdout.flush();
            Some(exit_code)
        }
        "progress" => {
            let _ = writeln!(stdout, "[info] clip: Downloading 1 format(s): mp4");
            let _ = writeln!(stdout, "PL 1024 NA NA NA NA");
            let _ = writeln!(stdout, "PL 301024 1048576 NA 2160446.3259557346 0");
            let _ = writeln!(stdout, "PL 1048576 1048576 NA 76312578.27429207 NA");
            let _ = stdout.flush();
            Some(exit_code)
        }
        "args" => {
            for argument in arguments {
                let _ = writeln!(stdout, "{argument}");
            }
            let _ = stdout.flush();
            Some(exit_code)
        }
        _ => {
            let _ = writeln!(stdout, "the stand-in was asked nothing it knows");
            let _ = stdout.flush();
            Some(if exit_code == 0 { 2 } else { exit_code })
        }
    }
}

/// Copies this test program under `stem`'s tool name into `folder`, so that it acts as that
/// tool when started: the path of the copy.
///
/// # Panics
///
/// If the copy cannot be made.
pub fn copy_as(folder: &std::path::Path, stem: &str) -> std::path::PathBuf {
    let own = std::env::current_exe().expect("this program has a path");
    std::fs::create_dir_all(folder).expect("the folder can be made");
    let copy = folder.join(format!("{stem}{}", std::env::consts::EXE_SUFFIX));
    std::fs::copy(&own, &copy).expect("the program can be copied");
    copy
}

/// The folders of a `PATH` for this system, joined as the system joins them, with each folder
/// written as given: a folder in quotes, which Windows allows, is kept so. The separator is
/// read from what the standard library joins, so that no test names a system.
pub fn search_path(folders: &[&str]) -> std::ffi::OsString {
    let joined = std::env::join_paths(["a", "b"]).expect("two plain names join");
    let joined = joined.to_string_lossy();
    let separator = joined.trim_start_matches('a').trim_end_matches('b').to_owned();
    std::ffi::OsString::from(folders.join(&separator))
}
