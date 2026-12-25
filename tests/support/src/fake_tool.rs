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
//! probe of subphase 8D), and `playlist.json`, where there is one, for the import of a playlist
//! (`--playlist-items`, subphase 8F); without one it says, as the tool says of an address it
//! does not know, that the address is unsupported, and ends with code 1; `probe_ms=<ms>` in
//! the query of the address makes the probe take that long. Asked for a transfer (`-o`,
//! subphase 8E), it writes a file of bytes it makes up, step by step, with a line of progress
//! for each, as [`transfer`] says. Asked for its encoders as FFmpeg is (`-encoders`, Phase 9,
//! subphase 9A), it prints `encoders.txt` beside it, or the usual list of an LGPL build.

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

/// What the stand-in prints for `-encoders` where no `encoders.txt` stands beside it: the
/// form of FFmpeg's table, with the encoders of the sound an LGPL build has and its software
/// H.264 encoder, and none of the hardware's, so that a test needs no probe of a device.
pub const USUAL_ENCODERS: &str = "Encoders:
 V..... = Video
 A..... = Audio
 S..... = Subtitle
 .F.... = Frame-level multithreading
 ..S... = Slice-level multithreading
 ...X.. = Codec is experimental
 ....B. = Supports draw_horiz_band
 .....D = Supports direct rendering method 1
 ------
 A....D aac                  AAC (Advanced Audio Coding)
 A....D flac                 FLAC (Free Lossless Audio Codec)
 V....D libopenh264          OpenH264 H.264 / AVC / MPEG-4 AVC / MPEG-4 part 10 (codec h264)
 A....D libmp3lame           libmp3lame MP3 (MPEG audio layer 3) (codec mp3)
 A....D libopus              libopus Opus (codec opus)
 VFS..D mjpeg                MJPEG (Motion JPEG)
";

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
/// `--version` and `-version` print the tool's version line, or `says.txt` beside the program;
/// `-encoders` prints `encoders.txt` beside the program, or [`USUAL_ENCODERS`].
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
    if arguments.iter().any(|argument| argument == "-encoders") {
        let list = beside("encoders.txt").unwrap_or_else(|| USUAL_ENCODERS.to_owned());
        let _ = stdout.write_all(list.as_bytes());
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
    // A transfer: the output named with `-o`, the address with what the transfer is to do.
    if command.is_empty()
        && let Some(at) = arguments.iter().position(|argument| argument == "-o")
    {
        let output = std::path::PathBuf::from(arguments.get(at + 1).cloned().unwrap_or_default());
        return Some(transfer(&output, &address, arguments, exit_code));
    }
    // A probe of an address that is no command of the stand-in: what stands beside the program,
    // with the address asked written in for `__ADDRESS__` and its `v` (or its last path segment)
    // for `__ID__`, so that one document beside the program answers for many addresses. An
    // import of a playlist, which asks for `--playlist-items` (subphase 8F), is answered with
    // `playlist.json` where one stands beside the program, so that the import of a playlist
    // and the probes of its items can be answered by the same stand-in.
    if command.is_empty() && arguments.iter().any(|argument| argument == "--dump-single-json") {
        // `probe_ms=<ms>` in the query of the address: a probe that takes its time, for a test
        // of what happens meanwhile.
        if let Some(ms) = query_value(&address, "probe_ms").and_then(|ms| ms.parse::<u64>().ok()) {
            std::thread::sleep(std::time::Duration::from_millis(ms));
        }
        let an_import = arguments.iter().any(|argument| argument == "--playlist-items");
        let document = an_import
            .then(|| beside("playlist.json"))
            .flatten()
            .or_else(|| beside("probe.json"));
        return Some(match document {
            Some(document) => {
                let document = document
                    .replace("__ADDRESS__", &address)
                    .replace("__ID__", &id_of(&address));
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

/// What names an address for the stand-in's documents: the value of `v` in its query, or
/// else the last segment of its path.
fn id_of(address: &str) -> String {
    query_value(address, "v").map(str::to_owned).unwrap_or_else(|| {
        let path = address.split_once('?').map_or(address, |(path, _)| path);
        path.rsplit('/').next().unwrap_or("").to_owned()
    })
}

/// The value of `name` in the query of an address, where the query has it.
fn query_value<'a>(address: &'a str, name: &str) -> Option<&'a str> {
    let (_, query) = address.split_once('?')?;
    query
        .split('&')
        .find_map(|pair| pair.strip_prefix(name).and_then(|rest| rest.strip_prefix('=')))
}

/// A flat playlist as the tool prints one for `--flat-playlist` (subphase 8F): `count` entries
/// whose addresses are `<prefix><n>` for `n` from 1, each with a title and a duration, under
/// the playlist's own title and uploader. For a test that needs the thousand-item fixture of
/// the plan without a file of that size in the repository.
pub fn playlist_document(title: &str, prefix: &str, count: usize) -> String {
    let entries: Vec<String> = (1..=count)
        .map(|index| {
            format!(
                r#"{{"_type": "url", "id": "item-{index}", "url": "{prefix}{index}", "title": "Item {index}", "duration": {}}}"#,
                60 + index
            )
        })
        .collect();
    format!(
        r#"{{"id": "PL-{count}", "title": "{title}", "uploader": "Town Archive", "webpage_url": "https://media.example/playlist?list=PL-{count}", "extractor": "youtube:tab", "_type": "playlist", "playlist_count": {count}, "entries": [{}]}}"#,
        entries.join(", ")
    )
}

/// The byte at `offset` of every file the stand-in writes: made up, and the same for every
/// test, so that a file can be checked whole.
pub fn byte_at(offset: u64) -> u8 {
    u8::try_from((offset.wrapping_mul(7).wrapping_add(3)) % 251).unwrap_or(0)
}

/// The whole of a file of `bytes` as the stand-in writes it.
pub fn file_of(bytes: u64) -> Vec<u8> {
    (0..bytes).map(byte_at).collect()
}

/// A transfer, as the tool would make one: `<output>.part` is written step by step, taken up
/// from its size with `--continue` and begun anew without it, a line of the progress template
/// after each step; when it is whole it is named `<output>`, and the tool ends with 0. An
/// `<output>` that is there already is left as it is, said to have been downloaded already,
/// and the tool ends with 0 at once, as yt-dlp does. What the transfer is to do stands in the
/// query of the address: `bytes=<n>` (1,000,000 without),
/// `step=<n>` bytes a step (65,536), `ms=<n>` a wait between steps (20), `fail=<code>` ends
/// with that code half way, `stall=1` goes silent after the first step and never ends by
/// itself, and `rename=0` leaves the part file as it is at the end (a tool that was ended).
/// Each start appends its arguments to `<output>.runs`, for a test to read how the tool was
/// started. A standard output that cannot be written (the parent is gone) ends the tool at
/// once, without its file being whole.
fn transfer(output: &std::path::Path, address: &str, arguments: &[String], exit_code: i32) -> i32 {
    let query: std::collections::HashMap<String, String> = address
        .split_once('?')
        .map(|(_, query)| query)
        .unwrap_or("")
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .map(|(name, value)| (name.to_owned(), value.to_owned()))
        .collect();
    let number = |name: &str, otherwise: u64| -> u64 {
        query
            .get(name)
            .and_then(|value| value.parse().ok())
            .unwrap_or(otherwise)
    };
    let bytes = number("bytes", 1_000_000);
    let step = number("step", 65_536).max(1);
    let wait = std::time::Duration::from_millis(number("ms", 20));
    let fail_with = query.get("fail").and_then(|code| code.parse::<i32>().ok());
    let stalls = number("stall", 0) == 1;
    let renames = number("rename", 1) == 1;
    let resumes = arguments.iter().any(|argument| argument == "--continue");
    let part = {
        let mut name = output
            .file_name()
            .map(|name| name.to_os_string())
            .unwrap_or_default();
        name.push(".part");
        output.with_file_name(name)
    };
    {
        let mut runs = output.as_os_str().to_os_string();
        runs.push(".runs");
        if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(runs) {
            let _ = writeln!(file, "{}", arguments.join(" "));
        }
    }
    let mut stdout = std::io::stdout().lock();
    let _ = writeln!(stdout, "[info] clip: Downloading 1 format(s): fake");
    if output.is_file() {
        let _ = writeln!(
            stdout,
            "[download] {} has already been downloaded",
            output.file_name().unwrap_or_default().to_string_lossy()
        );
        return exit_code;
    }
    let mut done = if resumes {
        std::fs::metadata(&part)
            .map(|metadata| metadata.len())
            .unwrap_or(0)
    } else {
        0
    };
    if done > bytes {
        done = 0;
    }
    let mut file = match std::fs::OpenOptions::new()
        .create(true)
        .append(resumes)
        .write(true)
        .truncate(!resumes)
        .open(&part)
    {
        Ok(file) => file,
        Err(error) => {
            let mut stderr = std::io::stderr().lock();
            let _ = writeln!(stderr, "ERROR: unable to open for writing: {error}");
            return if exit_code == 0 { 1 } else { exit_code };
        }
    };
    if resumes {
        let _ = writeln!(stdout, "[download] Resuming download at byte {done}");
    }
    let mut first_step = true;
    while done < bytes {
        let now = step.min(bytes - done);
        let piece: Vec<u8> = (done..done + now).map(byte_at).collect();
        if file.write_all(&piece).is_err() || file.flush().is_err() {
            return if exit_code == 0 { 1 } else { exit_code };
        }
        done += now;
        let eta = (bytes - done) / step;
        if writeln!(stdout, "PL {done} {bytes} NA {}.0 {eta}", step * 50).is_err() || stdout.flush().is_err()
        {
            // The parent is gone: the tool ends, its part file as it is.
            return 1;
        }
        if let Some(code) = fail_with
            && done * 2 >= bytes
        {
            let mut stderr = std::io::stderr().lock();
            let _ = writeln!(stderr, "ERROR: [generic] the source went away at {address}");
            return code;
        }
        if stalls && first_step {
            loop {
                std::thread::sleep(std::time::Duration::from_secs(3600));
            }
        }
        first_step = false;
        if done < bytes {
            std::thread::sleep(wait);
        }
    }
    drop(file);
    if renames && std::fs::rename(&part, output).is_err() {
        let mut stderr = std::io::stderr().lock();
        let _ = writeln!(stderr, "ERROR: unable to rename the part file");
        return if exit_code == 0 { 1 } else { exit_code };
    }
    let _ = writeln!(stdout, "[download] 100% of {bytes} bytes");
    let _ = stdout.flush();
    exit_code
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
