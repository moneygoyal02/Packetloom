//! The operations of the user on a completed download (Phase 9, subphase 9C;
//! docs/phase-9-plan.md, sections 4.2, 4.6, 4.9 and 4.11): `media.operations`, which says
//! what the copy of FFmpeg in use can do with the file and the name each output would be
//! given, and `media.convert`, which queues one of them as a job of the line
//! ([`super::jobs`]); and the thumbnail the service takes from a file for the details of a
//! download whose source named no picture.
//!
//! - **What is offered is honest by construction**: read from what FFprobe says of the file
//!   (its streams and their codecs, its container, its duration), from the encoders the copy
//!   lists, from the H.264 encoder that passed the probe, and from the chapters on record.
//! - **The names** (section 4.9): the stem of the source with the new ending; where that is
//!   the source's own name, the operation's word in brackets (`film (remux).mp4`, `song
//!   (aac).m4a`); a split into the folder named after the stem (`<stem> (chapters)` where the
//!   file has no ending and the stem is its own name). A name of the user's own is judged by
//!   the sanitiser of the downloads and refused where that would alter it (a drive's prefix,
//!   a name the file system reserves, a dot or a space at the end), so that nothing of the
//!   request reaches the file system as a path (the audit of 9C, B1). A name that is taken by
//!   the time the job ends is given the next free number (`free_name`); the source is never
//!   deleted, moved or written to.
//! - **One job a download** (section 4.11): a conversion for a download whose job is queued
//!   or running is refused as `job_active`, naming the job; a thumbnail job counts for nothing
//!   here.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use ipc_protocol::{
    AudioCodec, AudioOffer, DownloadState, ErrorBody, ErrorCode, ExtractOffer, JobKind, MediaConvertParams,
    MediaOperation, MediaOperations, MediaOperationsParams, RemuxOffer, SplitOffer, Tool, VideoOffer,
};
use media_manager::jobs::{
    AudioContainer, Container, FileInfo, MKV, MP4, Operation, StreamType, WEBM, container_of_file,
    container_of_video_conversion, source_bit_rate,
};
use media_manager::tools::{Encoders, H264Encoder, Inventory};
use serde_json::{Value, json};
use storage::{Database, DownloadRow};

use super::jobs::{Cut, Line, OperationWork, What, job_active, stream_facts};
use super::media::chapters_of;
use super::{Faults, Service, encode, number};
use crate::router::Responder;

/// The bit rate of the sound where the request names none, in kilobits a second, and the
/// quality of the picture where it names none (`api.md` §1.27).
pub(super) const USUAL_AUDIO_KBPS: u32 = 128;
pub(super) const USUAL_VIDEO_QUALITY: u32 = 23;

/// What the file allows, and with what: read once for both words.
pub(super) struct Facts {
    pub(super) row: DownloadRow,
    pub(super) file: PathBuf,
    pub(super) info: FileInfo,
    pub(super) encoders: Encoders,
    pub(super) h264: Option<H264Encoder>,
    pub(super) chapters: Vec<ipc_protocol::MediaChapter>,
    pub(super) ffmpeg: PathBuf,
    pub(super) tools_folder: PathBuf,
}

/// The offers for a file, each with the name its output would be given (section 4.6): a
/// remux into each container the file is not in that takes its streams; the extraction of the
/// sound into its codec's container; a conversion of the sound to each codec whose encoder
/// the copy has; a conversion of the picture to H.264 where an encoder passed the probe; a
/// split where chapters are on record.
pub(super) fn offers(
    name: &str,
    info: &FileInfo,
    encoders: &Encoders,
    h264: Option<H264Encoder>,
    chapters: usize,
) -> MediaOperations {
    let has_video = info.has(StreamType::Video);
    let has_audio = info.has(StreamType::Audio);
    let now = container_of_file(&info.format_name, extension_of(name));
    let remux = [MP4, MKV, WEBM]
        .into_iter()
        .filter(|container| Some(*container) != now && container.takes(info))
        .filter(|_| has_video || has_audio)
        .map(|container| RemuxOffer {
            container: container.protocol(),
            name: output_name(name, container.extension, "remux"),
        })
        .collect();
    let extract_audio = info.first(StreamType::Audio).map(|stream| {
        let container = AudioContainer::of_codec(&stream.codec);
        ExtractOffer {
            extension: container.extension.to_owned(),
            name: output_name(name, container.extension, "audio"),
        }
    });
    let audio = if has_audio {
        encoders
            .audio_codecs()
            .into_iter()
            .map(|codec| AudioOffer {
                codec,
                name: output_name(name, AudioContainer::of_target(codec).extension, codec.as_str()),
            })
            .collect()
    } else {
        Vec::new()
    };
    let video = match (has_video, h264) {
        (true, Some(encoder)) => Some(VideoOffer {
            encoder: encoder.name().to_owned(),
            name: output_name(name, container_of_video_conversion(info).extension, "h264"),
        }),
        _ => None,
    };
    let split = (chapters > 0 && (has_video || has_audio)).then(|| SplitOffer {
        chapters: chapters as u64,
        folder: split_folder_name(name),
    });
    MediaOperations {
        remux,
        extract_audio,
        audio,
        video,
        split,
    }
}

/// The name an output is given (section 4.9): the stem of the source with `extension`; where
/// that is the source's own name, the stem with `word` in brackets and the extension.
pub(super) fn output_name(source: &str, extension: &str, word: &str) -> String {
    let stem = stem_of(source);
    let plain = format!("{stem}.{extension}");
    if plain.eq_ignore_ascii_case(source) {
        format!("{stem} ({word}).{extension}")
    } else {
        plain
    }
}

/// The name without its ending; the whole name where it has none.
fn stem_of(name: &str) -> String {
    match name.rsplit_once('.') {
        Some((stem, ending)) if !stem.is_empty() && !ending.is_empty() && !ending.contains(' ') => {
            stem.to_owned()
        }
        _ => name.to_owned(),
    }
}

/// The folder a split goes into: the stem of the source; where the file has no ending, so
/// that the stem is the file's own name, `<stem> (chapters)`, since a folder cannot take the
/// name of a file beside it (the audit of 9C, M-b).
fn split_folder_name(name: &str) -> String {
    let stem = stem_of(name);
    if stem.eq_ignore_ascii_case(name) {
        format!("{stem} (chapters)")
    } else {
        stem
    }
}

/// The name the output is given: the user's own where one was given, else `proposed`. A name
/// of the user's is judged by the sanitiser of the downloads (`download_engine::naming`), the
/// one judge of what a file name may be: a name the sanitiser would alter (a drive's prefix,
/// a name the file system reserves such as `NUL.mp4` or `CON`, a dot or a space at the end,
/// a space at the start, a character some system does not allow) is refused as `bad_request`
/// with what the sanitiser would make of it, never changed in silence; so is the source's
/// own name, which the output can never take (the audit of 9C, B1).
fn chosen_output_name(given: Option<&str>, proposed: String, source: &str) -> Result<String, ErrorBody> {
    let chosen = match given {
        Some(given) => match download_engine::naming::sanitise(given) {
            Some(clean) if clean == given => clean,
            Some(clean) => {
                return Err(refused(
                    ErrorCode::BadRequest,
                    format!(
                        "output_name: the file system does not take {given:?} as it is; {clean:?} would be taken"
                    ),
                ));
            }
            None => {
                return Err(refused(
                    ErrorCode::BadRequest,
                    format!("output_name: nothing of {given:?} can be a file name"),
                ));
            }
        },
        None => proposed,
    };
    if chosen.eq_ignore_ascii_case(source) {
        return Err(refused(
            ErrorCode::BadRequest,
            format!("output_name: the output cannot take the name of the file itself, {source:?}"),
        ));
    }
    Ok(chosen)
}

fn extension_of(name: &str) -> Option<&str> {
    match name.rsplit_once('.') {
        Some((stem, ending)) if !stem.is_empty() && !ending.is_empty() => Some(ending),
        _ => None,
    }
}

/// The file name of one chapter of a split: its number, two digits at least, and its title
/// through the sanitiser, with the file's ending.
pub(super) fn chapter_name(position: usize, title: Option<&str>, extension: &str) -> String {
    let number = format!("{:02}", position + 1);
    let title = title
        .and_then(download_engine::naming::sanitise)
        .filter(|title| !title.is_empty());
    match title {
        Some(title) => format!("{number} - {title}.{extension}"),
        None => format!("{number}.{extension}"),
    }
}

/// Why a conversion is not queued: the refusal, under the code of the vocabulary.
fn refused(code: ErrorCode, words: impl Into<String>) -> ErrorBody {
    ErrorBody::new(code, words)
}

/// The job `media.convert` asks for, judged against what the file allows (`refused` with
/// `operation_unavailable`, `no_chapters`, `bad_request`), with its name, its options for
/// the record and what FFmpeg is to do.
pub(super) fn work_of(params: &MediaConvertParams, facts: &Facts) -> Result<OperationWork, ErrorBody> {
    let name = facts.row.file_name.as_str();
    let folder = Path::new(&facts.row.destination);
    let info = &facts.info;
    let has_video = info.has(StreamType::Video);
    let has_audio = info.has(StreamType::Audio);
    let (kind, what, proposed, options): (JobKind, What, String, Value) = match params.operation {
        MediaOperation::Remux => {
            let container = Container::of_protocol(params.container.unwrap_or(ipc_protocol::Container::Mkv));
            if !(has_video || has_audio) {
                return Err(refused(
                    ErrorCode::OperationUnavailable,
                    "the file has no picture and no sound to remux",
                ));
            }
            if Some(container) == container_of_file(&info.format_name, extension_of(name)) {
                return Err(refused(
                    ErrorCode::OperationUnavailable,
                    format!("the file is in {} already", container.extension),
                ));
            }
            if !container.takes(info) {
                return Err(refused(
                    ErrorCode::OperationUnavailable,
                    format!("{} does not take the codecs of the file", container.extension),
                ));
            }
            (
                JobKind::Remux,
                What::One(Operation::Remux(container)),
                output_name(name, container.extension, "remux"),
                json!({ "operation": "remux", "container": container.extension }),
            )
        }
        MediaOperation::ExtractAudio => {
            let Some(sound) = info.first(StreamType::Audio) else {
                return Err(refused(
                    ErrorCode::OperationUnavailable,
                    "the file has no sound to extract",
                ));
            };
            let container = AudioContainer::of_codec(&sound.codec);
            (
                JobKind::Remux,
                What::One(Operation::ExtractAudio(container)),
                output_name(name, container.extension, "audio"),
                json!({ "operation": "extract_audio", "codec": sound.codec, "container": container.extension }),
            )
        }
        MediaOperation::Convert => match (params.audio_codec, params.video_codec) {
            (Some(codec), None) => {
                if !has_audio {
                    return Err(refused(
                        ErrorCode::OperationUnavailable,
                        "the file has no sound to convert",
                    ));
                }
                let Some(encoder) = facts.encoders.audio_encoder(codec) else {
                    return Err(refused(
                        ErrorCode::OperationUnavailable,
                        format!("the copy of FFmpeg in use has no encoder for {codec}"),
                    ));
                };
                let container = AudioContainer::of_target(codec);
                let kbps = match codec {
                    AudioCodec::Flac => None,
                    _ => Some(params.quality.unwrap_or(USUAL_AUDIO_KBPS)),
                };
                (
                    JobKind::Convert,
                    What::One(Operation::ConvertAudio {
                        encoder: encoder.to_owned(),
                        kbps,
                        container,
                    }),
                    output_name(name, container.extension, codec.as_str()),
                    json!({ "operation": "convert", "audio_codec": codec.as_str(), "encoder": encoder, "kbps": kbps }),
                )
            }
            (None, Some(_)) => {
                if !has_video {
                    return Err(refused(
                        ErrorCode::OperationUnavailable,
                        "the file has no picture to convert",
                    ));
                }
                let Some(encoder) = facts.h264 else {
                    return Err(refused(
                        ErrorCode::OperationUnavailable,
                        "no H.264 encoder of the copy of FFmpeg in use works on this machine",
                    ));
                };
                let container = container_of_video_conversion(info);
                let quality = params.quality.unwrap_or(USUAL_VIDEO_QUALITY);
                let rate = source_bit_rate(info);
                (
                    JobKind::Convert,
                    What::One(Operation::ConvertVideo {
                        encoder,
                        quality,
                        source_bit_rate: rate,
                        container,
                    }),
                    output_name(name, container.extension, "h264"),
                    json!({
                        "operation": "convert", "video_codec": "h264", "encoder": encoder.name(),
                        "quality": quality, "source_bit_rate": rate, "container": container.extension
                    }),
                )
            }
            // The protocol refused both and neither before this.
            _ => {
                return Err(refused(
                    ErrorCode::BadRequest,
                    "a conversion takes audio_codec or video_codec",
                ));
            }
        },
        MediaOperation::SplitChapters => {
            if facts.chapters.is_empty() {
                return Err(refused(
                    ErrorCode::NoChapters,
                    "the record holds no chapters of this file",
                ));
            }
            if !(has_video || has_audio) {
                return Err(refused(
                    ErrorCode::OperationUnavailable,
                    "the file has no picture and no sound to split",
                ));
            }
            // Into the file's own container, by its muxer; a file of another container goes
            // into Matroska, which takes any codec.
            let container = container_of_file(&info.format_name, extension_of(name)).unwrap_or(MKV);
            let extension = container.extension;
            let chapters: Vec<Cut> = facts
                .chapters
                .iter()
                .enumerate()
                .map(|(position, chapter)| Cut {
                    start: chapter.start,
                    length: chapter
                        .end
                        .filter(|end| *end > chapter.start)
                        .map(|end| end - chapter.start),
                    name: chapter_name(position, chapter.title.as_deref(), extension),
                })
                .collect();
            let count = chapters.len();
            (
                JobKind::Split,
                What::Split {
                    muxer: container.muxer,
                    chapters,
                },
                split_folder_name(name),
                json!({ "operation": "split_chapters", "chapters": count, "container": container.extension }),
            )
        }
    };
    let output_name = chosen_output_name(params.output_name.as_deref(), proposed, name)?;
    Ok(OperationWork {
        download: u64::try_from(facts.row.id).unwrap_or(0),
        kind,
        input: facts.file.clone(),
        output: folder.join(output_name),
        what,
        duration: info.duration,
        options: options.to_string(),
        ffmpeg: facts.ffmpeg.clone(),
        tools_folder: facts.tools_folder.clone(),
    })
}

/// What both words need of the service, cloned for the task beside it.
pub(super) struct Sources {
    pub(super) database: Arc<Database>,
    pub(super) inventory: Arc<Inventory>,
    pub(super) choice: ipc_protocol::JsRuntimeChoice,
    pub(super) faults: Faults,
}

impl Sources {
    /// The facts of download `id`: its record (`not_found`; a download that is not completed
    /// is `bad_request`), its file (`job_input_missing`), FFmpeg and FFprobe (`tool_missing`),
    /// what FFprobe says of the file (`tool_failed`), the encoders and the H.264 encoder of
    /// the copy, and the chapters on record.
    pub(super) async fn facts_of(&self, id: u64) -> Result<Facts, ErrorBody> {
        let rows = self
            .database
            .download_rows(vec![number(id)])
            .await
            .map_err(|error| self.faults.internal("reading a download for a job", &error))?;
        let Some(Some(row)) = rows.into_iter().next() else {
            return Err(ErrorBody::new(
                ErrorCode::NotFound,
                format!("no download {id} is on record"),
            ));
        };
        if row.status != DownloadState::Completed {
            return Err(ErrorBody::bad_request(format!(
                "download {id} is not completed: a job takes a completed download"
            )));
        }
        if row.file_name.is_empty() {
            return Err(ErrorBody::new(
                ErrorCode::JobInputMissing,
                format!("the record of download {id} names no file"),
            ));
        }
        let file = Path::new(&row.destination).join(&row.file_name);
        if !file.is_file() {
            return Err(ErrorBody::new(
                ErrorCode::JobInputMissing,
                format!("the file of download {id} is not where the record says"),
            ));
        }
        let (ffmpeg, ffprobe) = self.tools().await?;
        let tools_folder = self.inventory.folder().to_path_buf();
        if let Err(error) = media_manager::tools::make_folders(&tools_folder) {
            return Err(ErrorBody::new(
                ErrorCode::FsPermission,
                format!("the tools folder could not be written: {error}"),
            ));
        }
        let info = stream_facts(&ffprobe, &tools_folder, &file)
            .await
            .map_err(|why| {
                ErrorBody::new(
                    ErrorCode::ToolFailed,
                    format!("the file could not be read by ffprobe: {why}"),
                )
            })?;
        let encoders = self.inventory.encoders_of(&ffmpeg).await.unwrap_or_default();
        let h264 = match self.inventory.h264_encoder_of(&ffmpeg).await {
            Some(probe) => {
                for (encoder, why) in &probe.refused {
                    tracing::info!(
                        encoder,
                        why,
                        "an H.264 encoder of the copy in use did not pass the probe"
                    );
                }
                probe.passed
            }
            None => None,
        };
        let chapters = self
            .database
            .media_metadata(number(id))
            .await
            .map_err(|error| self.faults.internal("reading the metadata of a download", &error))?
            .and_then(|metadata| metadata.chapters)
            .and_then(|column| chapters_of(&column))
            .unwrap_or_default();
        Ok(Facts {
            row,
            file,
            info,
            encoders,
            h264,
            chapters,
            ffmpeg,
            tools_folder,
        })
    }

    /// FFmpeg and FFprobe, found and not too old (`tool_missing` otherwise, with the words of
    /// the Media page).
    async fn tools(&self) -> Result<(PathBuf, PathBuf), ErrorBody> {
        let mut paths = Vec::with_capacity(2);
        for tool in [Tool::Ffmpeg, Tool::Ffprobe] {
            match self.inventory.find(tool, self.choice).await {
                Some(found) if !found.too_old => paths.push(found.path),
                Some(found) => {
                    return Err(ErrorBody::new(
                        ErrorCode::ToolMissing,
                        format!(
                            "the {tool} found is {}, older than the program needs: fetch the pinned release on the Media page",
                            found.version
                        ),
                    ));
                }
                None => {
                    return Err(ErrorBody::new(
                        ErrorCode::ToolMissing,
                        "FFmpeg and FFprobe are not installed: fetch them on the Media page, or name your own copy",
                    ));
                }
            }
        }
        let ffprobe = paths.pop().unwrap_or_default();
        let ffmpeg = paths.pop().unwrap_or_default();
        Ok((ffmpeg, ffprobe))
    }
}

impl Service {
    fn sources(&self) -> Sources {
        Sources {
            database: Arc::clone(&self.database),
            inventory: Arc::clone(&self.tools.inventory),
            choice: self.settings.media.js_runtime,
            faults: self.faults.clone(),
        }
    }

    /// `media.operations`: what the file allows, answered beside the task.
    pub(super) fn media_operations(&mut self, params: MediaOperationsParams, respond: Responder) {
        let sources = self.sources();
        self.beside(async move {
            let answer = match sources.facts_of(params.download).await {
                Ok(facts) => encode(offers(
                    &facts.row.file_name,
                    &facts.info,
                    &facts.encoders,
                    facts.h264,
                    facts.chapters.len(),
                )),
                Err(refusal) => Err(refusal),
            };
            respond.answer(answer);
        });
    }

    /// `media.convert`: one job queued, answered as queued; `job_active` where the download
    /// has a job already: judged here before the facts are read, for a quick answer, and once
    /// more in the line's own task, where it holds (the audit of 9C, M-a).
    pub(super) fn media_convert(&mut self, params: MediaConvertParams, respond: Responder) {
        let sources = self.sources();
        let line: Line = self.jobs.clone();
        self.beside(async move {
            let answer = convert(&sources, &line, &params).await.and_then(encode);
            respond.answer(answer);
        });
    }
}

async fn convert(
    sources: &Sources,
    line: &Line,
    params: &MediaConvertParams,
) -> Result<ipc_protocol::MediaJob, ErrorBody> {
    let active = sources
        .database
        .active_job_of_download(number(params.download))
        .await
        .map_err(|error| sources.faults.internal("reading the jobs of a download", &error))?;
    if let Some(job) = active {
        return Err(job_active(job.kind, u64::try_from(job.id).unwrap_or(0)));
    }
    let facts = sources.facts_of(params.download).await?;
    let work = work_of(params, &facts)?;
    line.operation(work).await
}

#[cfg(test)]
mod tests {
    use media_manager::jobs::StreamInfo;

    use super::*;

    fn stream(kind: StreamType, codec: &str) -> StreamInfo {
        StreamInfo {
            index: 0,
            kind,
            codec: codec.to_owned(),
            bit_rate: None,
            width: None,
            height: None,
        }
    }

    fn file(streams: Vec<StreamInfo>, format_name: &str) -> FileInfo {
        FileInfo {
            duration: Some(600.0),
            format_name: format_name.to_owned(),
            bit_rate: None,
            streams,
        }
    }

    /// The fetched build's encoders, as its fixture lists them.
    fn lgpl_encoders() -> Encoders {
        Encoders::parse(include_str!(
            "../../../media-manager/tests/fixtures/ffmpeg/encoders-lgpl-shared-9.1.txt"
        ))
    }

    #[test]
    fn the_names_of_the_outputs_follow_the_stem_and_take_a_word_where_the_ending_stays() {
        assert_eq!(output_name("film.mkv", "mp4", "remux"), "film.mp4");
        assert_eq!(output_name("film.mp4", "mp4", "remux"), "film (remux).mp4");
        assert_eq!(output_name("Film.MP4", "mp4", "h264"), "Film (h264).mp4");
        assert_eq!(output_name("song.mp3", "mp3", "mp3"), "song (mp3).mp3");
        assert_eq!(output_name("archive.tar.gz", "mkv", "remux"), "archive.tar.mkv");
        assert_eq!(output_name("no ending", "m4a", "audio"), "no ending.m4a");
        assert_eq!(stem_of("a. b"), "a. b");
        assert_eq!(
            chapter_name(0, Some("Intro: the <start>"), "mkv"),
            "01 - Intro_ the _start_.mkv"
        );
        assert_eq!(chapter_name(11, None, "mp4"), "12.mp4");
        assert_eq!(chapter_name(2, Some("   "), "mp4"), "03.mp4");
        // The folder of a split: the stem, or `<stem> (chapters)` where the file has no
        // ending, since the folder could not take the file's own name (the audit, M-b).
        assert_eq!(split_folder_name("film.mp4"), "film");
        assert_eq!(split_folder_name("film"), "film (chapters)");
        assert_eq!(split_folder_name("a. b"), "a. b (chapters)");
        let bare = file(vec![stream(StreamType::Video, "h264")], "mov,mp4");
        let offered = offers("film", &bare, &lgpl_encoders(), None, 2);
        assert_eq!(offered.split.unwrap().folder, "film (chapters)");
        assert_eq!(offered.remux[0].name, "film.mkv");
    }

    /// A name of the user's own is taken as it is, or refused: never altered in silence (the
    /// audit of 9C, B1). The sanitiser of the downloads is the judge: a drive's prefix (which
    /// the protocol refuses before this, with any colon), a name the file system reserves, a
    /// dot or a space at the end, a space at the start; and the source's own name.
    #[test]
    fn a_name_of_the_users_own_is_taken_as_it_is_or_refused_and_never_altered() {
        let proposed = || "film.mkv".to_owned();
        assert_eq!(
            chosen_output_name(None, proposed(), "film.mp4").unwrap(),
            "film.mkv"
        );
        assert_eq!(
            chosen_output_name(Some("film sound.m4a"), proposed(), "film.mp4").unwrap(),
            "film sound.m4a"
        );
        assert_eq!(
            chosen_output_name(Some("Épisode 1.m4a"), proposed(), "film.mp4").unwrap(),
            "Épisode 1.m4a"
        );
        for (wrong, said) in [
            ("C:film.mkv", "\"film.mkv\" would be taken"),
            ("NUL.mp4", "\"_NUL.mp4\" would be taken"),
            ("CON", "\"_CON\" would be taken"),
            ("com1.mkv", "\"_com1.mkv\" would be taken"),
            ("film.mkv.", "\"film.mkv\" would be taken"),
            ("film.mkv ", "\"film.mkv\" would be taken"),
            (" film.mkv", "\"film.mkv\" would be taken"),
            ("film?.mkv", "\"film_.mkv\" would be taken"),
            ("film\u{202E}vkm.mkv", "\"filmvkm.mkv\" would be taken"),
            ("...", "nothing of \"...\" can be a file name"),
            ("film.mp4", "the name of the file itself"),
            ("FILM.MP4", "the name of the file itself"),
        ] {
            let refusal = chosen_output_name(Some(wrong), proposed(), "film.mp4").unwrap_err();
            assert_eq!(refusal.code, ErrorCode::BadRequest, "{wrong:?}");
            assert!(refusal.message.contains(said), "{wrong:?}: {}", refusal.message);
        }
        // The proposed name is the record's, sanitised when the download was named: it is
        // not judged again, and only the source's own name is refused.
        assert_eq!(
            chosen_output_name(None, "film.mp4".to_owned(), "film.mp4")
                .unwrap_err()
                .code,
            ErrorCode::BadRequest
        );
    }

    /// What the fetched build offers for a film of H.264 and AAC in Matroska: a remux to
    /// `mp4` (not to `webm`, whose codecs these are not, nor to `mkv`, which it is in), the
    /// sound into `m4a`, the four codecs of the sound, H.264 where an encoder passed, the
    /// split where chapters are on record.
    #[test]
    fn what_is_offered_follows_the_streams_the_container_the_encoders_and_the_chapters() {
        let film = file(
            vec![
                stream(StreamType::Video, "h264"),
                stream(StreamType::Audio, "aac"),
                stream(StreamType::Other, "subrip"),
            ],
            "matroska,webm",
        );
        let offered = offers(
            "film.mkv",
            &film,
            &lgpl_encoders(),
            Some(H264Encoder::OpenH264),
            12,
        );
        assert_eq!(
            offered
                .remux
                .iter()
                .map(|offer| (offer.container, offer.name.clone()))
                .collect::<Vec<_>>(),
            [(ipc_protocol::Container::Mp4, "film.mp4".to_owned())]
        );
        assert_eq!(
            offered.extract_audio,
            Some(ExtractOffer {
                extension: "m4a".to_owned(),
                name: "film.m4a".to_owned()
            })
        );
        assert_eq!(
            offered.audio.iter().map(|offer| offer.codec).collect::<Vec<_>>(),
            [
                AudioCodec::Aac,
                AudioCodec::Opus,
                AudioCodec::Mp3,
                AudioCodec::Flac
            ]
        );
        assert_eq!(offered.audio[1].name, "film.opus");
        assert_eq!(
            offered.video,
            Some(VideoOffer {
                encoder: "libopenh264".to_owned(),
                name: "film.mp4".to_owned()
            })
        );
        assert_eq!(
            offered.split,
            Some(SplitOffer {
                chapters: 12,
                folder: "film".to_owned()
            })
        );
        // Without an encoder that passed, no picture; without chapters, no split; a file of
        // the web in `webm` remuxes to `mkv` alone, and its picture goes into `mkv` with its
        // Opus copied.
        let web = file(
            vec![
                stream(StreamType::Video, "vp9"),
                stream(StreamType::Audio, "opus"),
            ],
            "matroska,webm",
        );
        let offered = offers("clip.webm", &web, &lgpl_encoders(), None, 0);
        assert_eq!(offered.remux.len(), 1);
        assert_eq!(offered.remux[0].container, ipc_protocol::Container::Mkv);
        assert_eq!(offered.video, None);
        assert_eq!(offered.split, None);
        assert_eq!(offered.extract_audio.unwrap().name, "clip.opus");
        let offered = offers("clip.webm", &web, &lgpl_encoders(), Some(H264Encoder::Nvenc), 0);
        assert_eq!(offered.video.unwrap().name, "clip.mkv");
        // Sound alone: no picture, an extraction that keeps the ending takes a word.
        let song = file(vec![stream(StreamType::Audio, "mp3")], "mp3");
        let offered = offers(
            "song.mp3",
            &song,
            &lgpl_encoders(),
            Some(H264Encoder::OpenH264),
            3,
        );
        assert_eq!(offered.video, None);
        assert_eq!(offered.extract_audio.unwrap().name, "song (audio).mp3");
        assert_eq!(offered.audio[2].name, "song (mp3).mp3");
        // `mp4` and `mkv` take MP3; `webm` does not.
        assert_eq!(
            offered
                .remux
                .iter()
                .map(|offer| offer.container)
                .collect::<Vec<_>>(),
            [ipc_protocol::Container::Mp4, ipc_protocol::Container::Mkv],
            "{:?}",
            offered.remux
        );
        // A copy with no encoder at all offers no conversion of the sound.
        let offered = offers("film.mkv", &film, &Encoders::default(), None, 0);
        assert!(offered.audio.is_empty() && offered.video.is_none() && offered.split.is_none());
        // A file FFprobe finds no stream in offers nothing.
        let nothing = file(Vec::new(), "mov,mp4");
        let offered = offers(
            "x.mp4",
            &nothing,
            &lgpl_encoders(),
            Some(H264Encoder::OpenH264),
            2,
        );
        assert!(offered.remux.is_empty() && offered.extract_audio.is_none() && offered.audio.is_empty());
        assert!(offered.video.is_none() && offered.split.is_none());
    }
}
