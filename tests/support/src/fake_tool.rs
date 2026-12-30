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
//! program; `args.txt` beside it has it print every argument it was given, one a line,
//! whatever it was asked (Phase 11, subphase 11F). A file `probe.json` beside it is what it
//! prints for `--dump-single-json` (the probe of subphase 8D), and `playlist.json`, where
//! there is one, for the import of a playlist (`--playlist-items`, subphase 8F); without one
//! it says, as the tool says of an address it does not know, that the address is unsupported,
//! and ends with code 1; `probe_ms=<ms>` in the query of the address makes the probe take
//! that long. Asked for a transfer (`-o`,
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
    note_start(&stem, arguments);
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
    // Every argument, one a line, whatever the address and whatever is asked, where a file
    // `args.txt` stands beside the program: for the table of addresses and names that look
    // like options, run through the whole wrapper (Phase 11, subphase 11F). `fake:args`, below,
    // does the same for that one address.
    if beside("args.txt").is_some() {
        for argument in arguments {
            let _ = writeln!(stdout, "{argument}");
        }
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
    // FFprobe asked about a file (Phase 9, subphase 9B): what stands beside the program as
    // `ffprobe.json`, or what the stand-in makes up of the file by its name and its size.
    if arguments.iter().any(|argument| argument == "-show_streams") {
        let file = std::path::PathBuf::from(arguments.last().cloned().unwrap_or_default());
        return Some(probe_file(&file, beside("ffprobe.json"), exit_code));
    }
    // The probe of an H.264 encoder (Phase 9, subphase 9C): one frame encoded and dropped
    // (`-f null -`); it passes for the encoders `working-encoders.txt` beside the program
    // names, one a line, or, without that file, for the software encoders alone (the
    // hardware's fail where its device is absent, as on the machine of a test).
    if arguments.last().is_some_and(|last| last == "-") && arguments.iter().any(|argument| argument == "null")
    {
        let encoder = arguments
            .windows(2)
            .find(|pair| pair[0] == "-c:v")
            .map(|pair| pair[1].clone())
            .unwrap_or_default();
        let working: Vec<String> = beside("working-encoders.txt")
            .map(|text| text.lines().map(|line| line.trim().to_owned()).collect())
            .unwrap_or_else(|| vec!["libx264".to_owned(), "libopenh264".to_owned()]);
        if working.contains(&encoder) {
            return Some(exit_code);
        }
        let mut stderr = std::io::stderr().lock();
        let _ = writeln!(stderr, "[{encoder} @ 0x1] Cannot load the driver of the device");
        let _ = writeln!(
            stderr,
            "Error while opening encoder - maybe incorrect parameters such as bit_rate, rate, width or height."
        );
        let _ = stderr.flush();
        return Some(if exit_code == 0 { 1 } else { exit_code });
    }
    // A job of FFmpeg (Phase 9, subphase 9B): the inputs after `-i`, the output last, progress
    // on the standard output; what the job is to do stands beside the program in `job.txt`.
    if arguments.iter().any(|argument| argument == "-progress") {
        return Some(job(arguments, beside("job.txt").unwrap_or_default(), exit_code));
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

/// One line for this start in `starts.log` of the temporary folder the engine gives a tool
/// (`TEMP` on Windows, `TMPDIR` elsewhere: the `tmp` folder of the tools folder), where a test
/// made that file beforehand: the tool's stem and its arguments. The count of the starts of a
/// tool, for the tests of the inventory's memory (Phase 10, subphase 10B, M1). Nothing is
/// written where no test asked.
fn note_start(stem: &str, arguments: &[String]) {
    let log = std::env::temp_dir().join("starts.log");
    if !log.is_file() {
        return;
    }
    if let Ok(mut file) = std::fs::OpenOptions::new().append(true).open(&log) {
        let _ = writeln!(file, "{stem} {}", arguments.join(" "));
    }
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

/// The seconds a file of `bytes` lasts, as the stand-in's FFprobe says it and its FFmpeg
/// writes it: a hundred thousand bytes a second, so that a file of two million bytes is a
/// recording of twenty seconds.
pub const BYTES_A_SECOND: u64 = 100_000;

/// The first bytes of a file the stand-in's FFmpeg wrote, by which its FFprobe knows it as a
/// merged file with both streams.
pub const MERGED_MARK: &[u8] = b"FAKE-MERGE\n";

/// The first bytes of the picture the stand-in writes for a thumbnail: those of a JPEG.
pub const JPEG_HEAD: &[u8] = &[0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, b'J', b'F', b'I', b'F', 0x00];

/// What the stand-in's FFprobe says of `file`: `ffprobe.json` beside the program where there
/// is one; else a document made up by the file's name and size: a file `*.video` holds one
/// video stream (`vp9` where the name says so, else `h264`), `*.audio` one audio stream (`opus`
/// where the name says so, else `aac`), a file that begins with [`MERGED_MARK`] or ends in
/// `.mp4`, `.mkv` or `.webm`, or has no ending at all, both, a file named `*broken*` none; the
/// duration is the size at [`BYTES_A_SECOND`]. A file that is not there is answered as the
/// tool answers it: a line on the standard error and code 1.
fn probe_file(file: &std::path::Path, scripted: Option<String>, exit_code: i32) -> i32 {
    let mut stdout = std::io::stdout().lock();
    if let Some(document) = scripted {
        let _ = stdout.write_all(document.as_bytes());
        let _ = stdout.flush();
        return exit_code;
    }
    let Ok(metadata) = std::fs::metadata(file) else {
        let mut stderr = std::io::stderr().lock();
        let _ = writeln!(stderr, "{}: No such file or directory", file.display());
        let _ = stderr.flush();
        return if exit_code == 0 { 1 } else { exit_code };
    };
    let name = file
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_lowercase();
    let size = metadata.len();
    let duration = size as f64 / BYTES_A_SECOND as f64;
    let begins_merged = std::fs::File::open(file)
        .ok()
        .and_then(|mut opened| {
            let mut head = vec![0u8; MERGED_MARK.len()];
            std::io::Read::read_exact(&mut opened, &mut head)
                .ok()
                .map(|()| head)
        })
        .is_some_and(|head| head == MERGED_MARK);
    // The codecs: of the web for a `.webm` or where the name says so, else H.264 and AAC;
    // a file of sound alone by its ending (`.m4a`, `.mp3`, `.opus`, `.flac`, `.mka`).
    let of_the_web = name.contains("vp9") || name.contains("opus") || name.ends_with(".webm");
    let video = format!(
        r#"{{"index": 0, "codec_name": "{}", "codec_type": "video", "width": 1280, "height": 720, "bit_rate": "{}"}}"#,
        if of_the_web { "vp9" } else { "h264" },
        BYTES_A_SECOND * 8
    );
    let audio_codec = if name.ends_with(".mp3") {
        "mp3"
    } else if name.ends_with(".flac") {
        "flac"
    } else if of_the_web {
        "opus"
    } else {
        "aac"
    };
    let audio = format!(
        r#"{{"index": 1, "codec_name": "{audio_codec}", "codec_type": "audio", "bit_rate": "128000"}}"#
    );
    let sound_alone = [".m4a", ".mp3", ".opus", ".flac", ".mka"]
        .iter()
        .any(|ending| name.ends_with(ending));
    let streams: Vec<String> = if name.contains("broken") {
        Vec::new()
    } else if name.ends_with(".video") || name.contains(".video.") {
        vec![video]
    } else if name.ends_with(".audio") || name.contains(".audio.") || sound_alone {
        vec![audio]
    } else if begins_merged
        || name.ends_with(".mp4")
        || name.ends_with(".mkv")
        || name.ends_with(".webm")
        || !name.contains('.')
    {
        // A film; a file without an ending at all is one too (the split of such a file goes
        // into `<name> (chapters)`, which a test of 9C holds).
        vec![video, audio]
    } else {
        Vec::new()
    };
    let format_name = if name.contains(".webm") || name.contains(".mkv") || name.ends_with(".mka") {
        "matroska,webm"
    } else if name.ends_with(".mp3") {
        "mp3"
    } else if name.ends_with(".flac") {
        "flac"
    } else if name.ends_with(".opus") {
        "ogg"
    } else {
        "mov,mp4,m4a,3gp,3g2,mj2"
    };
    let _ = writeln!(
        stdout,
        r#"{{"streams": [{}], "format": {{"filename": "{}", "format_name": "{format_name}", "duration": "{duration:.6}", "size": "{size}", "bit_rate": "{}"}}}}"#,
        streams.join(", "),
        name,
        BYTES_A_SECOND * 8
    );
    let _ = stdout.flush();
    exit_code
}

/// A job of the stand-in's FFmpeg: the output, which is the last argument, is written step by
/// step to the length of the longest input (the files after `-i`), beginning with
/// [`MERGED_MARK`], with a block of progress on the standard output after each step as the
/// tool prints one (`out_time_us`, `total_size`, `progress=continue`, and `progress=end` at the
/// end); every start appends its arguments to `<output>.runs`. What `script` (the file
/// `job.txt` beside the program) says, one `name=value` a line: `steps=<n>` (4), `ms=<n>` a
/// wait between steps (50), `fail=<code>` ends with that code half way, with a line on the
/// standard error, `stall=1` goes silent after the first step and never ends by itself,
/// `silent_ms=<n>` writes the rest of the file in silence, a step every half second, for that
/// long, before the progress goes on (the trailer of a real job), `no_output=1` ends with 0
/// without writing the output, `short=1` writes half the length (a merge that is not whole),
/// `busy=1` keeps a processor busy between the steps in place of sleeping (a job under a cap),
/// `picture_bytes=<n>` makes the picture of a thumbnail that long (4,011 bytes without), and
/// `picture_ms=<n>` waits that long before it is written (a thumbnail job that takes a while).
fn job(arguments: &[String], script: String, exit_code: i32) -> i32 {
    let settings: std::collections::HashMap<String, String> = script
        .lines()
        .filter_map(|line| line.split_once('='))
        .map(|(name, value)| (name.trim().to_owned(), value.trim().to_owned()))
        .collect();
    let number = |name: &str, otherwise: u64| -> u64 {
        settings
            .get(name)
            .and_then(|value| value.parse().ok())
            .unwrap_or(otherwise)
    };
    let output = std::path::PathBuf::from(arguments.last().cloned().unwrap_or_default());
    let inputs: Vec<std::path::PathBuf> = arguments
        .iter()
        .enumerate()
        .filter(|(_, argument)| *argument == "-i")
        .filter_map(|(at, _)| arguments.get(at + 1))
        .map(std::path::PathBuf::from)
        .collect();
    {
        let mut runs = output.as_os_str().to_os_string();
        runs.push(".runs");
        if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(runs) {
            let _ = writeln!(file, "{}", arguments.join(" "));
        }
    }
    let mut stderr = std::io::stderr().lock();
    for input in &inputs {
        if !input.is_file() {
            let _ = writeln!(stderr, "{}: No such file or directory", input.display());
            let _ = stderr.flush();
            return if exit_code == 0 { 1 } else { exit_code };
        }
    }
    let longest = inputs
        .iter()
        .filter_map(|input| std::fs::metadata(input).ok())
        .map(|metadata| metadata.len())
        .max()
        .unwrap_or(BYTES_A_SECOND);
    let length = if number("short", 0) == 1 {
        longest / 2
    } else {
        longest
    };
    let duration_us = longest * 1_000_000 / BYTES_A_SECOND;
    let steps = number("steps", 4).max(1);
    let wait = std::time::Duration::from_millis(number("ms", 50));
    let fail_with = settings.get("fail").and_then(|code| code.parse::<i32>().ok());
    let stalls = number("stall", 0) == 1;
    let silent = std::time::Duration::from_millis(number("silent_ms", 0));
    let busy = number("busy", 0) == 1;
    if number("no_output", 0) == 1 {
        return exit_code;
    }
    let pass_the_time = |how_long: std::time::Duration| {
        if busy {
            let began = std::time::Instant::now();
            let mut count: u64 = 0;
            while began.elapsed() < how_long {
                count = count.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
                std::hint::black_box(count);
            }
        } else {
            std::thread::sleep(how_long);
        }
    };
    let mut file = match std::fs::File::create(&output) {
        Ok(file) => file,
        Err(error) => {
            let _ = writeln!(stderr, "{}: {error}", output.display());
            return if exit_code == 0 { 1 } else { exit_code };
        }
    };
    let mut stdout = std::io::stdout().lock();
    // A thumbnail (`-f image2`; Phase 9, subphase 9C): a small file that begins as a JPEG
    // does, written at once, with one block of progress.
    if arguments
        .windows(2)
        .any(|pair| pair[0] == "-f" && pair[1] == "image2")
    {
        std::thread::sleep(std::time::Duration::from_millis(number("picture_ms", 0)));
        let mut picture = JPEG_HEAD.to_vec();
        picture.extend((0..number("picture_bytes", 4_000)).map(byte_at));
        if file.write_all(&picture).is_err() || file.flush().is_err() {
            return if exit_code == 0 { 1 } else { exit_code };
        }
        let _ = writeln!(
            stdout,
            "frame=1\nfps=0.00\nbitrate=N/A\ntotal_size={}\nout_time_us=0\nout_time_ms=0\nspeed=N/A\nprogress=end",
            picture.len()
        );
        let _ = stdout.flush();
        return exit_code;
    }
    let mut written: u64 = 0;
    let _ = file.write_all(MERGED_MARK);
    written += MERGED_MARK.len() as u64;
    let mut progress = |written: u64, ended: bool| -> bool {
        let out_time_us = (written.min(length) as f64 / length.max(1) as f64 * duration_us as f64) as u64;
        writeln!(
            stdout,
            "frame=1\nfps=0.00\nbitrate=N/A\ntotal_size={written}\nout_time_us={out_time_us}\nout_time_ms={out_time_us}\nspeed=N/A\nprogress={}",
            if ended { "end" } else { "continue" }
        )
        .is_ok()
            && stdout.flush().is_ok()
    };
    for step in 1..=steps {
        pass_the_time(wait);
        let target = length * step / steps;
        if target > written {
            let piece: Vec<u8> = (written..target).map(byte_at).collect();
            if file.write_all(&piece).is_err() || file.flush().is_err() {
                return if exit_code == 0 { 1 } else { exit_code };
            }
            written = target;
        }
        if let Some(code) = fail_with
            && step * 2 >= steps
        {
            let _ = writeln!(stderr, "Invalid data found when processing input");
            let _ = stderr.flush();
            return code;
        }
        if stalls && step == 1 {
            let _ = progress(written, false);
            std::thread::sleep(std::time::Duration::from_secs(3_600));
            return exit_code;
        }
        if !silent.is_zero() && step == 1 {
            // The rest in silence, written a little at a time, as a trailer is written.
            let began = std::time::Instant::now();
            let base = written;
            let rest = length.saturating_sub(written);
            let pieces = (silent.as_millis() / 500).max(1) as u64;
            for piece_number in 1..=pieces {
                std::thread::sleep(std::time::Duration::from_millis(500).min(silent));
                let target = base + rest * piece_number / pieces;
                let piece: Vec<u8> = (written..target).map(byte_at).collect();
                let _ = file.write_all(&piece);
                let _ = file.flush();
                written = target;
                if began.elapsed() >= silent {
                    break;
                }
            }
            if !progress(written, true) {
                return 1;
            }
            return exit_code;
        }
        if !progress(written, step == steps) {
            // The parent is gone: the tool ends.
            return 1;
        }
    }
    exit_code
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
/// itself, `rename=0` leaves the part file as it is at the end (a tool that was ended), and
/// `copy_of=<name>` writes the bytes of the file of that name beside the program in place of
/// the made-up ones, as many as it holds (a real file of media, for the measurements of
/// Phase 9 through the stand-in);
/// each of them as `<name>_<format>` holds for the run whose `-f` names that format alone (the
/// two streams of a pair, Phase 9). A file `<output>.fail` beside the output, holding a code,
/// ends the run with that code half way and is removed, so that the next run goes through.
/// Each start appends its arguments to `<output>.runs`, for a test to read how the tool was
/// started; with `timing=1` the end writes `<output>.timing`, saying the steps made, the wait
/// asked between them, the time the whole took and the longest step. A standard output that cannot be written (the parent is gone) ends the tool at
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
    let format = arguments
        .windows(2)
        .find(|pair| pair[0] == "-f")
        .map(|pair| pair[1].clone());
    let value_of = |name: &str| -> Option<&String> {
        format
            .as_ref()
            .and_then(|format| query.get(&format!("{name}_{format}")))
            .or_else(|| query.get(name))
    };
    let number = |name: &str, otherwise: u64| -> u64 {
        value_of(name)
            .and_then(|value| value.parse().ok())
            .unwrap_or(otherwise)
    };
    let copied: Option<std::fs::File> = value_of("copy_of").and_then(|name| {
        let own = std::env::current_exe().ok()?;
        std::fs::File::open(own.parent()?.join(name)).ok()
    });
    let bytes = match &copied {
        Some(file) => file.metadata().map(|metadata| metadata.len()).unwrap_or(0),
        None => number("bytes", 1_000_000),
    };
    let step = number("step", 65_536).max(1);
    let wait = std::time::Duration::from_millis(number("ms", 20));
    let fail_marker = {
        let mut name = output
            .file_name()
            .map(|name| name.to_os_string())
            .unwrap_or_default();
        name.push(".fail");
        output.with_file_name(name)
    };
    let fail_once = std::fs::read_to_string(&fail_marker)
        .ok()
        .and_then(|code| code.trim().parse::<i32>().ok());
    if fail_once.is_some() {
        let _ = std::fs::remove_file(&fail_marker);
    }
    let fail_with = value_of("fail")
        .and_then(|code| code.parse::<i32>().ok())
        .or(fail_once);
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
    // The timing of the transfer, for a test that asks where its time went (`timing=1`; the
    // playlist test of Phase 11A, docs/roadmap.md, D162): how many steps were made, the wait
    // asked between two of them, and the whole time taken, with the longest step, beside the
    // file as `<output>.timing` once the transfer is over.
    let timed = number("timing", 0) == 1;
    let began = std::time::Instant::now();
    let from_byte = done;
    let mut steps: u64 = 0;
    let mut longest_step = std::time::Duration::ZERO;
    let mut last_step = began;
    let mut first_step = true;
    let mut copied = copied.map(std::io::BufReader::new);
    if let Some(reader) = &mut copied
        && std::io::Seek::seek(reader, std::io::SeekFrom::Start(done)).is_err()
    {
        return if exit_code == 0 { 1 } else { exit_code };
    }
    while done < bytes {
        let now = step.min(bytes - done);
        let piece: Vec<u8> = match &mut copied {
            Some(reader) => {
                let mut piece = vec![0_u8; usize::try_from(now).unwrap_or(usize::MAX)];
                if std::io::Read::read_exact(reader, &mut piece).is_err() {
                    return if exit_code == 0 { 1 } else { exit_code };
                }
                piece
            }
            None => (done..done + now).map(byte_at).collect(),
        };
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
        steps += 1;
        longest_step = longest_step.max(last_step.elapsed());
        last_step = std::time::Instant::now();
    }
    drop(file);
    if timed {
        let mut timing = output.as_os_str().to_os_string();
        timing.push(".timing");
        let _ = std::fs::write(
            timing,
            format!(
                "from_byte={from_byte} steps={steps} wait_ms={} took_ms={} longest_step_ms={}\n",
                wait.as_millis(),
                began.elapsed().as_millis(),
                longest_step.as_millis()
            ),
        );
    }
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
