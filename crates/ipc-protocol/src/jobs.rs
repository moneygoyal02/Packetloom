//! The words of the jobs of the media manager (Phase 9, subphase 9A; docs/phase-9-plan.md,
//! sections 4.2, 4.6 and 4.11; docs/api.md, section 1.27): what the window and the command-line
//! client ask of a completed download that is media (what can be made of its file, a job to
//! make it, the jobs as they stand, a cancel), and what the engine answers.
//!
//! Declared in 9A with the tenth migration, so that the protocol changes once; served from 9B
//! (the line of jobs and the merge of a pair) and 9C (the operations), each under the capability
//! `jobs`, and refused as `unsupported` until then. Nothing here can hold a secret: a job is
//! named by a number, a kind and a state, its output by a file name, its failure by a code and
//! the words of section 1.8 with every address and path left out.

use serde::{Deserialize, Serialize};

use crate::downloads::vocabulary;
use crate::{ErrorBody, limits};

vocabulary! {
    /// What a job does (`media_jobs.kind`; docs/database.md, section 3).
    pub enum JobKind {
        /// The two streams of a pair joined into one file by stream copy (Decision A).
        Merge => "merge",
        /// The file put into another container by stream copy, or its sound taken out of it.
        Remux => "remux",
        /// The sound or the picture encoded anew.
        Convert => "convert",
        /// The file cut into its chapters.
        Split => "split",
        /// A picture taken from the file for the cache: the service's own job, no operation of
        /// `media.convert`, and not the download's job in the sense of `job_active`.
        Thumbnail => "thumbnail",
    }
}

vocabulary! {
    /// Where a job stands (`media_jobs.status`).
    pub enum JobState {
        Queued => "queued",
        Running => "running",
        Completed => "completed",
        Failed => "failed",
        Cancelled => "cancelled",
    }
}

vocabulary! {
    /// What `media.convert` is asked for (docs/phase-9-plan.md, section 4.6).
    pub enum MediaOperation {
        /// Into another container, by stream copy (`container`).
        Remux => "remux",
        /// The sound alone, by stream copy, into the container of its codec.
        ExtractAudio => "extract_audio",
        /// The sound encoded to `audio_codec`, or the picture to `video_codec`, one of the two.
        Convert => "convert",
        /// One file a chapter, by stream copy, into a folder named after the file.
        SplitChapters => "split_chapters",
    }
}

vocabulary! {
    /// A container a remux writes.
    pub enum Container {
        Mp4 => "mp4",
        Mkv => "mkv",
        Webm => "webm",
    }
}

vocabulary! {
    /// A codec the sound is converted to.
    pub enum AudioCodec {
        Aac => "aac",
        Opus => "opus",
        Mp3 => "mp3",
        Flac => "flac",
    }
}

vocabulary! {
    /// A codec the picture is converted to: H.264 alone, where the copy of FFmpeg in use has an
    /// encoder for it that works on this machine (docs/phase-9-plan.md, section 4.1).
    pub enum VideoCodec {
        H264 => "h264",
    }
}

/// The least and the most of a bit rate of the sound, in kilobits a second (`quality` of a
/// conversion of the sound).
pub const AUDIO_KBPS_LEAST: u32 = 32;
pub const AUDIO_KBPS_MOST: u32 = 512;
/// The most of the H.264 scale (`quality` of a conversion of the picture; lower is better, 23
/// the usual).
pub const VIDEO_QUALITY_MOST: u32 = 51;

/// The parameters of `media.operations`: which completed download.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(deny_unknown_fields)]
pub struct MediaOperationsParams {
    pub download: u64,
}

impl MediaOperationsParams {
    /// # Errors
    ///
    /// `bad_request` for a number beyond the wire.
    pub fn validate(&self) -> Result<(), ErrorBody> {
        limits::whole("download", self.download)
    }
}

/// A remux that is offered: the container, and the name the output would be given.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct RemuxOffer {
    pub container: Container,
    pub name: String,
}

/// The extraction of the sound that is offered: the extension of the container its codec
/// takes (`m4a`, `opus`, `mp3`, `flac`, `mka`), and the name the output would be given.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ExtractOffer {
    pub extension: String,
    pub name: String,
}

/// A conversion of the sound that is offered: the codec, whose encoder the copy in use has, and
/// the name the output would be given.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct AudioOffer {
    pub codec: AudioCodec,
    pub name: String,
}

/// The conversion of the picture to H.264 that is offered: the encoder of the copy in use that
/// passed the probe (`h264_nvenc`, `libopenh264`, …), for the dialog to say whether the
/// machine's hardware does the work, and the name the output would be given.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct VideoOffer {
    pub encoder: String,
    pub name: String,
}

/// The split by chapter that is offered: how many chapters the record holds, and the name of
/// the folder the files would go into.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct SplitOffer {
    pub chapters: u64,
    pub folder: String,
}

/// The answer to `media.operations`: what the dialog offers for the file, each with the name
/// its output would be given (docs/phase-9-plan.md, sections 4.6 and 4.9). What is not offered
/// is left out: a container the file is in already, a codec the copy of FFmpeg in use has no
/// encoder for, a split of a file without chapters.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct MediaOperations {
    pub remux: Vec<RemuxOffer>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extract_audio: Option<ExtractOffer>,
    pub audio: Vec<AudioOffer>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub video: Option<VideoOffer>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub split: Option<SplitOffer>,
}

/// The parameters of `media.convert`: one operation on one completed download, with what the
/// operation takes and nothing else.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
#[serde(deny_unknown_fields)]
pub struct MediaConvertParams {
    pub download: u64,
    pub operation: MediaOperation,
    /// For a remux: the container.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub container: Option<Container>,
    /// For a conversion of the sound: the codec.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio_codec: Option<AudioCodec>,
    /// For a conversion of the picture: the codec. One of the two codecs, never both.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub video_codec: Option<VideoCodec>,
    /// For a conversion: of the sound, a bit rate in kilobits a second (32 to 512; nothing for
    /// `flac`); of the picture, a number of the H.264 scale (0 to 51, lower is better). Left
    /// out, the engine's usual: 128, and 23.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quality: Option<u32>,
    /// The name of the output, as the dialog proposed it or the user changed it: a file name
    /// for a remux, an extraction and a conversion, a folder name for a split; never a path.
    /// Left out, the engine proposes one (`media.operations`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_name: Option<String>,
}

impl MediaConvertParams {
    /// # Errors
    ///
    /// `bad_request` naming the field: a number beyond the wire; a field the operation does
    /// not take, or one it needs that is missing; both codecs of a conversion; a quality
    /// outside its scale, or one for `flac`; an output name that is empty, too long, holds a
    /// separator, a colon or a control character, ends with a dot or a space, or is a
    /// folder's own name.
    pub fn validate(&self) -> Result<(), ErrorBody> {
        limits::whole("download", self.download)?;
        match self.operation {
            MediaOperation::Remux => {
                if self.container.is_none() {
                    return Err(ErrorBody::bad_request("container must be named for a remux"));
                }
                self.refuse_codecs()?;
                self.refuse_quality()?;
            }
            MediaOperation::ExtractAudio | MediaOperation::SplitChapters => {
                self.refuse_container()?;
                self.refuse_codecs()?;
                self.refuse_quality()?;
            }
            MediaOperation::Convert => {
                self.refuse_container()?;
                match (self.audio_codec, self.video_codec) {
                    (Some(_), Some(_)) => {
                        return Err(ErrorBody::bad_request(
                            "a conversion takes audio_codec or video_codec, not both",
                        ));
                    }
                    (None, None) => {
                        return Err(ErrorBody::bad_request(
                            "a conversion takes audio_codec or video_codec",
                        ));
                    }
                    (Some(AudioCodec::Flac), None) => {
                        if self.quality.is_some() {
                            return Err(ErrorBody::bad_request(
                                "quality is not taken for flac, which is lossless",
                            ));
                        }
                    }
                    (Some(_), None) => {
                        if let Some(quality) = self.quality
                            && !(AUDIO_KBPS_LEAST..=AUDIO_KBPS_MOST).contains(&quality)
                        {
                            return Err(ErrorBody::bad_request(format!(
                                "quality of the sound must be between {AUDIO_KBPS_LEAST} and {AUDIO_KBPS_MOST} kilobits a second"
                            )));
                        }
                    }
                    (None, Some(_)) => {
                        if let Some(quality) = self.quality
                            && quality > VIDEO_QUALITY_MOST
                        {
                            return Err(ErrorBody::bad_request(format!(
                                "quality of the picture must be between 0 and {VIDEO_QUALITY_MOST}"
                            )));
                        }
                    }
                }
            }
        }
        if let Some(name) = &self.output_name {
            output_name("output_name", name)?;
        }
        Ok(())
    }

    fn refuse_container(&self) -> Result<(), ErrorBody> {
        if self.container.is_some() {
            return Err(ErrorBody::bad_request(format!(
                "container is taken by a remux alone, not by {}",
                self.operation
            )));
        }
        Ok(())
    }

    fn refuse_codecs(&self) -> Result<(), ErrorBody> {
        if self.audio_codec.is_some() || self.video_codec.is_some() {
            return Err(ErrorBody::bad_request(format!(
                "a codec is taken by a conversion alone, not by {}",
                self.operation
            )));
        }
        Ok(())
    }

    fn refuse_quality(&self) -> Result<(), ErrorBody> {
        if self.quality.is_some() {
            return Err(ErrorBody::bad_request(format!(
                "quality is taken by a conversion alone, not by {}",
                self.operation
            )));
        }
        Ok(())
    }
}

/// The name of an output: 1 to 255 bytes, no separator, no colon (a drive's prefix, `C:film`,
/// or a stream of NTFS, `film:hidden`), no control character, no dot or space at its end
/// (Windows drops them), and not a folder's own name. The engine judges it once more by the
/// sanitiser of the downloads, which knows the names the file system reserves, and refuses a
/// name the sanitiser would alter rather than alter it; a name that is taken is given the
/// next free number.
///
/// # Errors
///
/// `bad_request` naming the field.
pub fn output_name(field: &str, name: &str) -> Result<(), ErrorBody> {
    limits::text(field, name, limits::FILE_NAME_BYTES)?;
    if name.contains(['/', '\\']) {
        return Err(ErrorBody::bad_request(format!(
            "{field} is a name, not a path: it must not contain a separator"
        )));
    }
    if name.contains(':') {
        return Err(ErrorBody::bad_request(format!(
            "{field} must not contain a colon, which names a drive or a stream"
        )));
    }
    if name.chars().any(char::is_control) {
        return Err(ErrorBody::bad_request(format!(
            "{field} must not contain control characters"
        )));
    }
    if name.bytes().all(|byte| byte == b'.' || byte == b' ') {
        return Err(ErrorBody::bad_request(format!(
            "{field} must name something: not dots and spaces alone"
        )));
    }
    if name.ends_with(['.', ' ']) {
        return Err(ErrorBody::bad_request(format!(
            "{field} must not end with a dot or a space, which the file system drops"
        )));
    }
    Ok(())
}

/// One job as the engine reports it: the answer to `media.convert` and `media.job.cancel`,
/// the rows of `media.jobs.list`, and what `media.job.updated` carries.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct MediaJob {
    pub id: u64,
    /// The download the job is of; left out once that download is gone from the record.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub download: Option<u64>,
    pub kind: JobKind,
    pub state: JobState,
    /// How far it has come, where the duration is known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub percent: Option<u8>,
    /// How much of the recording is done, in whole seconds, as the tool reports it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub out_time_s: Option<u64>,
    /// The name of the output, once it is there: a file, or the folder of a split.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<String>,
    /// Why it failed: a code of section 1.8 and the tool's last line, with every address and
    /// path left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<ErrorBody>,
    /// In milliseconds since 1970.
    pub created_at: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finished_at: Option<u64>,
}

/// The job of a download as its row says it (`MediaRow.job`, Decision E): its active job, or
/// its latest where none is active; never a thumbnail job.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct MediaJobBrief {
    pub id: u64,
    pub kind: JobKind,
    pub state: JobState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub percent: Option<u8>,
}

/// The answer to `media.jobs.list`: every job that is queued or running, and the last hundred
/// that ended, newest first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct MediaJobsResult {
    pub jobs: Vec<MediaJob>,
}

/// The most jobs that ended that `media.jobs.list` answers with.
pub const ENDED_JOBS_LISTED: usize = 100;

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::ErrorCode;

    fn convert(value: serde_json::Value) -> Result<(), ErrorBody> {
        let params: MediaConvertParams = serde_json::from_value(value).unwrap();
        params.validate()
    }

    #[test]
    fn the_words_are_written_as_the_page_reads_them() {
        assert_eq!(serde_json::to_value(JobKind::Merge).unwrap(), "merge");
        assert_eq!(serde_json::to_value(JobKind::Thumbnail).unwrap(), "thumbnail");
        assert_eq!(serde_json::to_value(JobState::Cancelled).unwrap(), "cancelled");
        assert_eq!(
            serde_json::to_value(MediaOperation::ExtractAudio).unwrap(),
            "extract_audio"
        );
        assert_eq!(
            serde_json::to_value(MediaOperation::SplitChapters).unwrap(),
            "split_chapters"
        );
        assert_eq!(serde_json::to_value(Container::Mkv).unwrap(), "mkv");
        assert_eq!(serde_json::to_value(AudioCodec::Opus).unwrap(), "opus");
        assert_eq!(serde_json::to_value(VideoCodec::H264).unwrap(), "h264");
        assert_eq!(
            JobKind::ALL.iter().map(|kind| kind.as_str()).collect::<Vec<_>>(),
            ["merge", "remux", "convert", "split", "thumbnail"]
        );
        assert_eq!(
            JobState::ALL
                .iter()
                .map(|state| state.as_str())
                .collect::<Vec<_>>(),
            ["queued", "running", "completed", "failed", "cancelled"]
        );
    }

    #[test]
    fn a_job_and_a_brief_leave_out_what_they_do_not_have() {
        let job = MediaJob {
            id: 12,
            download: Some(3),
            kind: JobKind::Remux,
            state: JobState::Running,
            percent: Some(42),
            out_time_s: Some(61),
            output: None,
            error: None,
            created_at: 1_700_000_000_000,
            finished_at: None,
        };
        assert_eq!(
            serde_json::to_value(&job).unwrap(),
            json!({
                "id": 12, "download": 3, "kind": "remux", "state": "running",
                "percent": 42, "out_time_s": 61, "created_at": 1_700_000_000_000u64
            })
        );
        let gone = MediaJob {
            download: None,
            state: JobState::Failed,
            percent: None,
            out_time_s: None,
            error: Some(ErrorBody::new(ErrorCode::ToolFailed, "the tool ended with 1")),
            finished_at: Some(1_700_000_001_000),
            ..job
        };
        let value = serde_json::to_value(&gone).unwrap();
        assert!(value.get("download").is_none());
        assert_eq!(value["error"]["code"], "tool_failed");
        assert_eq!(value["finished_at"], 1_700_000_001_000u64);
        let brief = MediaJobBrief {
            id: 12,
            kind: JobKind::Merge,
            state: JobState::Queued,
            percent: None,
        };
        assert_eq!(
            serde_json::to_value(brief).unwrap(),
            json!({ "id": 12, "kind": "merge", "state": "queued" })
        );
    }

    #[test]
    fn the_operations_answer_leaves_out_what_is_not_offered() {
        let nothing = MediaOperations {
            remux: Vec::new(),
            extract_audio: None,
            audio: Vec::new(),
            video: None,
            split: None,
        };
        assert_eq!(
            serde_json::to_value(&nothing).unwrap(),
            json!({ "remux": [], "audio": [] })
        );
        let read: MediaOperations = serde_json::from_value(json!({
            "remux": [{ "container": "mkv", "name": "film.mkv" }],
            "extract_audio": { "extension": "m4a", "name": "film.m4a" },
            "audio": [{ "codec": "opus", "name": "film (opus).opus" }],
            "video": { "encoder": "libopenh264", "name": "film (h264).mp4" },
            "split": { "chapters": 12, "folder": "film" }
        }))
        .unwrap();
        assert_eq!(read.remux[0].container, Container::Mkv);
        assert_eq!(read.split.unwrap().chapters, 12);
    }

    #[test]
    fn each_operation_takes_what_it_takes_and_nothing_else() {
        // A remux takes its container, and no codec and no quality.
        assert!(convert(json!({ "download": 3, "operation": "remux", "container": "mp4" })).is_ok());
        assert_eq!(
            convert(json!({ "download": 3, "operation": "remux" }))
                .unwrap_err()
                .code,
            ErrorCode::BadRequest
        );
        assert!(
            convert(json!({ "download": 3, "operation": "remux", "container": "mp4", "quality": 23 }))
                .is_err()
        );
        assert!(
            convert(json!({ "download": 3, "operation": "remux", "container": "mp4", "audio_codec": "aac" }))
                .is_err()
        );
        // An extraction and a split take nothing of the three.
        assert!(convert(json!({ "download": 3, "operation": "extract_audio" })).is_ok());
        assert!(
            convert(json!({ "download": 3, "operation": "split_chapters", "output_name": "film" })).is_ok()
        );
        assert!(convert(json!({ "download": 3, "operation": "extract_audio", "container": "mkv" })).is_err());
        assert!(
            convert(json!({ "download": 3, "operation": "split_chapters", "video_codec": "h264" })).is_err()
        );
        // A conversion takes one codec, and the quality of its scale.
        assert!(convert(json!({ "download": 3, "operation": "convert", "audio_codec": "aac" })).is_ok());
        assert!(
            convert(json!({ "download": 3, "operation": "convert", "audio_codec": "mp3", "quality": 320 }))
                .is_ok()
        );
        assert!(
            convert(json!({ "download": 3, "operation": "convert", "audio_codec": "mp3", "quality": 16 }))
                .is_err()
        );
        assert!(
            convert(json!({ "download": 3, "operation": "convert", "audio_codec": "opus", "quality": 513 }))
                .is_err()
        );
        assert!(
            convert(json!({ "download": 3, "operation": "convert", "audio_codec": "flac", "quality": 128 }))
                .is_err()
        );
        assert!(convert(json!({ "download": 3, "operation": "convert", "audio_codec": "flac" })).is_ok());
        assert!(
            convert(json!({ "download": 3, "operation": "convert", "video_codec": "h264", "quality": 18 }))
                .is_ok()
        );
        assert!(
            convert(json!({ "download": 3, "operation": "convert", "video_codec": "h264", "quality": 52 }))
                .is_err()
        );
        assert!(convert(json!({ "download": 3, "operation": "convert" })).is_err());
        assert!(
            convert(
                json!({ "download": 3, "operation": "convert", "audio_codec": "aac", "video_codec": "h264" })
            )
            .is_err()
        );
        assert!(
            convert(
                json!({ "download": 3, "operation": "convert", "audio_codec": "aac", "container": "mp4" })
            )
            .is_err()
        );
        // A word outside the vocabulary, or a field the word does not know, does not decode.
        assert!(
            serde_json::from_value::<MediaConvertParams>(json!({ "download": 3, "operation": "shrink" }))
                .is_err()
        );
        assert!(
            serde_json::from_value::<MediaConvertParams>(
                json!({ "download": 3, "operation": "remux", "path": "x" })
            )
            .is_err()
        );
        // A number beyond the wire.
        assert!(
            convert(json!({ "download": 9_007_199_254_740_993u64, "operation": "extract_audio" })).is_err()
        );
        assert!(
            MediaOperationsParams {
                download: 9_007_199_254_740_993
            }
            .validate()
            .is_err()
        );
    }

    #[test]
    fn an_output_name_is_a_name_and_never_a_path() {
        assert!(output_name("output_name", "film (remux).mp4").is_ok());
        assert!(output_name("output_name", "Épisode 1.m4a").is_ok());
        // The names the file system reserves (`NUL.mp4`, `CON`) pass here and are refused
        // by the engine, whose sanitiser knows them (`service-host`, `chosen_output_name`).
        assert!(output_name("output_name", "NUL.mp4").is_ok());
        assert!(output_name("output_name", "CON").is_ok());
        for wrong in [
            "",
            "a/b.mp4",
            "a\\b.mp4",
            // A drive's prefix would replace the folder on Windows; a colon names a stream.
            "C:film.mp4",
            "c:film.mp4",
            "film:hidden.mp4",
            "..",
            ".",
            "...",
            "  ",
            "film\n.mp4",
            "film.mp4.",
            "film.mp4 ",
            &"x".repeat(256),
        ] {
            assert_eq!(
                output_name("output_name", wrong).unwrap_err().code,
                ErrorCode::BadRequest,
                "{wrong:?}"
            );
        }
        assert!(output_name("output_name", &"x".repeat(255)).is_ok());
        assert!(
            convert(
                json!({ "download": 3, "operation": "remux", "container": "webm", "output_name": "a/b.webm" })
            )
            .is_err()
        );
        assert!(
            convert(
                json!({ "download": 3, "operation": "remux", "container": "webm", "output_name": "C:film.webm" })
            )
            .is_err()
        );
    }
}
