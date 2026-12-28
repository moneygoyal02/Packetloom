//! The wrapper that runs a tool (docs/phase-8-plan.md, sections 2.6 and 4.5; docs/security.md,
//! section 9): a run is a typed value, each option a variant that renders fixed flags and never
//! a string a caller composes; the flags fixed for every run come first; the address comes
//! last, after `--`; the environment is built fresh, with nothing of the user's session in it;
//! the outputs are read under caps and a stall limit; the process is ended by force where a
//! limit is passed, and waited for.
//!
//! The spellings of the flags were verified against the pinned release's own `--help`, read
//! once on the machine of the owner (the test `every_flag_the_wrapper_renders_is_one_the_pinned_
//! release_knows`, against `tests/fixtures/yt-dlp-2026.12.12-options.txt`).

use std::ffi::OsString;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::task::Poll;
use std::time::Duration;

use ipc_protocol::{JsRuntime, Tool};

use super::output::{OutputEnd, OutputLimits, read_capped, read_tail};
use super::starter::{Reach, Restraint, Starter};

/// One option of a run, as a typed variant. What each renders is fixed here and nowhere else.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Argument {
    /// The metadata of one item, as one JSON document on the standard output (the probe).
    DumpSingleJson,
    /// An address that is a playlist is probed as one item (the probe).
    NoPlaylist,
    /// A playlist's entries, without their own metadata (the import).
    FlatPlaylist,
    /// The items of a playlist, from the first to `last` (at most 5,000).
    PlaylistItems { last: u16 },
    /// The format to transfer, by the name the source reports: it never begins with a dash
    /// (`ipc_protocol::format_id`).
    Format(String),
    /// The selection a probe asks the tool to make, so that it reports the pair it would merge
    /// (`requested_formats`): the best video stream with the best audio stream, else the best
    /// single file (`-f bestvideo+bestaudio/best`). The tool makes a selection of this kind by
    /// itself where it finds FFmpeg, and falls back to a single file where it does not; the
    /// engine keeps FFmpeg from the tool (Decision A: the merge is the engine's own job), so
    /// the selection is told (Phase 9, subphase 9D: the live run found no pair offered).
    BestPair,
    /// Where the file goes, as an absolute path under the download's folder. Every `%` is
    /// written as `%%`, since the tool reads the path as a template.
    Output(PathBuf),
    /// Go on with a file that was begun (a resume).
    Continue,
    /// Begin anew (a first start).
    NoContinue,
    /// The most bytes a second (the speed limit).
    LimitRate(u64),
    /// The proxy of the settings, written without a user or a password: a proxy with a
    /// sign-in is never given to a tool (Decision M).
    Proxy(String),
    /// The runtime yt-dlp solves a source's challenges with, by its kind and its absolute
    /// path: no runtime is looked for anywhere else (Decision E).
    JsRuntime { runtime: JsRuntime, path: PathBuf },
    /// Progress on the standard output, one line per report, in the fixed form
    /// [`PROGRESS_TEMPLATE`] of numbers alone.
    Progress,
    /// The version, and nothing else (finding).
    Version,
    /// The encoders a copy of FFmpeg has, and nothing else (`-hide_banner -encoders`; Phase 9,
    /// subphase 9A, docs/phase-9-plan.md, section 4.1): FFmpeg's alone.
    Encoders,
    /// An option of a job of FFmpeg or of a question to FFprobe (Phase 9, subphase 9B): the
    /// variants of those two tools, kept apart from yt-dlp's in an enum of their own, rendered
    /// after the fixed flags of the tool.
    Ffmpeg(FfmpegArgument),
}

/// Which stream of an input a `-map` names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreamKind {
    Video,
    Audio,
}

/// One option of a run of FFmpeg or FFprobe (Phase 9, subphase 9B; docs/phase-9-plan.md,
/// sections 4.4 to 4.6). What each renders is fixed here and nowhere else; the order is the
/// caller's, which puts an input's options (`Seek`, `Length`) before its `Input`, and the
/// `Muxer` and the `Output` last.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FfmpegArgument {
    /// An input file, by its absolute path (`-i <path>`).
    Input(PathBuf),
    /// Where the input that follows is read from, in whole seconds (`-ss <s>`): before the
    /// input, so that the seek lands on a key frame at or before it, which a stream copy can
    /// begin with.
    Seek(u64),
    /// How much of the input that follows is read, in whole seconds (`-t <s>`).
    Length(u64),
    /// One stream of one input into the output (`-map <input>:v:<index>` or `:a:`).
    Map { input: u8, kind: StreamKind, index: u8 },
    /// Every stream copied as it is (`-c copy`).
    CopyAll,
    /// The sound copied as it is (`-c:a copy`).
    CopyAudio,
    /// The picture copied as it is (`-c:v copy`).
    CopyVideo,
    /// No picture in the output (`-vn`).
    NoVideo,
    /// The index of an `mp4` moved to its front at the end (`-movflags +faststart`).
    FastStart,
    /// The first timestamps moved to zero after a seek with a stream copy
    /// (`-avoid_negative_ts make_zero`).
    AvoidNegativeTimestamps,
    /// The threads of the mode (`-threads <n>`; 0 for all).
    Threads(u32),
    /// Progress on the standard output, a block of `key=value` lines every half second
    /// (`-progress pipe:1 -stats_period 0.5`).
    Progress,
    /// The container of the output, named, since the output is a `.part` from whose name the
    /// tool guesses none (`-f <muxer>`).
    Muxer(String),
    /// The output file, by its absolute path, last.
    Output(PathBuf),
    /// FFprobe: the file's streams and format as one JSON document on the standard output
    /// (`-print_format json -show_format -show_streams <path>`).
    Probe(PathBuf),
    /// Every stream of a kind of the first input, where there is one (`-map 0:v?`, `-map
    /// 0:a?`): a remux and a chapter take the picture and the sound and nothing else (a
    /// subtitle or a data stream is what a container refuses; subphase 9C).
    MapEvery(StreamKind),
    /// The encoder of the sound (`-c:a <encoder>`), by the name FFmpeg lists it under.
    AudioEncoder(String),
    /// The bit rate of the sound, in kilobits a second (`-b:a <k>k`).
    AudioBitRate(u32),
    /// A variable bit rate, for `libopus` (`-vbr on`).
    VariableBitRate,
    /// The encoder of the picture (`-c:v <encoder>`).
    VideoEncoder(String),
    /// The quality of an H.264 encoder, by the flag of its own (docs/phase-9-plan.md, section
    /// 4.6): `libx264` `-crf <q>`; `h264_nvenc` `-rc vbr -cq <q> -b:v 0`; `h264_qsv`
    /// `-global_quality <q>`; `h264_amf` `-rc cqp -qp_i <q> -qp_p <q> -qp_b <q>`; `h264_mf`
    /// `-rate_control quality -quality <round((51 − q) × 100 / 51)>`; `libopenh264`, which
    /// takes a bit rate and no quality, `-rc_mode quality -b:v <bits>`, the bits from the
    /// source's rate and the quality ([`super::encoders::openh264_bit_rate`]).
    H264Quality {
        encoder: super::encoders::H264Encoder,
        quality: u32,
        /// For `libopenh264`: the bit rate of the source's picture, in bits a second, or the
        /// fallback the caller chose.
        source_bit_rate: u64,
    },
    /// So many frames of the picture and no more (`-frames:v <n>`).
    Frames(u32),
    /// The picture scaled to a width, its height following in even numbers (`-vf
    /// scale=<w>:-2`).
    ScaleWidth(u32),
    /// The quality of a JPEG, 2 to 31, lower is better (`-q:v <q>`).
    JpegQuality(u32),
    /// A raw frame of yuv420p of 320 by 240 as the input that follows (`-f rawvideo -pix_fmt
    /// yuv420p -s 320x240 -i <path>`): the probe of an encoder (section 4.1; the size is
    /// [`super::encoders::PROBE_FRAME_WIDTH`] by [`super::encoders::PROBE_FRAME_HEIGHT`]).
    RawFrameInput(PathBuf),
    /// No output file: the frames encoded and dropped (`-f null -`), last.
    NullOutput,
}

/// The flags fixed for every job of FFmpeg, first on its command line: no banner, no reading
/// of the standard input, no statistics on the standard error (progress goes to the standard
/// output as the job asks), errors alone in the log, and the output written over, since the
/// output is a `.part` of the program's own naming.
pub const FFMPEG_FIXED_FLAGS: &[&str] = &["-hide_banner", "-nostdin", "-nostats", "-loglevel", "error", "-y"];

/// The flags fixed for every question to FFprobe.
pub const FFPROBE_FIXED_FLAGS: &[&str] = &["-hide_banner", "-loglevel", "error"];

/// The selection of a probe (`Argument::BestPair`): yt-dlp's own words for the best video
/// stream with the best audio stream, else the best single file.
pub const BEST_PAIR: &str = "bestvideo+bestaudio/best";

/// The flags fixed for every run of yt-dlp, first on its command line: no configuration file
/// of the user's, no plugin, no component fetched from the network, no cache, no colour, UTF-8,
/// no file overwritten, and the network's patience.
pub const FIXED_FLAGS: &[&str] = &[
    "--ignore-config",
    "--no-plugin-dirs",
    "--no-remote-components",
    "--no-cache-dir",
    "--color",
    "never",
    "--encoding",
    "utf-8",
    "--no-overwrites",
    "--socket-timeout",
    "30",
    "--retries",
    "3",
];

/// The progress template: numbers alone, in a fixed order, after a mark of the wrapper's own,
/// so that no name of a file or a title can be mistaken for progress. The tool prints `NA`
/// where it does not know a number (the total of a live stream, the speed at the start).
pub const PROGRESS_TEMPLATE: &str = "download:PL %(progress.downloaded_bytes)s %(progress.total_bytes)s \
                                     %(progress.total_bytes_estimate)s %(progress.speed)s %(progress.eta)s";

/// The flags no variant renders, held by a test: what a tool must not do on this program's
/// behalf (Decision F). The list names every spelling of each.
pub fn refused_flags() -> &'static [&'static str] {
    &[
        "--exec",
        "--exec-before-download",
        "--no-exec",
        "--netrc",
        "--netrc-cmd",
        "--netrc-location",
        "--cookies",
        "--cookies-from-browser",
        "-U",
        "--update",
        "--update-to",
        "--config-locations",
        "--config-location",
        "--plugin-dirs",
        "--remote-components",
        "--downloader",
        "--external-downloader",
        "--downloader-args",
        "--external-downloader-args",
        "--postprocessor-args",
        "--ppa",
        "--ffmpeg-location",
        "--load-info-json",
        "--batch-file",
        "-a",
        "--paths",
        "-P",
        "--no-check-certificates",
        "--no-check-certificate",
        "--legacy-server-connect",
        "--username",
        "-u",
        "--password",
        "-p",
        "--video-password",
        "--ap-username",
        "--ap-password",
        "--concurrent-fragments",
        "-N",
    ]
}

/// The limits of a run: how long it may be silent, how long it may take in all, and how much it
/// may print.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// A run that prints nothing for this long is ended.
    pub stall: Duration,
    /// A run that lasts longer than this is ended; `None` for a transfer, which has no end set.
    pub overall: Option<Duration>,
    /// The most bytes of the standard output that are kept; one more ends the run.
    pub output: usize,
}

impl Limits {
    /// A probe: 60 s in all, 32 MiB of output. The cap was 4 MiB until the live check of 8H:
    /// YouTube's answer for a video of one minute was 11.6 MB, of which 11.2 MB were its
    /// automatic captions (21 original tracks, 177 languages, 7 forms: 23,079 entries), which
    /// the pinned release writes whatever is asked of it; the reader passes them over without
    /// building them (`media::reader`).
    pub const PROBE: Self = Self {
        stall: Duration::from_secs(120),
        overall: Some(Duration::from_secs(60)),
        output: 32 * 1024 * 1024,
    };

    /// An import of a playlist: 300 s in all, 16 MiB of output.
    pub const PLAYLIST: Self = Self {
        stall: Duration::from_secs(120),
        overall: Some(Duration::from_secs(300)),
        output: 16 * 1024 * 1024,
    };

    /// A transfer: no end set, and a little output, which is progress.
    pub const TRANSFER: Self = Self {
        stall: Duration::from_secs(120),
        overall: None,
        output: 4 * 1024 * 1024,
    };

    /// Asking a tool for its version: a moment, a line.
    pub const VERSION: Self = Self {
        stall: Duration::from_secs(30),
        overall: Some(Duration::from_secs(30)),
        output: 64 * 1024,
    };
}

/// One run of a tool, before it is started.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Run {
    pub tool: Tool,
    /// The program, by its absolute path, as finding judged it.
    pub program: PathBuf,
    pub arguments: Vec<Argument>,
    /// The address, which passed the engine's address rules before; last, after `--`.
    pub address: Option<String>,
    /// The folder the tool runs in, and the folder of the tools, from which its environment is
    /// built.
    pub working_folder: PathBuf,
    pub tools_folder: PathBuf,
    pub limits: Limits,
    /// How the tool is held back while it runs (Phase 9, Decision B): the cap of the mode on
    /// its processor time, where there is one; none for a version, a probe or a listing.
    pub restraint: Restraint,
    /// Folders the tool writes beside its working folder, where a run has any (Phase 11,
    /// subphase 11C): the floor of the sandbox lets it write these and the working folder,
    /// the temporary folder and the profile of the tools, and nothing else ([`Run::reach`]).
    pub writes: Vec<PathBuf>,
}

impl Run {
    /// A run of `tool` at `program`, in `working_folder`, with the fixed flags and no other.
    pub fn new(tool: Tool, program: PathBuf, working_folder: PathBuf, tools_folder: PathBuf) -> Self {
        Self {
            tool,
            program,
            arguments: Vec::new(),
            address: None,
            working_folder,
            tools_folder,
            limits: Limits::PROBE,
            restraint: Restraint::NONE,
            writes: Vec::new(),
        }
    }

    #[must_use]
    pub fn with(mut self, argument: Argument) -> Self {
        self.arguments.push(argument);
        self
    }

    #[must_use]
    pub fn for_address(mut self, address: &str) -> Self {
        self.address = Some(address.to_owned());
        self
    }

    #[must_use]
    pub fn within(mut self, limits: Limits) -> Self {
        self.limits = limits;
        self
    }

    /// Held back as `restraint` says: the cap of the mode (Phase 9, Decision B).
    #[must_use]
    pub fn held_back(mut self, restraint: Restraint) -> Self {
        self.restraint = restraint;
        self
    }

    /// With `folder` among the folders the tool may write (Phase 11, subphase 11C).
    #[must_use]
    pub fn writing(mut self, folder: PathBuf) -> Self {
        if !self.writes.contains(&folder) {
            self.writes.push(folder);
        }
        self
    }

    /// Where the tool may reach while it runs (Phase 11, subphase 11C; Decision E): the
    /// folders it may write are its working folder, where that is not the tools' folder
    /// itself (a version, a probe or a listing runs there and writes nothing of its own), the
    /// temporary folder and the profile the tools are given, and what [`Run::writing`] added;
    /// and yt-dlp alone may reach the network, since it fetches: its runtime, FFmpeg and
    /// FFprobe have no business there.
    pub fn reach(&self) -> Reach {
        let mut writes: Vec<PathBuf> = Vec::new();
        let mut add = |folder: PathBuf| {
            if !writes.contains(&folder) {
                writes.push(folder);
            }
        };
        if self.working_folder != self.tools_folder {
            add(self.working_folder.clone());
        }
        add(self.tools_folder.join("tmp"));
        add(self.tools_folder.join("home"));
        for folder in &self.writes {
            add(folder.clone());
        }
        Reach {
            writes,
            network: self.tool == Tool::YtDlp,
        }
    }

    /// The command line, as the tool is given it: the fixed flags, the variants in their order,
    /// then `--` and the address. For a tool that is not yt-dlp (a runtime, FFmpeg) the fixed
    /// flags of yt-dlp are not written: those tools are only ever asked for their version.
    pub fn render(&self) -> Vec<OsString> {
        let mut rendered: Vec<OsString> = Vec::new();
        let is_yt_dlp = self.tool == Tool::YtDlp;
        let only_the_version = self.arguments == [Argument::Version];
        if is_yt_dlp && !only_the_version {
            rendered.extend(FIXED_FLAGS.iter().map(OsString::from));
        }
        // A job of FFmpeg, or a question to FFprobe: the tool's fixed flags first (Phase 9).
        let a_job = self
            .arguments
            .iter()
            .any(|argument| matches!(argument, Argument::Ffmpeg(_)));
        if a_job {
            let fixed = match self.tool {
                Tool::Ffprobe => FFPROBE_FIXED_FLAGS,
                _ => FFMPEG_FIXED_FLAGS,
            };
            rendered.extend(fixed.iter().map(OsString::from));
        }
        for argument in &self.arguments {
            match argument {
                Argument::DumpSingleJson => rendered.push("--dump-single-json".into()),
                Argument::NoPlaylist => rendered.push("--no-playlist".into()),
                Argument::FlatPlaylist => rendered.push("--flat-playlist".into()),
                Argument::PlaylistItems { last } => {
                    rendered.push("--playlist-items".into());
                    rendered.push(format!("1:{}", (*last).clamp(1, 5_000)).into());
                }
                Argument::BestPair => {
                    rendered.push("-f".into());
                    rendered.push(BEST_PAIR.into());
                }
                Argument::Format(id) => {
                    rendered.push("-f".into());
                    rendered.push(id.into());
                }
                Argument::Output(path) => {
                    rendered.push("-o".into());
                    rendered.push(escaped_template(path));
                }
                Argument::Continue => rendered.push("--continue".into()),
                Argument::NoContinue => rendered.push("--no-continue".into()),
                Argument::LimitRate(bytes) => {
                    rendered.push("--limit-rate".into());
                    rendered.push(bytes.max(&1).to_string().into());
                }
                Argument::Proxy(url) => {
                    rendered.push("--proxy".into());
                    rendered.push(url.into());
                }
                Argument::JsRuntime { runtime, path } => {
                    rendered.push("--no-js-runtimes".into());
                    rendered.push("--js-runtimes".into());
                    let mut named = OsString::from(runtime_name(*runtime));
                    named.push(":");
                    named.push(path.as_os_str());
                    rendered.push(named);
                }
                Argument::Progress => {
                    rendered.push("--newline".into());
                    rendered.push("--progress-template".into());
                    rendered.push(PROGRESS_TEMPLATE.into());
                }
                Argument::Version => {
                    rendered.push(if is_yt_dlp {
                        "--version".into()
                    } else {
                        version_flag_of(self.tool).into()
                    });
                }
                Argument::Encoders => {
                    rendered.push("-hide_banner".into());
                    rendered.push("-encoders".into());
                }
                Argument::Ffmpeg(argument) => render_ffmpeg(argument, &mut rendered),
            }
        }
        if let Some(address) = &self.address {
            rendered.push("--".into());
            rendered.push(address.into());
        }
        rendered
    }

    /// The environment of the tool, built fresh (Decision F): the system's root folder, which
    /// a program on Windows needs to load the system's libraries; a `PATH` of the tool's own
    /// folder alone; the temporary folder and the folders of the user's profile pointed into
    /// the tools folder, so that nothing of the user's is read or written by the tool. Nothing
    /// of this process's environment is in it but the root folder's name.
    pub fn environment(&self) -> Vec<(OsString, OsString)> {
        environment_for(&self.program, &self.tools_folder)
    }
}

/// What a variant of FFmpeg's renders, in the order the tool reads them.
fn render_ffmpeg(argument: &FfmpegArgument, rendered: &mut Vec<OsString>) {
    match argument {
        FfmpegArgument::Input(path) => {
            rendered.push("-i".into());
            rendered.push(path.as_os_str().to_owned());
        }
        FfmpegArgument::Seek(seconds) => {
            rendered.push("-ss".into());
            rendered.push(seconds.to_string().into());
        }
        FfmpegArgument::Length(seconds) => {
            rendered.push("-t".into());
            rendered.push(seconds.max(&1).to_string().into());
        }
        FfmpegArgument::Map { input, kind, index } => {
            let kind = match kind {
                StreamKind::Video => 'v',
                StreamKind::Audio => 'a',
            };
            rendered.push("-map".into());
            rendered.push(format!("{input}:{kind}:{index}").into());
        }
        FfmpegArgument::CopyAll => {
            rendered.push("-c".into());
            rendered.push("copy".into());
        }
        FfmpegArgument::CopyAudio => {
            rendered.push("-c:a".into());
            rendered.push("copy".into());
        }
        FfmpegArgument::CopyVideo => {
            rendered.push("-c:v".into());
            rendered.push("copy".into());
        }
        FfmpegArgument::NoVideo => rendered.push("-vn".into()),
        FfmpegArgument::FastStart => {
            rendered.push("-movflags".into());
            rendered.push("+faststart".into());
        }
        FfmpegArgument::AvoidNegativeTimestamps => {
            rendered.push("-avoid_negative_ts".into());
            rendered.push("make_zero".into());
        }
        FfmpegArgument::Threads(count) => {
            rendered.push("-threads".into());
            rendered.push(count.to_string().into());
        }
        FfmpegArgument::Progress => {
            rendered.push("-progress".into());
            rendered.push("pipe:1".into());
            rendered.push("-stats_period".into());
            rendered.push("0.5".into());
        }
        FfmpegArgument::Muxer(name) => {
            rendered.push("-f".into());
            rendered.push(name.into());
        }
        FfmpegArgument::Output(path) => rendered.push(path.as_os_str().to_owned()),
        FfmpegArgument::MapEvery(kind) => {
            rendered.push("-map".into());
            rendered.push(
                match kind {
                    StreamKind::Video => "0:v?",
                    StreamKind::Audio => "0:a?",
                }
                .into(),
            );
        }
        FfmpegArgument::AudioEncoder(encoder) => {
            rendered.push("-c:a".into());
            rendered.push(encoder.into());
        }
        FfmpegArgument::AudioBitRate(kbps) => {
            rendered.push("-b:a".into());
            rendered.push(format!("{kbps}k").into());
        }
        FfmpegArgument::VariableBitRate => {
            rendered.push("-vbr".into());
            rendered.push("on".into());
        }
        FfmpegArgument::VideoEncoder(encoder) => {
            rendered.push("-c:v".into());
            rendered.push(encoder.into());
        }
        FfmpegArgument::H264Quality {
            encoder,
            quality,
            source_bit_rate,
        } => {
            use super::encoders::H264Encoder;
            let quality = (*quality).min(51);
            let flags: Vec<String> = match encoder {
                H264Encoder::X264 => vec!["-crf".into(), quality.to_string()],
                H264Encoder::Nvenc => vec![
                    "-rc".into(),
                    "vbr".into(),
                    "-cq".into(),
                    quality.to_string(),
                    "-b:v".into(),
                    "0".into(),
                ],
                H264Encoder::Qsv => vec!["-global_quality".into(), quality.to_string()],
                H264Encoder::Amf => vec![
                    "-rc".into(),
                    "cqp".into(),
                    "-qp_i".into(),
                    quality.to_string(),
                    "-qp_p".into(),
                    quality.to_string(),
                    "-qp_b".into(),
                    quality.to_string(),
                ],
                H264Encoder::Mf => vec![
                    "-rate_control".into(),
                    "quality".into(),
                    "-quality".into(),
                    (((51 - quality) * 100 + 25) / 51).to_string(),
                ],
                H264Encoder::OpenH264 => vec![
                    "-rc_mode".into(),
                    "quality".into(),
                    "-b:v".into(),
                    super::encoders::openh264_bit_rate(*source_bit_rate, quality).to_string(),
                ],
            };
            rendered.extend(flags.into_iter().map(OsString::from));
        }
        FfmpegArgument::Frames(count) => {
            rendered.push("-frames:v".into());
            rendered.push(count.to_string().into());
        }
        FfmpegArgument::ScaleWidth(width) => {
            rendered.push("-vf".into());
            rendered.push(format!("scale={width}:-2").into());
        }
        FfmpegArgument::JpegQuality(quality) => {
            rendered.push("-q:v".into());
            rendered.push(quality.to_string().into());
        }
        FfmpegArgument::RawFrameInput(path) => {
            for word in ["-f", "rawvideo", "-pix_fmt", "yuv420p", "-s"] {
                rendered.push(word.into());
            }
            rendered.push(
                format!(
                    "{}x{}",
                    super::encoders::PROBE_FRAME_WIDTH,
                    super::encoders::PROBE_FRAME_HEIGHT
                )
                .into(),
            );
            rendered.push("-i".into());
            rendered.push(path.as_os_str().to_owned());
        }
        FfmpegArgument::NullOutput => {
            rendered.push("-f".into());
            rendered.push("null".into());
            rendered.push("-".into());
        }
        FfmpegArgument::Probe(path) => {
            rendered.push("-print_format".into());
            rendered.push("json".into());
            rendered.push("-show_format".into());
            rendered.push("-show_streams".into());
            rendered.push(path.as_os_str().to_owned());
        }
    }
}

/// The name of a runtime as yt-dlp's `--js-runtimes` takes it.
pub fn runtime_name(runtime: JsRuntime) -> &'static str {
    match runtime {
        JsRuntime::Deno => "deno",
        JsRuntime::Node => "node",
        JsRuntime::Quickjs => "quickjs",
    }
}

/// The flag with which a tool other than yt-dlp says its version: `--version` for Deno, Node
/// and QuickJS-NG (which prints the version alone), `-version` for FFmpeg and FFprobe. For
/// yt-dlp `--version`.
pub fn version_flag_of(tool: Tool) -> &'static str {
    match tool {
        Tool::YtDlp | Tool::JsRuntime => "--version",
        Tool::Ffmpeg | Tool::Ffprobe => "-version",
    }
}

/// A path as the tool's `-o` takes it: every `%` doubled, since the tool reads the path as a
/// template and `%(` would begin a field.
fn escaped_template(path: &Path) -> OsString {
    let text = path.as_os_str().to_string_lossy();
    OsString::from(text.replace('%', "%%"))
}

/// The environment of a tool at `program`, with `tools_folder` as the one folder it may write:
/// built by `platform-services`, which knows the names of this system
/// (`platform_services::processes::tool_environment`).
pub fn environment_for(program: &Path, tools_folder: &Path) -> Vec<(OsString, OsString)> {
    platform_services::processes::tool_environment(program, tools_folder)
}

/// The folders the environment points a tool at, made before a run: the temporary folder,
/// which the official yt-dlp unpacks itself into at each start, and the folders of a profile.
///
/// # Errors
///
/// If a folder cannot be made.
pub fn make_folders(tools_folder: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(tools_folder.join("tmp"))?;
    std::fs::create_dir_all(tools_folder.join("home").join("AppData").join("Roaming"))?;
    std::fs::create_dir_all(tools_folder.join("home").join("AppData").join("Local"))?;
    Ok(())
}

/// Removes what the tools left in their temporary folder, for a start of the engine, when no
/// tool runs: the official yt-dlp is a PyInstaller program, which unpacks itself into `TEMP`
/// at each start (`_MEI<number>`, about 31 MB) and removes the folder at an orderly end alone;
/// a run the engine ends by force (a pause, a stop, a limit changed, a cap passed, the
/// engine's own end) leaves it behind, which the live check of subphase 8H saw. Nothing of a
/// download is in the folder: a transfer's part file is in the download's own folder. Answers
/// the bytes removed, for the log.
///
/// # Errors
///
/// If the folder is there and cannot be removed, or cannot be made again.
pub fn sweep_temporary(tools_folder: &Path) -> std::io::Result<u64> {
    let temporary = tools_folder.join("tmp");
    let bytes = match std::fs::metadata(&temporary) {
        Ok(metadata) if metadata.is_dir() => bytes_under(&temporary),
        Ok(_) => 0,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(0),
        Err(error) => return Err(error),
    };
    std::fs::remove_dir_all(&temporary)?;
    std::fs::create_dir_all(&temporary)?;
    Ok(bytes)
}

/// The bytes of every file under a folder, as far as it can be read.
fn bytes_under(folder: &Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return 0;
    };
    entries
        .flatten()
        .map(|entry| match entry.metadata() {
            Ok(metadata) if metadata.is_dir() => bytes_under(&entry.path()),
            Ok(metadata) if metadata.is_file() => metadata.len(),
            _ => 0,
        })
        .sum()
}

/// What a run came to: the exit code, where the system says one, the standard output, and the
/// last part of the standard error, with addresses and names of files left out
/// ([`super::output::read_tail`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    pub code: Option<i32>,
    pub stdout: Vec<u8>,
    pub stderr_tail: String,
}

/// Why a run did not come to an outcome.
#[derive(Debug, thiserror::Error)]
pub enum RunError {
    /// The program could not be started: it is not there, or the system refused to run it.
    #[error("the tool could not be started: {0}")]
    NotStarted(#[source] std::io::Error),
    /// The program started, and could not be placed under the engine's control (the job
    /// object of Windows; Phase 9, subphase 9B): it was ended at once. The tool is there; the
    /// run failed.
    #[error("{0}")]
    NotHeld(#[source] std::io::Error),
    #[error("the tool printed more than {limit} bytes")]
    OutputTooLarge { limit: usize },
    #[error("the tool printed nothing for {} s", .0.as_secs())]
    Stalled(Duration),
    #[error("the tool did not end within {} s", .0.as_secs())]
    TimedOut(Duration),
    #[error("the tool's output could not be read: {0}")]
    Output(#[source] std::io::Error),
}

/// Runs a tool to its end: starts it through `starter`, reads its outputs under the run's
/// limits, waits for it, and says what it came to. A run that passes a limit is ended by force
/// and waited for before the error is given.
///
/// # Errors
///
/// [`RunError`]: the tool could not be started, or a limit was passed.
pub async fn execute(starter: &dyn Starter, run: &Run) -> Result<Outcome, RunError> {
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
    let limits = OutputLimits {
        cap: run.limits.output,
        stall: run.limits.stall,
        overall: run.limits.overall,
    };
    let mut reading_stdout = Box::pin(async {
        match stdout {
            Some(reader) => read_capped(reader, limits).await,
            None => Ok(Vec::new()),
        }
    });
    let mut reading_stderr = Box::pin(async {
        match stderr {
            Some(reader) => read_tail(reader, STDERR_TAIL).await,
            None => String::new(),
        }
    });
    // Both outputs are read at once, since a tool that cannot write one blocks on it and goes
    // silent on the other. The standard error's reading ends when its pipe closes: when the
    // tool ends, or when it is ended because a limit of the standard output was passed, which
    // is why the standard output decides and the tail is collected after.
    let mut stderr_tail: Option<String> = None;
    let stdout = std::future::poll_fn(|context| {
        if stderr_tail.is_none()
            && let Poll::Ready(tail) = reading_stderr.as_mut().poll(context)
        {
            stderr_tail = Some(tail);
        }
        reading_stdout.as_mut().poll(context)
    })
    .await;
    match stdout {
        Ok(stdout) => {
            let code = started.wait().await.map_err(RunError::Output)?;
            let stderr_tail = match stderr_tail {
                Some(tail) => tail,
                None => reading_stderr.await,
            };
            Ok(Outcome {
                code,
                stdout,
                stderr_tail,
            })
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

impl RunError {
    /// The error of a start: a program that was started and could not be held is
    /// [`RunError::NotHeld`] (the error carries [`platform_services::NotHeld`]); any other is
    /// [`RunError::NotStarted`].
    pub fn of_a_start(error: std::io::Error) -> Self {
        if error
            .get_ref()
            .is_some_and(|inner| inner.is::<platform_services::NotHeld>())
        {
            Self::NotHeld(error)
        } else {
            Self::NotStarted(error)
        }
    }
}

/// How much of the standard error is kept: its last 64 KiB.
pub const STDERR_TAIL: usize = 64 * 1024;

#[cfg(test)]
mod tests {
    use super::*;

    fn a_run() -> Run {
        Run::new(
            Tool::YtDlp,
            PathBuf::from(r"C:\tools\yt-dlp\2026.12.12\yt-dlp.exe"),
            PathBuf::from(r"C:\Downloads"),
            PathBuf::from(r"C:\tools"),
        )
    }

    fn texts(rendered: &[OsString]) -> Vec<String> {
        rendered
            .iter()
            .map(|argument| argument.to_string_lossy().into_owned())
            .collect()
    }

    /// Every variant, rendered: the fixed flags first, the address last after `--`, no refused
    /// flag anywhere, no control character, and the whole well under 32 KiB.
    #[test]
    fn every_variant_renders_fixed_flags_with_the_address_last_and_none_of_the_refused_flags() {
        let run = a_run()
            .with(Argument::DumpSingleJson)
            .with(Argument::NoPlaylist)
            .with(Argument::FlatPlaylist)
            .with(Argument::PlaylistItems { last: 7_000 })
            .with(Argument::BestPair)
            .with(Argument::Format("137+140".to_owned()))
            .with(Argument::Output(PathBuf::from(
                r"C:\Downloads\100% done\file %(title)s.mp4",
            )))
            .with(Argument::Continue)
            .with(Argument::NoContinue)
            .with(Argument::LimitRate(0))
            .with(Argument::Proxy("http://proxy.example:3128".to_owned()))
            .with(Argument::JsRuntime {
                runtime: JsRuntime::Deno,
                path: PathBuf::from(r"C:\tools\js_runtime\2.9.10\deno.exe"),
            })
            .with(Argument::Progress)
            .for_address("https://media.example/watch?v=--exec");
        let rendered = texts(&run.render());
        assert_eq!(&rendered[..FIXED_FLAGS.len()], FIXED_FLAGS);
        let rest = &rendered[FIXED_FLAGS.len()..];
        assert_eq!(
            rest,
            [
                "--dump-single-json",
                "--no-playlist",
                "--flat-playlist",
                "--playlist-items",
                "1:5000",
                "-f",
                "bestvideo+bestaudio/best",
                "-f",
                "137+140",
                "-o",
                r"C:\Downloads\100%% done\file %%(title)s.mp4",
                "--continue",
                "--no-continue",
                "--limit-rate",
                "1",
                "--proxy",
                "http://proxy.example:3128",
                "--no-js-runtimes",
                "--js-runtimes",
                r"deno:C:\tools\js_runtime\2.9.10\deno.exe",
                "--newline",
                "--progress-template",
                PROGRESS_TEMPLATE,
                "--",
                "https://media.example/watch?v=--exec",
            ]
        );
        // The address is the last argument, and the only one after `--`.
        assert_eq!(
            rendered.iter().position(|word| word == "--"),
            Some(rendered.len() - 2)
        );
        for word in &rendered[..rendered.len() - 1] {
            assert!(!refused_flags().contains(&word.as_str()), "{word}");
            assert!(!word.chars().any(char::is_control), "{word}");
        }
        assert!(rendered.iter().map(String::len).sum::<usize>() < 32 * 1024);
    }

    /// The options the pinned release lists in its `--help`, read once on the machine of the
    /// owner from the release's own program (`tests/fixtures/yt-dlp-2026.12.12-options.txt`):
    /// each spelling that begins an option line.
    fn options_of_the_pinned_release() -> Vec<String> {
        let help = include_str!("../../tests/fixtures/yt-dlp-2026.12.12-options.txt");
        let mut known = Vec::new();
        for line in help.lines() {
            let Some(rest) = line.strip_prefix("    ") else {
                continue;
            };
            if !rest.starts_with('-') {
                continue;
            }
            // The spellings stand before the description, which two spaces or the line's end
            // set off; each spelling may carry the name of its value after one space.
            let spellings = rest.split("  ").next().unwrap_or(rest);
            for spelling in spellings.split(", ") {
                let flag = spelling.split(' ').next().unwrap_or(spelling).trim();
                if flag.starts_with('-') {
                    known.push(flag.to_owned());
                }
            }
        }
        known
    }

    /// Every flag the wrapper renders is one the pinned release knows; a flag it does not know
    /// fails here and not for the user. The spellings this checked at 8C: `--no-remote-components`,
    /// `--color never` (the release lists no `--no-color`), `--no-overwrites` beside
    /// `--continue`, which resumes a `.part` and leaves a finished file alone, and
    /// `--progress-template`, whose unknown numbers the release prints as `NA`.
    #[test]
    fn every_flag_the_wrapper_renders_is_one_the_pinned_release_knows() {
        let known = options_of_the_pinned_release();
        assert!(known.len() > 200, "{}", known.len());
        let run = a_run()
            .with(Argument::DumpSingleJson)
            .with(Argument::NoPlaylist)
            .with(Argument::FlatPlaylist)
            .with(Argument::PlaylistItems { last: 500 })
            .with(Argument::BestPair)
            .with(Argument::Format("137".to_owned()))
            .with(Argument::Output(PathBuf::from(r"C:\Downloads\file.mp4")))
            .with(Argument::Continue)
            .with(Argument::NoContinue)
            .with(Argument::LimitRate(1_000))
            .with(Argument::Proxy("http://proxy.example:3128".to_owned()))
            .with(Argument::JsRuntime {
                runtime: JsRuntime::Node,
                path: PathBuf::from(r"C:\tools\node.exe"),
            })
            .with(Argument::Progress)
            .with(Argument::Version)
            .for_address("https://media.example/watch?v=1");
        for word in texts(&run.render()) {
            if word.starts_with('-') && word != "--" {
                assert!(known.contains(&word), "the pinned release does not list {word}");
            }
        }
        // The flags the wrapper refuses are spelled as the release spells them, where the
        // release lists them; the others are aliases it still reads.
        for listed in [
            "--exec",
            "--netrc-cmd",
            "--cookies-from-browser",
            "--update-to",
            "--remote-components",
            "--ffmpeg-location",
            "--plugin-dirs",
            "--downloader",
            "--paths",
        ] {
            assert!(known.contains(&listed.to_owned()), "{listed}");
            assert!(refused_flags().contains(&listed), "{listed}");
        }
        assert!(!known.contains(&"--no-color".to_owned()));
        assert!(known.contains(&"--color".to_owned()));
    }

    /// What a tool left in the temporary folder is removed at a start, the folder made again
    /// empty, and the bytes removed answered; a tools folder without one is left alone.
    #[test]
    fn the_temporary_folder_of_the_tools_is_swept_and_made_again_empty() {
        let scratch = test_support::scratch_dir();
        let tools = scratch.path().join("tools");
        assert_eq!(sweep_temporary(&tools).unwrap(), 0);
        assert!(!tools.join("tmp").exists());
        make_folders(&tools).unwrap();
        let unpacked = tools.join("tmp").join("_MEI123456");
        std::fs::create_dir_all(unpacked.join("lib")).unwrap();
        std::fs::write(unpacked.join("python.dll"), [7_u8; 3_000]).unwrap();
        std::fs::write(unpacked.join("lib").join("base.pyc"), [8_u8; 500]).unwrap();
        std::fs::write(tools.join("tmp").join("stray.tmp"), [9_u8; 10]).unwrap();
        assert_eq!(sweep_temporary(&tools).unwrap(), 3_510);
        assert!(tools.join("tmp").is_dir());
        assert_eq!(std::fs::read_dir(tools.join("tmp")).unwrap().count(), 0);
        assert!(tools.join("home").is_dir(), "the other folders stay");
    }

    #[test]
    fn asking_for_the_version_renders_the_version_flag_and_nothing_else() {
        assert_eq!(texts(&a_run().with(Argument::Version).render()), ["--version"]);
        let deno = Run::new(
            Tool::JsRuntime,
            PathBuf::from(r"C:\tools\js_runtime\2.9.10\deno.exe"),
            PathBuf::from(r"C:\tools"),
            PathBuf::from(r"C:\tools"),
        )
        .with(Argument::Version);
        assert_eq!(texts(&deno.render()), ["--version"]);
        let ffmpeg = Run::new(
            Tool::Ffmpeg,
            PathBuf::from(r"C:\tools\ffmpeg.exe"),
            PathBuf::from(r"C:\tools"),
            PathBuf::from(r"C:\tools"),
        )
        .with(Argument::Version);
        assert_eq!(texts(&ffmpeg.render()), ["-version"]);
        // The encoders of a copy of FFmpeg (Phase 9, subphase 9A): the banner left out, the
        // list and nothing else; no fixed flag of yt-dlp's before it.
        let encoders = Run::new(
            Tool::Ffmpeg,
            PathBuf::from(r"C:\tools\ffmpeg.exe"),
            PathBuf::from(r"C:\tools"),
            PathBuf::from(r"C:\tools"),
        )
        .with(Argument::Encoders);
        assert_eq!(texts(&encoders.render()), ["-hide_banner", "-encoders"]);
    }

    #[test]
    fn the_environment_is_built_fresh_and_points_the_tool_into_the_tools_folder() {
        use platform_services::processes::TOOL_ENVIRONMENT;

        // Folders of this system's own form, under the folder the test runs in: the test's
        // literal paths of Windows are text on another system, with no folder above the file.
        let tools = std::env::current_dir().unwrap().join("tools");
        let program = tools.join("yt-dlp").join("2026.12.12").join("yt-dlp.exe");
        let run = Run::new(
            Tool::YtDlp,
            program.clone(),
            tools.join("downloads"),
            tools.clone(),
        );
        let environment = run.environment();
        let value = |name: &str| -> Option<String> {
            environment
                .iter()
                .find(|(candidate, _)| candidate == name)
                .map(|(_, value)| value.to_string_lossy().into_owned())
        };
        assert_eq!(
            value(TOOL_ENVIRONMENT.path).map(PathBuf::from),
            Some(program.parent().unwrap().to_path_buf())
        );
        assert_eq!(
            value(TOOL_ENVIRONMENT.home).map(PathBuf::from),
            Some(tools.join("home"))
        );
        for name in TOOL_ENVIRONMENT.temporary {
            assert_eq!(value(name).map(PathBuf::from), Some(tools.join("tmp")), "{name}");
        }
        for (name, fixed) in TOOL_ENVIRONMENT.fixed {
            assert_eq!(value(name).as_deref(), Some(*fixed), "{name}");
        }
        // Nothing of this process's own but what the system needs: not its profile, not its
        // temporary folder, not its path, not its user's name. What the system's variables
        // hold may stand in others of ours (the drive of the system in `HOMEDRIVE`, say), and
        // a value the wrapper fixes may be this process's own as well (`LANG`).
        let system_values: Vec<String> = TOOL_ENVIRONMENT
            .system
            .iter()
            .filter_map(|name| std::env::var(name).ok())
            .collect();
        let fixed_values: Vec<&str> = TOOL_ENVIRONMENT.fixed.iter().map(|(_, value)| *value).collect();
        for (name, ours) in std::env::vars() {
            if TOOL_ENVIRONMENT.system.contains(&name.as_str())
                || ours.is_empty()
                || system_values.contains(&ours)
                || fixed_values.contains(&ours.as_str())
            {
                continue;
            }
            assert!(
                !environment
                    .iter()
                    .any(|(_, theirs)| *theirs == OsString::from(&ours)),
                "{name} of this process reached the tool"
            );
        }
        for name in ["PYTHONPATH", "PATHEXT", "USERNAME", "USER", "LOGNAME"] {
            assert!(value(name).is_none(), "{name}");
        }
        assert!(environment.len() < 12);
    }

    /// A starter that refuses every start: as the system does for a program that is not
    /// there, or for one it started and could not hold under the job object (Phase 9,
    /// subphase 9B; the audit of 9B found the two told apart nowhere).
    struct RefusingStarter(fn() -> std::io::Error);

    impl super::super::starter::Starter for RefusingStarter {
        fn start(
            &self,
            _program: &Path,
            _arguments: &[OsString],
            _environment: &[(OsString, OsString)],
            _working_folder: &Path,
            _restraint: super::super::starter::Restraint,
            _reach: &super::super::starter::Reach,
        ) -> std::io::Result<Box<dyn super::super::starter::Started>> {
            Err((self.0)())
        }
    }

    /// A program that could not be started is a missing tool; one that was started and could
    /// not be held is not: the run failed, and the tool is there.
    #[tokio::test]
    async fn a_tool_that_started_and_could_not_be_held_is_told_from_one_that_is_not_there() {
        let run = a_run();
        let not_there =
            RefusingStarter(|| std::io::Error::new(std::io::ErrorKind::NotFound, "no such program"));
        let ended = execute(&not_there, &run).await;
        assert!(matches!(ended, Err(RunError::NotStarted(_))), "{ended:?}");
        let not_held = RefusingStarter(|| {
            std::io::Error::other(platform_services::NotHeld {
                reason: "access is denied (5)".to_owned(),
            })
        });
        let ended = execute(&not_held, &run).await;
        match ended {
            Err(RunError::NotHeld(error)) => {
                assert_eq!(
                    error.to_string(),
                    "the tool could not be placed under the engine's control (job object): access is denied (5)"
                );
            }
            other => panic!("not told apart: {other:?}"),
        }
        // Any other refusal of a start is a start that failed.
        let refused =
            RefusingStarter(|| std::io::Error::new(std::io::ErrorKind::PermissionDenied, "refused"));
        assert!(matches!(
            execute(&refused, &run).await,
            Err(RunError::NotStarted(_))
        ));
    }

    #[test]
    fn the_refused_flags_are_spelled_as_the_tool_spells_them_and_are_many() {
        let flags = refused_flags();
        assert!(flags.len() >= 30);
        for flag in flags {
            assert!(flag.starts_with('-'), "{flag}");
            assert!(!flag.contains(' '), "{flag}");
        }
        for must_refuse in [
            "--exec",
            "--netrc-cmd",
            "--cookies-from-browser",
            "--update-to",
            "--remote-components",
            "--ffmpeg-location",
        ] {
            assert!(flags.contains(&must_refuse), "{must_refuse}");
        }
    }
}
