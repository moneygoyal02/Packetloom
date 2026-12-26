//! What a probe says, read from the JSON yt-dlp prints for `--dump-single-json`
//! (docs/phase-8-plan.md, section 4.7): the fields the program uses, each held to a limit, and
//! nothing else of a document that can be megabytes long and says whatever the source said.
//!
//! The document is read as a tree of values, not into a type of the tool's own: the tool's
//! fields come and go between releases, a number may be written as a whole, a fraction or a
//! text, and what is missing or odd is left out rather than refused. What is refused is a
//! document that is no JSON, no object, or no item and no playlist.

use ipc_protocol::{
    FormatShape, MAX_SAFE_INTEGER, MediaFormat, MediaItem, MediaKind, PlaylistPreview, TransferWay, format_id,
};
use serde_json::Value;

use super::thumbnails::{Candidate, choose};

/// The most bytes of a title, a creator (docs/database.md, section 3.8).
pub const TITLE_BYTES: usize = 1024;
/// The most bytes of a container's name or a codec's.
pub const SHORT_BYTES: usize = 64;
/// The most bytes of a resolution as the source writes one.
pub const RESOLUTION_BYTES: usize = 32;
/// The most bytes of an extractor's name, and of the source's own name for the item.
pub const EXTRACTOR_BYTES: usize = 128;
pub const EXTRACTOR_ID_BYTES: usize = 256;
/// The most bytes of the source's note on a format: a line.
pub const NOTE_BYTES: usize = 256;

/// The note of the pair of streams the tool itself would merge: since Phase 9 (subphase 9B)
/// the engine fetches the two and has FFmpeg merge them after the transfer.
pub const PAIR_NOTE: &str = "merged by FFmpeg after the transfer";
/// The most bytes of an address the document names.
pub const ADDRESS_BYTES: usize = 16 * 1024;
/// The most formats read of an item; the rest are ignored (section 4.11).
pub const FORMATS_MOST: usize = 500;
/// The most chapters kept of a long mix (section 4.9).
pub const CHAPTERS_MOST: usize = 500;
/// The most headers kept of a format's own, and the most bytes of each.
const HEADERS_MOST: usize = 16;
const HEADER_BYTES: usize = 4 * 1024;

/// The headers a format may carry and still be fetched by the engine (section 4.8): what a
/// browser sends of itself, and nothing a source made up for the tool.
const PLAIN_HEADERS: &[&str] = &[
    "user-agent",
    "accept",
    "accept-language",
    "accept-encoding",
    "sec-fetch-mode",
    "referer",
];

/// The extractors whose formats are always transferred by the tool, whatever a format's record
/// says (section 4.8): a source that serves by rules of its own.
const DELEGATED_EXTRACTORS: &[&str] = &["youtube"];

/// What the tool said of an address.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Probed {
    /// One item, with its formats.
    Single(Box<ProbedItem>),
    /// A playlist, to be imported (subphase 8F).
    Playlist(ProbedPlaylist),
}

/// One item: the answer the protocol carries, and what the next subphases need beside it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProbedItem {
    /// The item as `media.probe` answers it.
    pub item: MediaItem,
    /// The address of the thumbnail chosen for it, `https` alone; `None` where the source names
    /// none that qualifies.
    pub thumbnail: Option<String>,
    /// The chapters of a long mix, the first [`CHAPTERS_MOST`].
    pub chapters: Vec<Chapter>,
    /// What a transfer needs of each format, one for each of `item.formats` in the same order.
    pub records: Vec<FormatRecord>,
}

/// What a transfer needs of a format, beside what the protocol says of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormatRecord {
    pub id: String,
    /// The address of the format's file, where the source states one and it is one address.
    pub url: Option<String>,
    /// The headers the source asks for with it, name and value.
    pub headers: Vec<(String, String)>,
    /// The tool's name for the way the format is served: `https`, `m3u8_native`, ...
    pub protocol: String,
    /// The format is served in pieces the tool joins.
    pub has_fragments: bool,
}

/// A chapter of a long mix, in whole seconds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chapter {
    pub title: Option<String>,
    pub start: u64,
    pub end: Option<u64>,
}

/// A playlist as the probe saw it, before it is imported.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProbedPlaylist {
    pub preview: PlaylistPreview,
    /// The address of the playlist as the source names it.
    pub url: Option<String>,
    pub extractor: Option<String>,
    pub extractor_id: Option<String>,
    /// The address of the thumbnail chosen for it, `https` alone; `None` where the source names
    /// none that qualifies.
    pub thumbnail: Option<String>,
    /// The entries as the source lists them, in its order, the first [`ENTRIES_MOST`]: what a
    /// flat listing says of each (subphase 8F). An entry without an address is left out.
    pub entries: Vec<ProbedEntry>,
}

/// One entry of a playlist as the source lists it, before it is probed as an item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProbedEntry {
    pub url: String,
    pub title: Option<String>,
    pub creator: Option<String>,
    /// In whole seconds.
    pub duration: Option<u64>,
}

/// How many entries of a playlist are read: what the import asks the tool for
/// (`--playlist-items 1:5000`), and what a record holds (`storage::PLAYLIST_ITEMS_LIMIT`).
pub const ENTRIES_MOST: usize = 5_000;

/// Why what the tool printed was not read.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ReadError {
    #[error("what the tool printed is not JSON: {0}")]
    NotJson(String),
    #[error("what the tool printed is JSON but not an object")]
    NotAnObject,
    #[error("what the tool printed is neither an item nor a playlist: a {0:?}")]
    NotAnItem(String),
}

/// Reads what the tool printed for the address `asked`: an item with its formats, or a
/// playlist.
///
/// # Errors
///
/// [`ReadError`].
pub fn read(printed: &[u8], asked: &str) -> Result<Probed, ReadError> {
    let object = read_document(printed)?;
    let kind = held(object.get("_type"), SHORT_BYTES).unwrap_or_else(|| "video".to_owned());
    match kind.as_str() {
        "video" => Ok(Probed::Single(Box::new(read_item(&object, asked)))),
        "playlist" | "multi_video" => Ok(Probed::Playlist(read_playlist(&object))),
        other => Err(ReadError::NotAnItem(other.to_owned())),
    }
}

/// The keys of the document that are passed over as it is read, their values never built: what
/// a source says of its captions and its comments can be the bulk of what it says, and the
/// program reads none of it. The live check of subphase 8H saw 11.2 MB of the 11.6 MB YouTube
/// printed for a video of one minute go to `automatic_captions`: 23,079 entries, the 21
/// original tracks of its dubbing in 177 languages and 7 forms each, which the pinned release
/// writes whether or not captions are asked for (`skip=translated_subs` of its extractor
/// arguments leaves the automatic ones in).
const KEYS_PASSED_OVER: &[&str] = &[
    "automatic_captions",
    "subtitles",
    "heatmap",
    "comments",
    "requested_downloads",
    "requested_subtitles",
];

/// The document as an object, read with [`KEYS_PASSED_OVER`] skipped.
fn read_document(printed: &[u8]) -> Result<serde_json::Map<String, Value>, ReadError> {
    if !printed.trim_ascii_start().starts_with(b"{") {
        // Not an object: told apart from no JSON at all by reading it as any value.
        return match serde_json::from_slice::<Value>(printed) {
            Ok(_) => Err(ReadError::NotAnObject),
            Err(error) => Err(ReadError::NotJson(error.to_string())),
        };
    }
    serde_json::from_slice::<Document>(printed)
        .map(|document| document.0)
        .map_err(|error| ReadError::NotJson(error.to_string()))
}

/// An object of the document, read key by key: a key of [`KEYS_PASSED_OVER`] has its value
/// read past without being built.
struct Document(serde_json::Map<String, Value>);

impl<'de> serde::Deserialize<'de> for Document {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct ObjectVisitor;

        impl<'de> serde::de::Visitor<'de> for ObjectVisitor {
            type Value = Document;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("an object")
            }

            fn visit_map<A: serde::de::MapAccess<'de>>(self, mut map: A) -> Result<Document, A::Error> {
                let mut object = serde_json::Map::new();
                while let Some(key) = map.next_key::<String>()? {
                    if KEYS_PASSED_OVER.contains(&key.as_str()) {
                        map.next_value::<serde::de::IgnoredAny>()?;
                    } else {
                        let value = map.next_value::<Value>()?;
                        object.insert(key, value);
                    }
                }
                Ok(Document(object))
            }
        }

        deserializer.deserialize_map(ObjectVisitor)
    }
}

fn read_item(object: &serde_json::Map<String, Value>, asked: &str) -> ProbedItem {
    let extractor = held(object.get("extractor"), EXTRACTOR_BYTES);
    let delegated_source = extractor.as_deref().is_some_and(|name| {
        DELEGATED_EXTRACTORS
            .iter()
            .any(|known| name.to_ascii_lowercase().starts_with(known))
    });
    let mut formats = Vec::new();
    let mut records = Vec::new();
    match object.get("formats").and_then(Value::as_array) {
        Some(listed) if !listed.is_empty() => {
            for entry in listed.iter().take(FORMATS_MOST) {
                if let Value::Object(format) = entry
                    && let Some((said, record)) = read_format(format, delegated_source)
                {
                    formats.push(said);
                    records.push(record);
                }
            }
        }
        _ => {
            // A direct link, which the tool describes at the top of the document.
            if let Some((said, record)) = read_format(object, delegated_source) {
                formats.push(said);
                records.push(record);
            }
        }
    }
    if let Some((said, record)) = read_pair(object, &formats) {
        formats.insert(0, said);
        records.insert(0, record);
    }
    let kind = kind_of(&formats);
    let thumbnail = {
        let candidates: Vec<Candidate> = object
            .get("thumbnails")
            .and_then(Value::as_array)
            .map(|listed| {
                listed
                    .iter()
                    .filter_map(|entry| {
                        let url = held(entry.get("url"), ADDRESS_BYTES)?;
                        Some(Candidate {
                            url,
                            width: whole(entry.get("width")),
                            height: whole(entry.get("height")),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        let fallback = held(object.get("thumbnail"), ADDRESS_BYTES);
        choose(&candidates, fallback.as_deref())
    };
    let chapters: Vec<Chapter> = object
        .get("chapters")
        .and_then(Value::as_array)
        .map(|listed| {
            listed
                .iter()
                .take(CHAPTERS_MOST)
                .filter_map(|entry| {
                    Some(Chapter {
                        title: held(entry.get("title"), TITLE_BYTES),
                        start: seconds(entry.get("start_time"))?,
                        end: seconds(entry.get("end_time")),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let item = MediaItem {
        url: held(object.get("webpage_url"), ADDRESS_BYTES)
            .or_else(|| held(object.get("original_url"), ADDRESS_BYTES))
            .unwrap_or_else(|| asked.to_owned()),
        extractor,
        extractor_id: held(object.get("id"), EXTRACTOR_ID_BYTES),
        title: held(object.get("title"), TITLE_BYTES),
        creator: held(object.get("uploader"), TITLE_BYTES)
            .or_else(|| held(object.get("channel"), TITLE_BYTES))
            .or_else(|| held(object.get("artist"), TITLE_BYTES)),
        duration: seconds(object.get("duration")),
        kind,
        has_thumbnail: thumbnail.is_some(),
        chapters: u32::try_from(chapters.len()).unwrap_or(u32::MAX),
        formats,
    };
    ProbedItem {
        item,
        thumbnail,
        chapters,
        records,
    }
}

/// One format, where it has a name the wrapper can hand to the tool; `None` otherwise.
fn read_format(
    format: &serde_json::Map<String, Value>,
    delegated_source: bool,
) -> Option<(MediaFormat, FormatRecord)> {
    let id = held(format.get("format_id"), SHORT_BYTES).filter(|id| format_id("format", id).is_ok())?;
    let video_codec = codec(format.get("vcodec"));
    let audio_codec = codec(format.get("acodec"));
    // A codec that is not named counts as present: the generic extractor names none of a
    // plain file, which has both.
    let has_video = !matches!(format.get("vcodec").and_then(Value::as_str), Some("none"));
    let has_audio = !matches!(format.get("acodec").and_then(Value::as_str), Some("none"));
    let shape = match (has_video, has_audio) {
        (true, false) => FormatShape::VideoOnly,
        (false, true) => FormatShape::AudioOnly,
        (true, true) => FormatShape::File,
        // Neither picture nor sound: a storyboard, or something else that is no media.
        (false, false) => return None,
    };
    let resolution = if shape == FormatShape::AudioOnly {
        None
    } else {
        match (whole(format.get("width")), whole(format.get("height"))) {
            (Some(width), Some(height)) if width > 0 && height > 0 => Some(format!("{width}x{height}")),
            _ => held(format.get("resolution"), RESOLUTION_BYTES).filter(|text| text != "audio only"),
        }
    };
    let (size, size_is_estimate) = match whole(format.get("filesize")) {
        Some(exact) => (Some(exact), false),
        None => (whole(format.get("filesize_approx")), true),
    };
    let bitrate = format
        .get("tbr")
        .and_then(Value::as_f64)
        .filter(|rate| rate.is_finite() && *rate > 0.0)
        .map(|kilobits| (kilobits * 1000.0).round() as u64);
    let url = held(format.get("url"), ADDRESS_BYTES);
    let protocol = held(format.get("protocol"), SHORT_BYTES).unwrap_or_default();
    let has_fragments = format
        .get("fragments")
        .and_then(Value::as_array)
        .is_some_and(|pieces| !pieces.is_empty());
    let headers: Vec<(String, String)> = format
        .get("http_headers")
        .and_then(Value::as_object)
        .map(|listed| {
            listed
                .iter()
                .take(HEADERS_MOST)
                .filter_map(|(name, value)| {
                    let value = held(Some(value), HEADER_BYTES)?;
                    let name = cut(name, SHORT_BYTES);
                    (!name.is_empty()).then_some((name, value))
                })
                .collect()
        })
        .unwrap_or_default();
    let transfer = if is_native(
        &protocol,
        url.as_deref(),
        has_fragments,
        &headers,
        delegated_source,
    ) {
        TransferWay::Native
    } else {
        TransferWay::Delegated
    };
    let said = MediaFormat {
        id: id.clone(),
        shape,
        container: held(format.get("ext"), SHORT_BYTES),
        resolution,
        video_codec,
        audio_codec,
        size,
        size_is_estimate: size.is_some() && size_is_estimate,
        bitrate,
        transfer,
        note: held(format.get("format_note"), NOTE_BYTES),
    };
    let record = FormatRecord {
        id,
        url,
        headers,
        protocol,
        has_fragments,
    };
    Some((said, record))
}

/// The pair the tool itself would merge (`requested_formats`: a video stream and an audio
/// stream), shown with the note [`PAIR_NOTE`]: never queued in Phase 8 (Decision G), and since
/// Phase 9 (subphase 9B) fetched as two streams the engine has FFmpeg merge after the transfer.
fn read_pair(
    object: &serde_json::Map<String, Value>,
    formats: &[MediaFormat],
) -> Option<(MediaFormat, FormatRecord)> {
    let requested = object.get("requested_formats").and_then(Value::as_array)?;
    if requested.len() != 2 {
        return None;
    }
    let named: Vec<&MediaFormat> = requested
        .iter()
        .filter_map(|entry| held(entry.get("format_id"), SHORT_BYTES))
        .filter_map(|id| formats.iter().find(|format| format.id == id))
        .collect();
    let [first, second] = named.as_slice() else {
        return None;
    };
    let (video, audio) = match (first.shape, second.shape) {
        (FormatShape::VideoOnly, FormatShape::AudioOnly) => (first, second),
        (FormatShape::AudioOnly, FormatShape::VideoOnly) => (second, first),
        _ => return None,
    };
    let id = format!("{}+{}", video.id, audio.id);
    if format_id("format", &id).is_err() {
        return None;
    }
    let size = match (video.size, audio.size) {
        (Some(one), Some(other)) => Some(one.saturating_add(other)),
        _ => None,
    };
    let said = MediaFormat {
        id: id.clone(),
        shape: FormatShape::Pair,
        container: video.container.clone(),
        resolution: video.resolution.clone(),
        video_codec: video.video_codec.clone(),
        audio_codec: audio.audio_codec.clone(),
        size,
        size_is_estimate: size.is_some() && (video.size_is_estimate || audio.size_is_estimate),
        bitrate: match (video.bitrate, audio.bitrate) {
            (Some(one), Some(other)) => Some(one.saturating_add(other)),
            _ => None,
        },
        transfer: TransferWay::Delegated,
        note: Some(PAIR_NOTE.to_owned()),
    };
    let record = FormatRecord {
        id,
        url: None,
        headers: Vec::new(),
        protocol: String::new(),
        has_fragments: false,
    };
    Some((said, record))
}

/// Whether the engine fetches the format itself (section 4.8): served over plain `http` or
/// `https` in one piece from one address, with no header a browser would not send of itself,
/// and from a source that serves by no rules of its own.
fn is_native(
    protocol: &str,
    url: Option<&str>,
    has_fragments: bool,
    headers: &[(String, String)],
    delegated_source: bool,
) -> bool {
    if delegated_source || has_fragments {
        return false;
    }
    if !matches!(protocol, "http" | "https") {
        return false;
    }
    let Some(url) = url else {
        return false;
    };
    let lowered = url.to_ascii_lowercase();
    if !(lowered.starts_with("https://") || lowered.starts_with("http://")) {
        return false;
    }
    headers
        .iter()
        .all(|(name, _)| PLAIN_HEADERS.contains(&name.to_ascii_lowercase().as_str()))
}

/// What the item is: sound alone where every format is, or the source names an audio
/// container and no picture; a video otherwise.
fn kind_of(formats: &[MediaFormat]) -> MediaKind {
    const AUDIO_CONTAINERS: &[&str] = &["mp3", "m4a", "aac", "ogg", "oga", "opus", "flac", "wav", "weba"];
    if formats.is_empty() {
        return MediaKind::Video;
    }
    let all_sound = formats.iter().all(|format| {
        format.shape == FormatShape::AudioOnly
            || (format.shape == FormatShape::File
                && format.video_codec.is_none()
                && format.resolution.is_none()
                && format.container.as_deref().is_some_and(|container| {
                    AUDIO_CONTAINERS.contains(&container.to_ascii_lowercase().as_str())
                }))
    });
    if all_sound {
        MediaKind::Audio
    } else {
        MediaKind::Video
    }
}

fn read_playlist(object: &serde_json::Map<String, Value>) -> ProbedPlaylist {
    let count = whole(object.get("playlist_count")).or_else(|| {
        object
            .get("entries")
            .and_then(Value::as_array)
            .map(|entries| u64::try_from(entries.len()).unwrap_or(u64::MAX))
    });
    let entries: Vec<ProbedEntry> = object
        .get("entries")
        .and_then(Value::as_array)
        .map(|listed| {
            listed
                .iter()
                .filter_map(|entry| {
                    let url = held(entry.get("url"), ADDRESS_BYTES)
                        .or_else(|| held(entry.get("webpage_url"), ADDRESS_BYTES))?;
                    Some(ProbedEntry {
                        url,
                        title: held(entry.get("title"), TITLE_BYTES),
                        creator: held(entry.get("uploader"), TITLE_BYTES)
                            .or_else(|| held(entry.get("channel"), TITLE_BYTES)),
                        duration: seconds(entry.get("duration")),
                    })
                })
                .take(ENTRIES_MOST)
                .collect()
        })
        .unwrap_or_default();
    let thumbnail = {
        let candidates: Vec<Candidate> = object
            .get("thumbnails")
            .and_then(Value::as_array)
            .map(|listed| {
                listed
                    .iter()
                    .filter_map(|entry| {
                        let url = held(entry.get("url"), ADDRESS_BYTES)?;
                        Some(Candidate {
                            url,
                            width: whole(entry.get("width")),
                            height: whole(entry.get("height")),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        let fallback = held(object.get("thumbnail"), ADDRESS_BYTES);
        choose(&candidates, fallback.as_deref())
    };
    ProbedPlaylist {
        preview: PlaylistPreview {
            title: held(object.get("title"), TITLE_BYTES),
            creator: held(object.get("uploader"), TITLE_BYTES)
                .or_else(|| held(object.get("channel"), TITLE_BYTES)),
            count,
        },
        url: held(object.get("webpage_url"), ADDRESS_BYTES)
            .or_else(|| held(object.get("original_url"), ADDRESS_BYTES)),
        extractor: held(object.get("extractor"), EXTRACTOR_BYTES),
        extractor_id: held(object.get("id"), EXTRACTOR_ID_BYTES),
        thumbnail,
        entries,
    }
}

/// A codec as the source names it, or nothing for `none` and for a codec it does not name.
fn codec(value: Option<&Value>) -> Option<String> {
    held(value, SHORT_BYTES).filter(|name| name != "none")
}

/// A text of the document, held to `most` bytes: its control characters dropped, trimmed, cut
/// at a character's boundary; `None` for a value that is no text, or an empty one.
fn held(value: Option<&Value>, most: usize) -> Option<String> {
    let text = value?.as_str()?;
    let cleaned = cut(text, most);
    (!cleaned.is_empty()).then_some(cleaned)
}

/// `text` without its control characters (a line break or a tab becomes a space, the others
/// go), trimmed, and cut at `most` bytes on a character's boundary.
fn cut(text: &str, most: usize) -> String {
    let cleaned: String = text
        .chars()
        .filter_map(|character| match character {
            '\n' | '\r' | '\t' => Some(' '),
            other if other.is_control() => None,
            other => Some(other),
        })
        .collect();
    let cleaned = cleaned.trim();
    let mut end = cleaned.len().min(most);
    while end > 0 && !cleaned.is_char_boundary(end) {
        end -= 1;
    }
    cleaned[..end].trim_end().to_owned()
}

/// A whole number of the document: written as one, as a fraction that is rounded, or as a
/// text of digits, and never beyond what a JavaScript number says exactly; `None` for anything
/// else, for a negative one and for one that is not finite.
fn whole(value: Option<&Value>) -> Option<u64> {
    let number = match value? {
        Value::Number(number) => match number.as_u64() {
            Some(exact) => exact,
            None => rounded(number.as_f64()?)?,
        },
        Value::String(text) => {
            let text = text.trim();
            match text.parse::<u64>() {
                Ok(exact) => exact,
                Err(_) => rounded(text.parse().ok()?)?,
            }
        }
        _ => return None,
    };
    Some(number.min(MAX_SAFE_INTEGER))
}

/// A fraction rounded to a whole number; `None` for a negative one and for one that is not
/// finite.
fn rounded(fraction: f64) -> Option<u64> {
    (fraction.is_finite() && fraction >= 0.0).then(|| fraction.round() as u64)
}

/// A duration of the document, in whole seconds: rounded, and `None` where it is missing,
/// negative or not finite (docs/roadmap.md, D144, point 3).
fn seconds(value: Option<&Value>) -> Option<u64> {
    whole(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texts_are_held_to_their_limits_without_control_characters() {
        assert_eq!(cut("  a\u{1}b\nc  ", 10), "ab c");
        assert_eq!(cut("héllo", 2), "h");
        assert_eq!(cut("héllo", 3), "hé");
        assert_eq!(held(Some(&Value::String(String::new())), 10), None);
        assert_eq!(held(Some(&Value::Null), 10), None);
        assert_eq!(held(Some(&Value::from(7)), 10), None);
        let long = "x".repeat(2000);
        assert_eq!(
            held(Some(&Value::String(long)), TITLE_BYTES).map(|text| text.len()),
            Some(TITLE_BYTES)
        );
    }

    #[test]
    fn numbers_are_read_whole_rounded_and_never_negative_or_infinite() {
        assert_eq!(whole(Some(&Value::from(12))), Some(12));
        assert_eq!(whole(Some(&Value::from(12.4))), Some(12));
        assert_eq!(whole(Some(&Value::from(12.5))), Some(13));
        assert_eq!(whole(Some(&Value::from(-1))), None);
        assert_eq!(whole(Some(&Value::from(-0.4))), None);
        assert_eq!(whole(Some(&Value::from(f64::NAN))), None);
        assert_eq!(whole(Some(&Value::String("300".to_owned()))), Some(300));
        assert_eq!(whole(Some(&Value::String("300.6".to_owned()))), Some(301));
        assert_eq!(whole(Some(&Value::String("soon".to_owned()))), None);
        assert_eq!(whole(Some(&Value::Null)), None);
        assert_eq!(whole(None), None);
        assert_eq!(seconds(Some(&Value::from(1e300))), Some(MAX_SAFE_INTEGER));
        assert_eq!(whole(Some(&Value::from(u64::MAX))), Some(MAX_SAFE_INTEGER));
    }

    #[test]
    fn a_format_is_native_only_when_it_is_one_plain_file_with_a_browsers_headers() {
        let plain = [
            ("User-Agent".to_owned(), "x".to_owned()),
            ("Referer".to_owned(), "y".to_owned()),
        ];
        assert!(is_native(
            "https",
            Some("https://cdn.example/a.mp4"),
            false,
            &plain,
            false
        ));
        assert!(!is_native(
            "https",
            Some("https://cdn.example/a.mp4"),
            false,
            &plain,
            true
        ));
        assert!(!is_native(
            "https",
            Some("https://cdn.example/a.mp4"),
            true,
            &plain,
            false
        ));
        assert!(!is_native(
            "m3u8_native",
            Some("https://cdn.example/a.m3u8"),
            false,
            &plain,
            false
        ));
        assert!(!is_native("https", None, false, &plain, false));
        assert!(!is_native(
            "https",
            Some("ftp://cdn.example/a.mp4"),
            false,
            &plain,
            false
        ));
        let signed = [("X-Signature".to_owned(), "x".to_owned())];
        assert!(!is_native(
            "https",
            Some("https://cdn.example/a.mp4"),
            false,
            &signed,
            false
        ));
    }

    #[test]
    fn what_is_no_json_no_object_or_no_item_is_refused_with_its_reason() {
        assert!(matches!(
            read(b"not json", "https://x.example/"),
            Err(ReadError::NotJson(_))
        ));
        assert!(matches!(
            read(b"{\"title\": ", "https://x.example/"),
            Err(ReadError::NotJson(_))
        ));
        assert_eq!(read(b"[1, 2]", "https://x.example/"), Err(ReadError::NotAnObject));
        assert_eq!(
            read(b"  \"text\"", "https://x.example/"),
            Err(ReadError::NotAnObject)
        );
        assert_eq!(
            read(br#"{"_type": "url"}"#, "https://x.example/"),
            Err(ReadError::NotAnItem("url".to_owned()))
        );
    }

    /// The captions, the comments and the rest of [`KEYS_PASSED_OVER`] are read past: a
    /// document whose bulk is captions, as YouTube's is (the live check of 8H), is read for
    /// what the program uses of it, and the keys passed over are not in what was read.
    #[test]
    fn the_keys_the_program_never_reads_are_passed_over_without_being_built() {
        let mut printed =
            String::from(r#"{"_type": "video", "id": "a1", "title": "A title", "automatic_captions": {"#);
        for language in 0..2_000 {
            if language > 0 {
                printed.push(',');
            }
            printed.push_str(&format!(
                r#""l{language}": [{{"ext": "vtt", "url": "https://captions.example/{language}?tlang=l{language}", "name": "L{language}", "nested": {{"deep": [1, 2, {{"deeper": null}}]}}}}]"#
            ));
        }
        printed.push_str(r#"}, "subtitles": {"en": [{"ext": "vtt", "url": "https://captions.example/en"}]}, "comments": [{"text": "x"}], "heatmap": [{"start_time": 0, "value": 1}], "formats": [{"format_id": "0", "url": "https://files.example/a.webm", "ext": "webm", "vcodec": "vp9", "acodec": "opus", "protocol": "https"}], "duration": 23.4}"#);
        assert!(printed.len() > 200_000, "{}", printed.len());
        let object = read_document(printed.as_bytes()).unwrap();
        for key in KEYS_PASSED_OVER {
            assert!(!object.contains_key(*key), "{key}");
        }
        assert_eq!(object.get("title").and_then(Value::as_str), Some("A title"));
        assert_eq!(object.len(), 5, "{:?}", object.keys().collect::<Vec<_>>());
        let Probed::Single(item) = read(printed.as_bytes(), "https://x.example/").unwrap() else {
            panic!("an item was expected");
        };
        assert_eq!(item.item.title.as_deref(), Some("A title"));
        assert_eq!(item.item.duration, Some(23));
        assert_eq!(item.item.formats.len(), 1);
        // A key passed over that holds broken JSON is still read past as JSON: the document
        // is refused as no JSON, not read with a hole.
        assert!(matches!(
            read(br#"{"title": "t", "comments": [1, 2"#, "https://x.example/"),
            Err(ReadError::NotJson(_))
        ));
    }

    /// A probe asks for `bestvideo+bestaudio/best` (`Argument::BestPair`, subphase 9D): where
    /// the source has no streams apart, the tool falls back to `best` and prints no
    /// `requested_formats`, and the reader names no pair; a `requested_formats` of one entry,
    /// or of two streams of the same shape, names none either.
    #[test]
    fn a_source_of_one_file_or_of_sound_alone_names_no_pair() {
        let formats_of = |document: &str| {
            let Probed::Single(item) = read(document.as_bytes(), "https://x.example/").unwrap() else {
                panic!("an item was expected");
            };
            item.item.formats
        };
        let one_file = r#"{"_type": "video", "id": "f1", "title": "One file", "format_id": "18", "formats": [{"format_id": "18", "url": "https://files.example/a.mp4", "ext": "mp4", "vcodec": "avc1", "acodec": "mp4a", "protocol": "https"}]}"#;
        let formats = formats_of(one_file);
        assert_eq!(formats.len(), 1);
        assert_eq!(formats[0].shape, FormatShape::File);
        let sound_alone = r#"{"_type": "video", "id": "s1", "title": "Sound", "format_id": "a2", "formats": [{"format_id": "a1", "url": "https://files.example/a.mp3", "ext": "mp3", "vcodec": "none", "acodec": "mp3", "protocol": "https"}, {"format_id": "a2", "url": "https://files.example/a.m4a", "ext": "m4a", "vcodec": "none", "acodec": "mp4a", "protocol": "https"}]}"#;
        let formats = formats_of(sound_alone);
        assert_eq!(formats.len(), 2);
        assert!(
            formats
                .iter()
                .all(|format| format.shape == FormatShape::AudioOnly)
        );
        let one_requested = r#"{"_type": "video", "id": "r1", "title": "One requested", "requested_formats": [{"format_id": "a1"}], "formats": [{"format_id": "a1", "url": "https://files.example/a.mp3", "ext": "mp3", "vcodec": "none", "acodec": "mp3", "protocol": "https"}]}"#;
        let formats = formats_of(one_requested);
        assert_eq!(formats.len(), 1);
        assert_eq!(formats[0].shape, FormatShape::AudioOnly);
        let two_of_a_kind = r#"{"_type": "video", "id": "r2", "title": "Two of a kind", "requested_formats": [{"format_id": "a1"}, {"format_id": "a2"}], "formats": [{"format_id": "a1", "url": "https://files.example/a.mp3", "ext": "mp3", "vcodec": "none", "acodec": "mp3", "protocol": "https"}, {"format_id": "a2", "url": "https://files.example/a.m4a", "ext": "m4a", "vcodec": "none", "acodec": "mp4a", "protocol": "https"}]}"#;
        let formats = formats_of(two_of_a_kind);
        assert_eq!(formats.len(), 2);
        assert!(formats.iter().all(|format| format.shape != FormatShape::Pair));
    }
}
