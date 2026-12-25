//! The operations of the user (Phase 9, subphase 9C; docs/phase-9-plan.md, section 4.6): a
//! remux, the extraction of the sound, a conversion of the sound or of the picture, one
//! chapter of a split, and the thumbnail the service takes from a file, each one run of FFmpeg
//! built from typed variants; and the rules of what a file allows, read from what FFprobe
//! says of it, so that the lists the interface shows are honest by construction.

use std::path::{Path, PathBuf};

use ipc_protocol::{AudioCodec, Tool};

use super::probe::{FileInfo, StreamType};
use super::{Container, JOB_LIMITS, MKV, MP4, Share, WEBM};
use crate::tools::{Argument, FfmpegArgument, H264Encoder, Run, StreamKind};

/// The container the sound is written to, by its codec: `m4a` (the muxer `ipod`) for AAC and
/// ALAC, `opus`, `mp3`, `flac`, and `mka` (Matroska, which takes any) otherwise.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AudioContainer {
    pub extension: &'static str,
    pub muxer: &'static str,
}

pub const M4A: AudioContainer = AudioContainer {
    extension: "m4a",
    muxer: "ipod",
};
pub const OPUS_FILE: AudioContainer = AudioContainer {
    extension: "opus",
    muxer: "opus",
};
pub const MP3_FILE: AudioContainer = AudioContainer {
    extension: "mp3",
    muxer: "mp3",
};
pub const FLAC_FILE: AudioContainer = AudioContainer {
    extension: "flac",
    muxer: "flac",
};
pub const MKA: AudioContainer = AudioContainer {
    extension: "mka",
    muxer: "matroska",
};

impl AudioContainer {
    /// The container of a sound stream of `codec`, by FFmpeg's short name (for an extraction).
    pub fn of_codec(codec: &str) -> Self {
        match codec {
            "aac" | "alac" => M4A,
            "opus" => OPUS_FILE,
            "mp3" => MP3_FILE,
            "flac" => FLAC_FILE,
            _ => MKA,
        }
    }

    /// The container of the sound encoded to `codec` (for a conversion).
    pub const fn of_target(codec: AudioCodec) -> Self {
        match codec {
            AudioCodec::Aac => M4A,
            AudioCodec::Opus => OPUS_FILE,
            AudioCodec::Mp3 => MP3_FILE,
            AudioCodec::Flac => FLAC_FILE,
        }
    }
}

/// The codecs of the picture and of the sound that `mp4` takes, and those that `webm` takes:
/// the rule of a pair (section 4.5), held for a remux and a conversion too.
const MP4_VIDEO: &[&str] = &["h264", "hevc", "av1"];
const MP4_AUDIO: &[&str] = &["aac", "mp3", "ac3", "eac3", "alac"];
const WEBM_VIDEO: &[&str] = &["vp8", "vp9", "av1"];
const WEBM_AUDIO: &[&str] = &["vorbis", "opus"];

impl Container {
    /// The container of the vocabulary as the wrapper knows it.
    pub const fn of_protocol(container: ipc_protocol::Container) -> Self {
        match container {
            ipc_protocol::Container::Mp4 => MP4,
            ipc_protocol::Container::Mkv => MKV,
            ipc_protocol::Container::Webm => WEBM,
        }
    }

    /// The container as the vocabulary names it.
    pub fn protocol(self) -> ipc_protocol::Container {
        match self.extension {
            "mp4" => ipc_protocol::Container::Mp4,
            "webm" => ipc_protocol::Container::Webm,
            _ => ipc_protocol::Container::Mkv,
        }
    }

    /// Whether the container takes every stream of picture and sound of the file, as
    /// FFprobe reads them (a stream of another kind is left out of a remux).
    pub fn takes(self, info: &FileInfo) -> bool {
        let (video, audio): (&[&str], &[&str]) = match self.extension {
            "mp4" => (MP4_VIDEO, MP4_AUDIO),
            "webm" => (WEBM_VIDEO, WEBM_AUDIO),
            _ => return true,
        };
        info.streams.iter().all(|stream| match stream.kind {
            StreamType::Video => video.contains(&stream.codec.as_str()),
            StreamType::Audio => audio.contains(&stream.codec.as_str()),
            StreamType::Other => true,
        })
    }
}

/// The container a file is in now, by the format name FFprobe gives and the file's ending:
/// `mp4` for the family of MP4, `webm` for a Matroska file named `.webm`, `mkv` for any other
/// Matroska file; nothing for a container that is none of the three.
pub fn container_of_file(format_name: &str, extension: Option<&str>) -> Option<Container> {
    let names: Vec<&str> = format_name.split(',').map(str::trim).collect();
    if names.contains(&"mp4") || names.contains(&"mov") {
        Some(MP4)
    } else if names.contains(&"matroska") || names.contains(&"webm") {
        Some(
            if extension.is_some_and(|ending| ending.eq_ignore_ascii_case("webm")) {
                WEBM
            } else {
                MKV
            },
        )
    } else {
        None
    }
}

/// The container a conversion of the picture to H.264 is written to, its sound copied: `mp4`
/// where the sound is of a codec `mp4` takes, or there is none; `mkv` otherwise, so that
/// `-c:a copy` holds for every source.
pub fn container_of_video_conversion(info: &FileInfo) -> Container {
    let sound_fits = info
        .streams
        .iter()
        .filter(|stream| stream.kind == StreamType::Audio)
        .all(|stream| MP4_AUDIO.contains(&stream.codec.as_str()));
    if sound_fits { MP4 } else { MKV }
}

/// The bit rate of the source's picture, in bits a second, for `libopenh264` (the owner's
/// note for 9C): the video stream's own where FFprobe states it; else the file's rate less the
/// sound's where both are stated; else a usual rate for the picture's height (4K 20 Mbit/s,
/// 1440p 12, 1080p 6, 720p 3, 480p 1.5, less 0.8).
pub fn source_bit_rate(info: &FileInfo) -> u64 {
    let video = info.first(StreamType::Video);
    if let Some(rate) = video.and_then(|stream| stream.bit_rate)
        && rate > 0
    {
        return rate;
    }
    if let Some(whole) = info.bit_rate
        && whole > 0
    {
        // Summed without overflow: the rates are numbers FFprobe printed of a file of the
        // user's, and a hostile file could print anything.
        let sound: u64 = info
            .streams
            .iter()
            .filter(|stream| stream.kind == StreamType::Audio)
            .filter_map(|stream| stream.bit_rate)
            .fold(0, u64::saturating_add);
        if whole > sound {
            return whole - sound;
        }
    }
    match video.and_then(|stream| stream.height).unwrap_or(0) {
        height if height >= 2160 => 20_000_000,
        height if height >= 1440 => 12_000_000,
        height if height >= 1080 => 6_000_000,
        height if height >= 720 => 3_000_000,
        height if height >= 480 => 1_500_000,
        _ => 800_000,
    }
}

/// What a job of the user's does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Operation {
    /// The file put into another container by stream copy, its picture and its sound.
    Remux(Container),
    /// The first sound stream taken out of the file by stream copy, into its codec's container.
    ExtractAudio(AudioContainer),
    /// The first sound stream encoded anew: the encoder by the name FFmpeg lists it under, the
    /// bit rate in kilobits a second (none for `flac`), the container of the codec.
    ConvertAudio {
        encoder: String,
        kbps: Option<u32>,
        container: AudioContainer,
    },
    /// The first picture stream encoded to H.264, the sound copied, into `container`.
    ConvertVideo {
        encoder: H264Encoder,
        quality: u32,
        source_bit_rate: u64,
        container: Container,
    },
    /// One chapter cut out by stream copy: from `start` for `length` seconds (to the end
    /// where there is no length), into the file's own container.
    Chapter {
        start: u64,
        length: Option<u64>,
        muxer: &'static str,
    },
    /// One frame of the picture at `at` seconds, 320 wide, as a JPEG, for the cache.
    Thumbnail { at: u64 },
}

/// What a job of the user's is given: the file, where the job writes, what it does, and the
/// share of the mode.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OperationOrder {
    pub input: PathBuf,
    /// Where the job writes: `<output>.part` beside the output (section 4.9).
    pub temp: PathBuf,
    pub operation: Operation,
    pub share: Share,
}

/// The run of an operation by the FFmpeg at `program`, with its environment built from
/// `tools_folder`, in the folder of the output: the fixed flags, the input with its seek for a
/// chapter, the maps and the codecs of the operation, the threads of the mode, progress on
/// the standard output, the muxer named, the temporary file last.
pub fn operation_run(program: &Path, tools_folder: &Path, order: &OperationOrder) -> Run {
    use FfmpegArgument as F;
    let working_folder = order
        .temp
        .parent()
        .map_or_else(|| tools_folder.to_path_buf(), Path::to_path_buf);
    let mut arguments: Vec<F> = Vec::new();
    let mut with = |argument: F| arguments.push(argument);
    let muxer: String = match &order.operation {
        Operation::Remux(container) => {
            with(F::Input(order.input.clone()));
            with(F::MapEvery(StreamKind::Video));
            with(F::MapEvery(StreamKind::Audio));
            with(F::CopyAll);
            if container.faststart {
                with(F::FastStart);
            }
            container.muxer.to_owned()
        }
        Operation::ExtractAudio(container) => {
            with(F::Input(order.input.clone()));
            with(F::Map {
                input: 0,
                kind: StreamKind::Audio,
                index: 0,
            });
            with(F::NoVideo);
            with(F::CopyAudio);
            container.muxer.to_owned()
        }
        Operation::ConvertAudio {
            encoder,
            kbps,
            container,
        } => {
            with(F::Input(order.input.clone()));
            with(F::Map {
                input: 0,
                kind: StreamKind::Audio,
                index: 0,
            });
            with(F::NoVideo);
            with(F::AudioEncoder(encoder.clone()));
            if let Some(kbps) = kbps {
                with(F::AudioBitRate(*kbps));
            }
            if encoder == "libopus" {
                with(F::VariableBitRate);
            }
            container.muxer.to_owned()
        }
        Operation::ConvertVideo {
            encoder,
            quality,
            source_bit_rate,
            container,
        } => {
            with(F::Input(order.input.clone()));
            with(F::Map {
                input: 0,
                kind: StreamKind::Video,
                index: 0,
            });
            with(F::MapEvery(StreamKind::Audio));
            with(F::VideoEncoder(encoder.name().to_owned()));
            with(F::H264Quality {
                encoder: *encoder,
                quality: *quality,
                source_bit_rate: *source_bit_rate,
            });
            with(F::CopyAudio);
            if container.faststart {
                with(F::FastStart);
            }
            container.muxer.to_owned()
        }
        Operation::Chapter { start, length, muxer } => {
            with(F::Seek(*start));
            if let Some(length) = length {
                with(F::Length(*length));
            }
            with(F::Input(order.input.clone()));
            with(F::MapEvery(StreamKind::Video));
            with(F::MapEvery(StreamKind::Audio));
            with(F::CopyAll);
            with(F::AvoidNegativeTimestamps);
            if *muxer == MP4.muxer {
                with(F::FastStart);
            }
            (*muxer).to_owned()
        }
        Operation::Thumbnail { at } => {
            with(F::Seek(*at));
            with(F::Input(order.input.clone()));
            with(F::Map {
                input: 0,
                kind: StreamKind::Video,
                index: 0,
            });
            with(F::Frames(1));
            with(F::ScaleWidth(320));
            with(F::VideoEncoder("mjpeg".to_owned()));
            with(F::JpegQuality(4));
            "image2".to_owned()
        }
    };
    with(F::Threads(order.share.threads));
    with(F::Progress);
    with(F::Muxer(muxer));
    with(F::Output(order.temp.clone()));
    arguments
        .into_iter()
        .fold(
            Run::new(
                Tool::Ffmpeg,
                program.to_path_buf(),
                working_folder,
                tools_folder.to_path_buf(),
            ),
            |run, argument| run.with(Argument::Ffmpeg(argument)),
        )
        .within(JOB_LIMITS)
        .held_back(order.share.restraint)
}

#[cfg(test)]
mod tests {
    use ipc_protocol::ResourceMode;

    use super::super::probe::StreamInfo;
    use super::*;

    fn texts(words: &[std::ffi::OsString]) -> Vec<String> {
        words
            .iter()
            .map(|word| word.to_string_lossy().into_owned())
            .collect()
    }

    fn stream(kind: StreamType, codec: &str, bit_rate: Option<u64>, height: Option<u64>) -> StreamInfo {
        StreamInfo {
            index: 0,
            kind,
            codec: codec.to_owned(),
            bit_rate,
            width: None,
            height,
        }
    }

    fn file(streams: Vec<StreamInfo>, format_name: &str, bit_rate: Option<u64>) -> FileInfo {
        FileInfo {
            duration: Some(100.0),
            format_name: format_name.to_owned(),
            bit_rate,
            streams,
        }
    }

    #[test]
    fn the_container_of_a_file_and_what_each_container_takes() {
        assert_eq!(
            container_of_file("mov,mp4,m4a,3gp,3g2,mj2", Some("mp4")),
            Some(MP4)
        );
        assert_eq!(container_of_file("matroska,webm", Some("mkv")), Some(MKV));
        assert_eq!(container_of_file("matroska,webm", Some("webm")), Some(WEBM));
        assert_eq!(container_of_file("matroska,webm", None), Some(MKV));
        assert_eq!(container_of_file("ogg", Some("ogv")), None);
        let h264_aac = file(
            vec![
                stream(StreamType::Video, "h264", None, None),
                stream(StreamType::Audio, "aac", None, None),
            ],
            "matroska,webm",
            None,
        );
        assert!(MP4.takes(&h264_aac) && MKV.takes(&h264_aac) && !WEBM.takes(&h264_aac));
        let vp9_opus = file(
            vec![
                stream(StreamType::Video, "vp9", None, None),
                stream(StreamType::Audio, "opus", None, None),
                stream(StreamType::Other, "webvtt", None, None),
            ],
            "matroska,webm",
            None,
        );
        assert!(WEBM.takes(&vp9_opus) && MKV.takes(&vp9_opus) && !MP4.takes(&vp9_opus));
        assert_eq!(container_of_video_conversion(&h264_aac), MP4);
        assert_eq!(container_of_video_conversion(&vp9_opus), MKV);
        assert_eq!(AudioContainer::of_codec("aac"), M4A);
        assert_eq!(AudioContainer::of_codec("vorbis"), MKA);
        assert_eq!(AudioContainer::of_target(AudioCodec::Opus), OPUS_FILE);
        assert_eq!(MP4.protocol(), ipc_protocol::Container::Mp4);
        assert_eq!(Container::of_protocol(ipc_protocol::Container::Webm), WEBM);
    }

    /// The rate of the picture: the stream's own, else the file's less the sound's, else a
    /// usual rate for the height.
    #[test]
    fn the_rate_of_the_source_is_the_streams_own_or_a_fallback() {
        let stated = file(
            vec![stream(StreamType::Video, "h264", Some(4_000_000), Some(1080))],
            "mov,mp4",
            Some(5_000_000),
        );
        assert_eq!(source_bit_rate(&stated), 4_000_000);
        let less_the_sound = file(
            vec![
                stream(StreamType::Video, "h264", None, Some(1080)),
                stream(StreamType::Audio, "aac", Some(128_000), None),
            ],
            "mov,mp4",
            Some(5_128_000),
        );
        assert_eq!(source_bit_rate(&less_the_sound), 5_000_000);
        let by_height = file(
            vec![stream(StreamType::Video, "h264", None, Some(720))],
            "mov,mp4",
            None,
        );
        assert_eq!(source_bit_rate(&by_height), 3_000_000);
        let tiny = file(
            vec![stream(StreamType::Video, "h264", None, None)],
            "mov,mp4",
            None,
        );
        assert_eq!(source_bit_rate(&tiny), 800_000);
    }

    #[test]
    fn every_operation_is_rendered_with_its_maps_its_codecs_and_the_temporary_file_last() {
        let here = std::env::current_dir().unwrap();
        let input = here.join("Films").join("clip.mkv");
        let temp = here.join("Films").join("clip.mp4.part");
        let tools = here.join("tools");
        let program = tools.join("ffmpeg.exe");
        let order = |operation: Operation| OperationOrder {
            input: input.clone(),
            temp: temp.clone(),
            operation,
            share: Share::of(ResourceMode::Balanced, 8),
        };
        let input_text = input.to_string_lossy().into_owned();
        let temp_text = temp.to_string_lossy().into_owned();
        let tail = |rendered: &[String], from: usize| rendered[from..].to_vec();

        let remux = texts(&operation_run(&program, &tools, &order(Operation::Remux(MP4))).render());
        assert_eq!(
            tail(&remux, 6),
            [
                "-i",
                &input_text,
                "-map",
                "0:v?",
                "-map",
                "0:a?",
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
                &temp_text
            ]
        );
        let extract = texts(&operation_run(&program, &tools, &order(Operation::ExtractAudio(M4A))).render());
        assert_eq!(
            tail(&extract, 6),
            [
                "-i",
                &input_text,
                "-map",
                "0:a:0",
                "-vn",
                "-c:a",
                "copy",
                "-threads",
                "4",
                "-progress",
                "pipe:1",
                "-stats_period",
                "0.5",
                "-f",
                "ipod",
                &temp_text
            ]
        );
        let opus = texts(
            &operation_run(
                &program,
                &tools,
                &order(Operation::ConvertAudio {
                    encoder: "libopus".to_owned(),
                    kbps: Some(96),
                    container: OPUS_FILE,
                }),
            )
            .render(),
        );
        assert_eq!(
            tail(&opus, 6),
            [
                "-i",
                &input_text,
                "-map",
                "0:a:0",
                "-vn",
                "-c:a",
                "libopus",
                "-b:a",
                "96k",
                "-vbr",
                "on",
                "-threads",
                "4",
                "-progress",
                "pipe:1",
                "-stats_period",
                "0.5",
                "-f",
                "opus",
                &temp_text
            ]
        );
        let flac = texts(
            &operation_run(
                &program,
                &tools,
                &order(Operation::ConvertAudio {
                    encoder: "flac".to_owned(),
                    kbps: None,
                    container: FLAC_FILE,
                }),
            )
            .render(),
        );
        assert!(!flac.contains(&"-b:a".to_owned()) && flac.contains(&"flac".to_owned()));
        let video = texts(
            &operation_run(
                &program,
                &tools,
                &order(Operation::ConvertVideo {
                    encoder: H264Encoder::OpenH264,
                    quality: 29,
                    source_bit_rate: 4_000_000,
                    container: MP4,
                }),
            )
            .render(),
        );
        assert_eq!(
            tail(&video, 6),
            [
                "-i",
                &input_text,
                "-map",
                "0:v:0",
                "-map",
                "0:a?",
                "-c:v",
                "libopenh264",
                "-rc_mode",
                "quality",
                "-b:v",
                "2000000",
                "-c:a",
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
                &temp_text
            ]
        );
        for (encoder, flags) in [
            (H264Encoder::X264, vec!["-crf", "23"]),
            (H264Encoder::Nvenc, vec!["-rc", "vbr", "-cq", "23", "-b:v", "0"]),
            (H264Encoder::Qsv, vec!["-global_quality", "23"]),
            (
                H264Encoder::Amf,
                vec!["-rc", "cqp", "-qp_i", "23", "-qp_p", "23", "-qp_b", "23"],
            ),
            (
                H264Encoder::Mf,
                vec!["-rate_control", "quality", "-quality", "55"],
            ),
        ] {
            let rendered = texts(
                &operation_run(
                    &program,
                    &tools,
                    &order(Operation::ConvertVideo {
                        encoder,
                        quality: 23,
                        source_bit_rate: 1,
                        container: MKV,
                    }),
                )
                .render(),
            );
            let at = rendered.iter().position(|word| word == encoder.name()).unwrap();
            assert_eq!(&rendered[at + 1..at + 1 + flags.len()], flags, "{encoder:?}");
            assert!(rendered.ends_with(&["-f".to_owned(), "matroska".to_owned(), temp_text.clone()]));
            assert!(!rendered.contains(&"-movflags".to_owned()));
        }
        let chapter = texts(
            &operation_run(
                &program,
                &tools,
                &order(Operation::Chapter {
                    start: 90,
                    length: Some(30),
                    muxer: "matroska",
                }),
            )
            .render(),
        );
        assert_eq!(
            tail(&chapter, 6),
            [
                "-ss",
                "90",
                "-t",
                "30",
                "-i",
                &input_text,
                "-map",
                "0:v?",
                "-map",
                "0:a?",
                "-c",
                "copy",
                "-avoid_negative_ts",
                "make_zero",
                "-threads",
                "4",
                "-progress",
                "pipe:1",
                "-stats_period",
                "0.5",
                "-f",
                "matroska",
                &temp_text
            ]
        );
        let last_chapter = texts(
            &operation_run(
                &program,
                &tools,
                &order(Operation::Chapter {
                    start: 120,
                    length: None,
                    muxer: "mp4",
                }),
            )
            .render(),
        );
        assert!(!last_chapter.contains(&"-t".to_owned()) && last_chapter.contains(&"+faststart".to_owned()));
        let thumbnail =
            texts(&operation_run(&program, &tools, &order(Operation::Thumbnail { at: 10 })).render());
        assert_eq!(
            tail(&thumbnail, 6),
            [
                "-ss",
                "10",
                "-i",
                &input_text,
                "-map",
                "0:v:0",
                "-frames:v",
                "1",
                "-vf",
                "scale=320:-2",
                "-c:v",
                "mjpeg",
                "-q:v",
                "4",
                "-threads",
                "4",
                "-progress",
                "pipe:1",
                "-stats_period",
                "0.5",
                "-f",
                "image2",
                &temp_text
            ]
        );
        let run = operation_run(&program, &tools, &order(Operation::Remux(WEBM)));
        assert_eq!(run.working_folder, here.join("Films"));
        assert_eq!(run.limits, JOB_LIMITS);
    }
}
