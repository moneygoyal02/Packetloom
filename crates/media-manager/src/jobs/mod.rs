//! The jobs of FFmpeg (Phase 9, subphase 9B; docs/phase-9-plan.md, sections 4.4, 4.5, 4.9 and
//! 4.12): how a job's run is built from typed variants, how it is followed while it runs, what
//! FFprobe is asked of its files, and the rule that decides the container of a pair. The line
//! that queues jobs, keeps their record and reports them is the service's
//! (`crates/service-host/src/downloads/jobs.rs`); this is the wrapper's side, which knows the
//! tool and no record.

pub mod operations;
pub mod probe;
pub mod progress;

use std::path::{Path, PathBuf};
use std::time::Duration;

use ipc_protocol::{ResourceMode, Tool};

use crate::media::transfer::{TransferEnd, followed};
use crate::tools::{Argument, FfmpegArgument, Limits, Restraint, Run, RunError, Starter, StreamKind};
pub use operations::{
    AudioContainer, FLAC_FILE, M4A, MKA, MP3_FILE, OPUS_FILE, Operation, OperationOrder, container_of_file,
    container_of_video_conversion, operation_run, source_bit_rate,
};
pub use probe::{FileInfo, ProbeFileError, StreamInfo, StreamType, probe_file, probe_file_run};
pub use progress::JobProgress;

/// The limits of a job: no end set (a transcode of a long recording takes as long as it
/// takes); a stall of 120 s, which is the wrapper's patience for one read of the standard
/// output (a per-read timeout: any byte the tool prints, progress or not, begins it anew, and
/// a tool at work in silence is asked for through `still_working`, section 4.12), and not a
/// clock of parsed progress lines; and 1 MiB kept of a standard output that is no progress,
/// beyond which the run is ended as a flood (the standard error is read apart, its last 64 KiB
/// kept, `STDERR_TAIL`).
pub const JOB_LIMITS: Limits = Limits {
    stall: Duration::from_secs(120),
    overall: None,
    output: 1024 * 1024,
};

/// The threads a job is told to use, and the cap on its processor time, by the mode of the
/// engine (Decision B): Economy one thread and a quarter of the machine, Balanced half the
/// threads and half the machine, Performance every thread and no cap. `processors` is the
/// count of logical processors of this machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Share {
    /// `-threads`: 0 for all.
    pub threads: u32,
    pub restraint: Restraint,
    /// How many jobs run at once.
    pub at_once: usize,
}

impl Share {
    pub fn of(mode: ResourceMode, processors: usize) -> Self {
        let processors = u32::try_from(processors.max(1)).unwrap_or(u32::MAX);
        match mode {
            ResourceMode::Economy => Self {
                threads: 1,
                restraint: Restraint::capped(25),
                at_once: 1,
            },
            ResourceMode::Balanced => Self {
                threads: (processors / 2).max(1),
                restraint: Restraint::capped(50),
                at_once: 2,
            },
            ResourceMode::Performance => Self {
                threads: 0,
                restraint: Restraint::NONE,
                at_once: 3,
            },
        }
    }
}

/// The container a merged pair is written to (section 4.5), decided from the codecs FFprobe
/// reports of the two parts: `mp4` where the picture and the sound are of the codecs it takes,
/// `webm` where they are of the codecs of the web, `mkv` (Matroska, which takes any) otherwise.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Container {
    /// The extension the output is given.
    pub extension: &'static str,
    /// The muxer the tool is told (`-f`).
    pub muxer: &'static str,
    /// Whether the index is moved to the front at the end (`-movflags +faststart`).
    pub faststart: bool,
}

pub const MP4: Container = Container {
    extension: "mp4",
    muxer: "mp4",
    faststart: true,
};
pub const WEBM: Container = Container {
    extension: "webm",
    muxer: "webm",
    faststart: false,
};
pub const MKV: Container = Container {
    extension: "mkv",
    muxer: "matroska",
    faststart: false,
};

/// The container of a pair whose picture is `video_codec` and whose sound is `audio_codec`,
/// by FFmpeg's short names.
pub fn container_of_pair(video_codec: &str, audio_codec: &str) -> Container {
    const MP4_VIDEO: &[&str] = &["h264", "hevc", "av1"];
    const MP4_AUDIO: &[&str] = &["aac", "mp3", "ac3", "eac3", "alac"];
    const WEBM_VIDEO: &[&str] = &["vp8", "vp9", "av1"];
    const WEBM_AUDIO: &[&str] = &["vorbis", "opus"];
    if MP4_VIDEO.contains(&video_codec) && MP4_AUDIO.contains(&audio_codec) {
        MP4
    } else if WEBM_VIDEO.contains(&video_codec) && WEBM_AUDIO.contains(&audio_codec) {
        WEBM
    } else {
        MKV
    }
}

/// What a merge is given: the two parts, where the merged file is written while the job runs,
/// its container, and the share of the mode.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergeOrder {
    /// The video stream, as the transfer left it, whole.
    pub video: PathBuf,
    /// The audio stream, the same.
    pub audio: PathBuf,
    /// Where the job writes: `<output>.part` in the folder of the output (section 4.9).
    pub temp: PathBuf,
    pub container: Container,
    pub share: Share,
}

/// The run of a merge by the FFmpeg at `program`, with its environment built from
/// `tools_folder`, in the folder of the output: the two inputs, the first stream of each
/// mapped, every stream copied, the index to the front for `mp4`, the threads of the mode,
/// progress on the standard output, the muxer named, the temporary file last.
pub fn merge_run(program: &Path, tools_folder: &Path, order: &MergeOrder) -> Run {
    let working_folder = order
        .temp
        .parent()
        .map_or_else(|| tools_folder.to_path_buf(), Path::to_path_buf);
    let mut run = Run::new(
        Tool::Ffmpeg,
        program.to_path_buf(),
        working_folder,
        tools_folder.to_path_buf(),
    )
    .with(Argument::Ffmpeg(FfmpegArgument::Input(order.video.clone())))
    .with(Argument::Ffmpeg(FfmpegArgument::Input(order.audio.clone())))
    .with(Argument::Ffmpeg(FfmpegArgument::Map {
        input: 0,
        kind: StreamKind::Video,
        index: 0,
    }))
    .with(Argument::Ffmpeg(FfmpegArgument::Map {
        input: 1,
        kind: StreamKind::Audio,
        index: 0,
    }))
    .with(Argument::Ffmpeg(FfmpegArgument::CopyAll));
    if order.container.faststart {
        run = run.with(Argument::Ffmpeg(FfmpegArgument::FastStart));
    }
    run.with(Argument::Ffmpeg(FfmpegArgument::Threads(order.share.threads)))
        .with(Argument::Ffmpeg(FfmpegArgument::Progress))
        .with(Argument::Ffmpeg(FfmpegArgument::Muxer(
            order.container.muxer.to_owned(),
        )))
        .with(Argument::Ffmpeg(FfmpegArgument::Output(order.temp.clone())))
        .within(JOB_LIMITS)
        .held_back(order.share.restraint)
}

/// Runs a job to its end: starts the tool through `starter`, hands every block of progress to
/// `on_progress` as its lines arrive, and ends the tool by force when `until` completes (a
/// cancel, the engine's end). A stall of the standard output asks `still_working` before it
/// ends the tool: a job that is writing its output in silence (the trailer of an `mp4`, the
/// opening of an input) is at work all the same (section 4.12).
///
/// # Errors
///
/// [`RunError`]: the tool could not be started, or a limit was passed.
pub async fn run_job<F>(
    starter: &dyn Starter,
    run: &Run,
    mut on_progress: impl FnMut(JobProgress),
    still_working: impl FnMut() -> bool,
    until: F,
) -> Result<TransferEnd, RunError>
where
    F: std::future::Future<Output = ()>,
{
    let mut progress = JobProgress::default();
    followed(
        starter,
        run,
        |line| {
            let taken = progress.take(line);
            // A block ends with its `progress` line: that is when the numbers are whole.
            if taken && line.starts_with(b"progress=") {
                on_progress(progress);
            }
            taken
        },
        still_working,
        until,
    )
    .await
}

/// Whether a job is still at work though it prints nothing (section 4.12): the file it writes
/// grew, or was written to, since the last look. `Watch` remembers the last size and time of
/// modification of `temp_path`; `still_working` says whether either changed.
#[derive(Debug)]
pub struct Watch {
    path: PathBuf,
    size: u64,
    modified: Option<std::time::SystemTime>,
}

impl Watch {
    pub fn of(path: &Path) -> Self {
        let (size, modified) = marks_of(path);
        Self {
            path: path.to_path_buf(),
            size,
            modified,
        }
    }

    /// Whether the file changed since the last look; the look is remembered.
    pub fn still_working(&mut self) -> bool {
        let (size, modified) = marks_of(&self.path);
        let changed = size != self.size || modified != self.modified;
        self.size = size;
        self.modified = modified;
        changed
    }
}

fn marks_of(path: &Path) -> (u64, Option<std::time::SystemTime>) {
    match std::fs::metadata(path) {
        Ok(metadata) => (metadata.len(), metadata.modified().ok()),
        Err(_) => (0, None),
    }
}

/// Why a merged file is not taken as the download's (section 4.9).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotAMerge {
    NoVideoStream,
    NoAudioStream,
    /// The output's duration is further than a second from the longer input's.
    Duration {
        expected: u64,
        found: u64,
    },
}

impl std::fmt::Display for NotAMerge {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoVideoStream => formatter.write_str("the merged file has no video stream"),
            Self::NoAudioStream => formatter.write_str("the merged file has no audio stream"),
            Self::Duration { expected, found } => write!(
                formatter,
                "the merged file lasts {found} s where its inputs last {expected} s"
            ),
        }
    }
}

/// Verifies a merge by what FFprobe says of the output: a video stream and an audio stream
/// present, and the duration within a second of the longer input's, where the inputs state
/// one.
///
/// # Errors
///
/// [`NotAMerge`].
pub fn verify_merge(output: &FileInfo, longer_input: Option<f64>) -> Result<(), NotAMerge> {
    if !output.has(StreamType::Video) {
        return Err(NotAMerge::NoVideoStream);
    }
    if !output.has(StreamType::Audio) {
        return Err(NotAMerge::NoAudioStream);
    }
    if let (Some(expected), Some(found)) = (longer_input, output.duration)
        && (expected - found).abs() > 1.0
    {
        return Err(NotAMerge::Duration {
            expected: expected.round() as u64,
            found: found.round() as u64,
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(rendered: &[std::ffi::OsString]) -> Vec<String> {
        rendered
            .iter()
            .map(|word| word.to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn the_share_of_each_mode_is_as_decision_b_has_it() {
        let economy = Share::of(ResourceMode::Economy, 8);
        assert_eq!(
            (economy.threads, economy.restraint.cap_percent, economy.at_once),
            (1, Some(25), 1)
        );
        let balanced = Share::of(ResourceMode::Balanced, 8);
        assert_eq!(
            (balanced.threads, balanced.restraint.cap_percent, balanced.at_once),
            (4, Some(50), 2)
        );
        assert_eq!(Share::of(ResourceMode::Balanced, 1).threads, 1);
        let performance = Share::of(ResourceMode::Performance, 8);
        assert_eq!(
            (
                performance.threads,
                performance.restraint.cap_percent,
                performance.at_once
            ),
            (0, None, 3)
        );
    }

    #[test]
    fn the_container_of_a_pair_follows_its_codecs() {
        assert_eq!(container_of_pair("h264", "aac"), MP4);
        assert_eq!(container_of_pair("hevc", "eac3"), MP4);
        assert_eq!(container_of_pair("av1", "mp3"), MP4);
        assert_eq!(container_of_pair("vp9", "opus"), WEBM);
        assert_eq!(container_of_pair("vp8", "vorbis"), WEBM);
        assert_eq!(container_of_pair("av1", "opus"), WEBM);
        assert_eq!(container_of_pair("h264", "opus"), MKV);
        assert_eq!(container_of_pair("vp9", "aac"), MKV);
        assert_eq!(container_of_pair("", ""), MKV);
        let with_the_index_in_front: Vec<&str> = [MP4, WEBM, MKV]
            .iter()
            .filter(|container| container.faststart)
            .map(|container| container.extension)
            .collect();
        assert_eq!(with_the_index_in_front, ["mp4"]);
    }

    #[test]
    fn a_merge_is_rendered_with_the_fixed_flags_the_maps_the_copy_and_the_temporary_file_last() {
        // Paths of this system's form, so that the folder of the output is read as the
        // system reads one (the ninety-seventh run of the workflow saw `C:\\Films` read as a
        // name without a folder on Linux).
        let here = std::env::current_dir().unwrap();
        let films = here.join("Films");
        let tools = here.join("tools");
        let order = MergeOrder {
            video: films.join("clip.mp4.video"),
            audio: films.join("clip.mp4.audio"),
            temp: films.join("clip.mp4.part"),
            container: MP4,
            share: Share::of(ResourceMode::Balanced, 8),
        };
        let run = merge_run(
            &tools.join("ffmpeg").join("9.1").join("ffmpeg.exe"),
            &tools,
            &order,
        );
        let path = |file: &Path| file.to_string_lossy().into_owned();
        let (video, audio, temp) = (path(&order.video), path(&order.audio), path(&order.temp));
        assert_eq!(
            texts(&run.render()),
            [
                "-hide_banner",
                "-nostdin",
                "-nostats",
                "-loglevel",
                "error",
                "-y",
                "-i",
                video.as_str(),
                "-i",
                audio.as_str(),
                "-map",
                "0:v:0",
                "-map",
                "1:a:0",
                "-c",
                "copy",
                "-movflags",
                "+faststart",
                "-threads",
                "4",
                "-progress",
                "pipe:1",
                "-stats_period",
                "0.5",
                "-f",
                "mp4",
                temp.as_str()
            ]
        );
        assert_eq!(run.working_folder, films);
        assert_eq!(run.limits, JOB_LIMITS);
        assert_eq!(run.restraint, Restraint::capped(50));
        // No faststart for Matroska, and no cap in Performance.
        let mkv = merge_run(
            &tools.join("ffmpeg.exe"),
            &tools,
            &MergeOrder {
                container: MKV,
                share: Share::of(ResourceMode::Performance, 8),
                ..order.clone()
            },
        );
        let rendered = texts(&mkv.render());
        assert!(!rendered.contains(&"-movflags".to_owned()));
        assert_eq!(rendered[rendered.len() - 3..], ["-f", "matroska", temp.as_str()]);
        assert_eq!(mkv.restraint, Restraint::NONE);
    }

    #[test]
    fn a_merge_is_verified_by_its_streams_and_its_duration() {
        let whole = FileInfo::parse(
            r#"{"streams": [{"codec_type": "video", "codec_name": "h264"}, {"codec_type": "audio", "codec_name": "aac"}],
                "format": {"duration": "61.2"}}"#,
        )
        .unwrap();
        assert_eq!(verify_merge(&whole, Some(61.9)), Ok(()));
        assert_eq!(verify_merge(&whole, None), Ok(()));
        assert_eq!(
            verify_merge(&whole, Some(64.0)),
            Err(NotAMerge::Duration {
                expected: 64,
                found: 61
            })
        );
        let silent =
            FileInfo::parse(r#"{"streams": [{"codec_type": "video", "codec_name": "h264"}]}"#).unwrap();
        assert_eq!(verify_merge(&silent, None), Err(NotAMerge::NoAudioStream));
        let dark = FileInfo::parse(r#"{"streams": [{"codec_type": "audio", "codec_name": "aac"}]}"#).unwrap();
        assert_eq!(verify_merge(&dark, None), Err(NotAMerge::NoVideoStream));
        assert_eq!(
            NotAMerge::Duration {
                expected: 64,
                found: 61
            }
            .to_string(),
            "the merged file lasts 61 s where its inputs last 64 s"
        );
    }

    #[test]
    fn the_watch_of_a_file_says_whether_it_changed_since_the_last_look() {
        let folder = test_support::scratch_dir();
        let path = folder.path().join("out.part");
        let mut watch = Watch::of(&path);
        assert!(!watch.still_working(), "a file that is not there does not change");
        std::fs::write(&path, b"abc").unwrap();
        assert!(watch.still_working());
        assert!(!watch.still_working());
        std::fs::write(&path, b"abcdef").unwrap();
        assert!(watch.still_working());
    }
}
