//! What FFprobe says of a file (Phase 9, subphase 9B; docs/phase-9-plan.md, section 4.4):
//! `-print_format json -show_format -show_streams`, read as a tree into the little the program
//! uses — the duration, the container, the bit rate, and of each stream its kind, its codec and
//! its bit rate — under a cap of 1 MiB and 30 s, and nothing else of it. A document that is no
//! JSON, no object, or without `streams` is refused as not the tool's answer. Nothing here is
//! a path the tool chose: the one path is the file the program asked about.

use std::path::Path;

use ipc_protocol::Tool;
use serde_json::Value;

use crate::tools::output::redacted;
use crate::tools::{Argument, FfmpegArgument, Limits, Run, RunError, Starter, execute};

/// The most bytes FFprobe may print; one more ends the run.
pub const MOST_BYTES: usize = 1024 * 1024;

/// The most streams read of a file; the rest are passed over.
pub const STREAMS_MOST: usize = 64;

/// The most bytes of a codec's or a container's name that are kept.
const NAME_BYTES: usize = 64;

/// What kind of stream one is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreamType {
    Video,
    Audio,
    /// Subtitles, data, attachments: not the program's business.
    Other,
}

/// One stream of a file.
#[derive(Debug, Clone, PartialEq)]
pub struct StreamInfo {
    pub index: u64,
    pub kind: StreamType,
    /// The codec by FFmpeg's short name: `h264`, `aac`, `opus`, `vp9`.
    pub codec: String,
    /// The stream's own bit rate, in bits a second, where the container says one.
    pub bit_rate: Option<u64>,
    pub width: Option<u64>,
    pub height: Option<u64>,
}

/// What FFprobe says of a file.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct FileInfo {
    /// In seconds, where the container states one.
    pub duration: Option<f64>,
    /// The container by FFmpeg's name for the demuxer, which can be several joined by commas
    /// (`mov,mp4,m4a,3gp,3g2,mj2`; `matroska,webm`).
    pub format_name: String,
    /// The whole file's bit rate, in bits a second.
    pub bit_rate: Option<u64>,
    pub streams: Vec<StreamInfo>,
}

impl FileInfo {
    /// Reads what FFprobe printed. `None` for what is no document of FFprobe's.
    pub fn parse(printed: &str) -> Option<Self> {
        let document: Value = serde_json::from_str(printed).ok()?;
        let object = document.as_object()?;
        let streams_in = object.get("streams")?.as_array()?;
        let format = object.get("format").and_then(Value::as_object);
        let mut streams = Vec::new();
        for stream in streams_in.iter().take(STREAMS_MOST) {
            let Some(stream) = stream.as_object() else {
                continue;
            };
            let kind = match stream.get("codec_type").and_then(Value::as_str) {
                Some("video") => StreamType::Video,
                Some("audio") => StreamType::Audio,
                _ => StreamType::Other,
            };
            streams.push(StreamInfo {
                index: stream.get("index").and_then(number).unwrap_or(0),
                kind,
                codec: short_name(stream.get("codec_name")),
                bit_rate: stream.get("bit_rate").and_then(number),
                width: stream.get("width").and_then(number),
                height: stream.get("height").and_then(number),
            });
        }
        Some(Self {
            duration: format.and_then(|format| format.get("duration")).and_then(seconds),
            format_name: short_name(format.and_then(|format| format.get("format_name"))),
            bit_rate: format.and_then(|format| format.get("bit_rate")).and_then(number),
            streams,
        })
    }

    /// The first stream of `kind`.
    pub fn first(&self, kind: StreamType) -> Option<&StreamInfo> {
        self.streams.iter().find(|stream| stream.kind == kind)
    }

    /// Whether the file has a stream of `kind`.
    pub fn has(&self, kind: StreamType) -> bool {
        self.first(kind).is_some()
    }
}

/// A whole number written as a number or as a text of digits, as FFprobe writes them.
fn number(value: &Value) -> Option<u64> {
    match value {
        Value::Number(number) => number.as_u64(),
        Value::String(text) => {
            let text = text.trim();
            (text.len() <= 18 && !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit()))
                .then(|| text.parse().ok())
                .flatten()
        }
        _ => None,
    }
}

/// Seconds written as a number or as a text of a fraction (`61.040000`), finite and not
/// negative.
fn seconds(value: &Value) -> Option<f64> {
    let seconds = match value {
        Value::Number(number) => number.as_f64()?,
        Value::String(text) => {
            let text = text.trim();
            if text.len() > 32 || !text.bytes().all(|byte| byte.is_ascii_digit() || byte == b'.') {
                return None;
            }
            text.parse().ok()?
        }
        _ => return None,
    };
    (seconds.is_finite() && seconds >= 0.0).then_some(seconds)
}

/// A short name of the tool's: letters, digits, dots, commas, dashes and underscores, cut to
/// its limit; anything else is no name.
fn short_name(value: Option<&Value>) -> String {
    let Some(Value::String(text)) = value else {
        return String::new();
    };
    text.chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | ',' | '-' | '_'))
        .take(NAME_BYTES)
        .collect()
}

/// Why FFprobe did not say what a file holds.
#[derive(Debug, thiserror::Error)]
pub enum ProbeFileError {
    #[error(transparent)]
    Run(RunError),
    /// The tool ended with a code that is not 0: what it said last, redacted.
    #[error("ffprobe ended with code {code}: {last}")]
    Code { code: i32, last: String },
    #[error("ffprobe was ended by the system, with no code")]
    NoCode,
    #[error("ffprobe printed nothing that is its answer")]
    NotAnAnswer,
}

/// The run of a question to the FFprobe at `program` about `file`, with its environment built
/// from `tools_folder`, in the folder of the file.
pub fn probe_file_run(program: &Path, tools_folder: &Path, file: &Path) -> Run {
    let working_folder = file
        .parent()
        .map_or_else(|| tools_folder.to_path_buf(), Path::to_path_buf);
    Run::new(
        Tool::Ffprobe,
        program.to_path_buf(),
        working_folder,
        tools_folder.to_path_buf(),
    )
    .with(Argument::Ffmpeg(FfmpegArgument::Probe(file.to_path_buf())))
    .within(Limits {
        stall: std::time::Duration::from_secs(30),
        overall: Some(std::time::Duration::from_secs(30)),
        output: MOST_BYTES,
    })
}

/// Asks FFprobe about a file through the wrapper: what it holds.
///
/// # Errors
///
/// [`ProbeFileError`].
pub async fn probe_file(starter: &dyn Starter, run: &Run) -> Result<FileInfo, ProbeFileError> {
    let outcome = execute(starter, run).await.map_err(ProbeFileError::Run)?;
    match outcome.code {
        Some(0) => {}
        Some(code) => {
            let last = outcome
                .stderr_tail
                .lines()
                .rev()
                .find(|line| !line.trim().is_empty())
                .map(|line| redacted(line).chars().take(160).collect())
                .unwrap_or_default();
            return Err(ProbeFileError::Code { code, last });
        }
        None => return Err(ProbeFileError::NoCode),
    }
    let printed = String::from_utf8_lossy(&outcome.stdout);
    FileInfo::parse(&printed).ok_or(ProbeFileError::NotAnAnswer)
}

#[cfg(test)]
mod tests {
    use super::*;

    const A_FILE: &str = r#"{
        "streams": [
            {"index": 0, "codec_name": "h264", "codec_type": "video", "width": 1920, "height": 1080, "bit_rate": "2500000"},
            {"index": 1, "codec_name": "aac", "codec_type": "audio", "bit_rate": "128000", "sample_rate": "48000"},
            {"index": 2, "codec_name": "mov_text", "codec_type": "subtitle"}
        ],
        "format": {"filename": "C:\\Films\\a.mp4", "format_name": "mov,mp4,m4a,3gp,3g2,mj2", "duration": "61.040000", "size": "20000000", "bit_rate": "2621440"}
    }"#;

    #[test]
    fn what_ffprobe_says_is_read_into_the_duration_the_container_and_the_streams() {
        let info = FileInfo::parse(A_FILE).unwrap();
        assert_eq!(info.duration, Some(61.04));
        assert_eq!(info.format_name, "mov,mp4,m4a,3gp,3g2,mj2");
        assert_eq!(info.bit_rate, Some(2_621_440));
        assert_eq!(info.streams.len(), 3);
        let video = info.first(StreamType::Video).unwrap();
        assert_eq!(
            (video.index, video.codec.as_str(), video.bit_rate),
            (0, "h264", Some(2_500_000))
        );
        assert_eq!((video.width, video.height), (Some(1920), Some(1080)));
        let audio = info.first(StreamType::Audio).unwrap();
        assert_eq!(
            (audio.index, audio.codec.as_str(), audio.bit_rate),
            (1, "aac", Some(128_000))
        );
        assert_eq!(info.streams[2].kind, StreamType::Other);
        assert!(info.has(StreamType::Video) && info.has(StreamType::Audio));
    }

    #[test]
    fn what_is_odd_is_left_out_and_what_is_no_answer_is_refused() {
        let odd = r#"{"streams": [{"codec_type": "audio", "codec_name": "op us;rm", "bit_rate": "-5", "index": "x"}],
                      "format": {"duration": "NaN", "format_name": 7}}"#;
        let info = FileInfo::parse(odd).unwrap();
        assert_eq!(info.duration, None);
        assert_eq!(info.format_name, "");
        assert_eq!(info.streams[0].codec, "opusrm");
        assert_eq!(info.streams[0].bit_rate, None);
        assert_eq!(info.streams[0].index, 0);
        let no_format = r#"{"streams": []}"#;
        let info = FileInfo::parse(no_format).unwrap();
        assert!(info.streams.is_empty() && info.duration.is_none());
        for refused in ["", "[]", "{}", "{\"format\": {}}", "not json", "{\"streams\": 3}"] {
            assert!(FileInfo::parse(refused).is_none(), "{refused:?}");
        }
        assert_eq!(seconds(&Value::String("1e400".to_owned())), None);
        assert_eq!(seconds(&Value::String("12.5".to_owned())), Some(12.5));
        assert_eq!(number(&Value::String("007".to_owned())), Some(7));
    }

    #[test]
    fn the_question_is_rendered_with_the_fixed_flags_and_the_file_last() {
        // Paths of this system's form, so that the folder of the file is read as the system
        // reads one (a `C:\\Films` is a name without a folder on Linux).
        let here = std::env::current_dir().unwrap();
        let tools = here.join("tools");
        let file = here.join("Films").join("a.mp4");
        let run = probe_file_run(
            &tools.join("ffmpeg").join("9.1").join("ffprobe.exe"),
            &tools,
            &file,
        );
        let rendered: Vec<String> = run
            .render()
            .iter()
            .map(|word| word.to_string_lossy().into_owned())
            .collect();
        let file_text = file.to_string_lossy().into_owned();
        assert_eq!(
            rendered,
            [
                "-hide_banner",
                "-loglevel",
                "error",
                "-print_format",
                "json",
                "-show_format",
                "-show_streams",
                file_text.as_str()
            ]
        );
        assert_eq!(run.working_folder, here.join("Films"));
        assert_eq!(run.limits.output, MOST_BYTES);
    }
}
