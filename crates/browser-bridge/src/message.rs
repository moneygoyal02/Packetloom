//! The one message of the browser, and the one answer: the framing the browsers define, the
//! five types of `api.md` §2.2, and the limits of §2.3 held before anything of the message is
//! made into a request.
//!
//! A message is read as bytes of a bounded length, parsed as exactly one of the five types with
//! no field the type does not have, and held to every limit field by field. What comes out is
//! a [`Message`]: the id to echo, and the request, built from the validated fields and nothing
//! else. The bytes of the message are not kept, and no value of them but the validated fields
//! reaches the engine (docs/security.md, section 7).

use std::io::{self, Read, Write};

use ipc_protocol::{
    AddUrlsParams, BrowserName, CaptureItem, CaptureParams, MAX_SAFE_INTEGER, MEDIA_URLS_MOST, MIME_BYTES,
    OfferMediaParams, browser_address, browser_file_name, limits,
};
use serde::Deserialize;
use serde_json::Value;

/// The most a message may be, in bytes (docs/api.md, section 2.3). A longer length is refused
/// before a byte of the message is read.
pub const MOST_BYTES: usize = 1024 * 1024;

/// The longest id a message may carry: it is echoed in the answer, and nothing else is done
/// with it.
pub const ID_BYTES: usize = 64;

/// The version of the native-messaging protocol (docs/api.md, section 2.2).
pub const VERSION: u32 = 1;

/// Why no message could be read.
#[derive(Debug, PartialEq, Eq)]
pub enum Framing {
    /// The input ended before a message: nothing is there to answer.
    Ended,
    /// The length said more than [`MOST_BYTES`]: nothing of the message was read.
    TooLarge(u32),
    /// The input ended inside the message.
    Short,
}

/// Reads the one message: four bytes of length in the machine's byte order, then that many
/// bytes. Above [`MOST_BYTES`] nothing of the message is read.
///
/// # Errors
///
/// [`Framing`] says what was wrong with the input.
pub fn read(input: &mut dyn Read) -> Result<Vec<u8>, Framing> {
    let mut length = [0_u8; 4];
    input.read_exact(&mut length).map_err(|_| Framing::Ended)?;
    let length = u32::from_ne_bytes(length);
    let count = usize::try_from(length).map_err(|_| Framing::TooLarge(length))?;
    if count > MOST_BYTES {
        return Err(Framing::TooLarge(length));
    }
    let mut bytes = vec![0_u8; count];
    input.read_exact(&mut bytes).map_err(|_| Framing::Short)?;
    Ok(bytes)
}

/// Writes one answer as the browsers read one: the length, then the JSON.
///
/// # Errors
///
/// If the output takes nothing, or the answer is longer than a length of four bytes can say.
pub fn write(output: &mut dyn Write, answer: &Value) -> io::Result<()> {
    let bytes = serde_json::to_vec(answer)?;
    let length = u32::try_from(bytes.len()).map_err(|_| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            "the answer is too long for the browser",
        )
    })?;
    output.write_all(&length.to_ne_bytes())?;
    output.write_all(&bytes)?;
    output.flush()
}

/// What the bridge asks the engine for a message: the request, built from the validated
/// fields.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ask {
    /// Whether the engine runs: the handshake, and nothing more.
    Ping,
    /// `bridge.status`.
    Status,
    /// `bridge.capture`.
    Capture(CaptureParams),
    /// `bridge.add_urls`.
    AddUrls(AddUrlsParams),
    /// `bridge.offer_media` (Phase 8, subphase 8G).
    OfferMedia(OfferMediaParams),
}

/// One message, read and validated.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    /// The id of the message, echoed in the answer.
    pub id: String,
    pub ask: Ask,
}

/// Why a message was refused: the reason of the vocabulary of `api.md` §2.2, and what was wrong,
/// in words that name the field and never its value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    /// The id, where it could be read and was one.
    pub id: Option<String>,
    pub reason: &'static str,
    pub message: String,
}

/// The id of a message, read before the rest so that a refusal can echo it.
#[derive(Deserialize)]
struct Head {
    #[serde(default)]
    id: Option<String>,
}

/// An id is 1 to [`ID_BYTES`] bytes without a control character.
fn is_an_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= ID_BYTES && !id.chars().any(char::is_control)
}

/// The message as it comes, one of the five types by `type` and with no field the type does
/// not have. The fields are read as their types and no other: a size that is a string is not a
/// size, and a list of links that is one link is not a list.
#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
enum Wire {
    Ping {
        v: u32,
        id: String,
    },
    Status {
        v: u32,
        id: String,
    },
    Capture {
        v: u32,
        id: String,
        browser: BrowserName,
        item: CaptureItem,
    },
    AddUrls {
        v: u32,
        id: String,
        browser: BrowserName,
        urls: Vec<String>,
        #[serde(default)]
        page: Option<String>,
    },
    /// The media of a page, found at the user's click (Phase 8, subphase 8G): the page to look
    /// up and the addresses of its media elements, which may be none. Nothing else of the page:
    /// the protocol's `title` is not a field of the message (D150), and one that carries it is
    /// refused as any message with a field its type does not have.
    OfferMedia {
        v: u32,
        id: String,
        browser: BrowserName,
        page: String,
        urls: Vec<String>,
    },
}

/// What a message that could not be read is told, without what it held: the reader's words
/// for a field of the wrong type repeat the value, which may be a cookie of the browser's
/// session (Phase 8, subphase 8B), and are replaced; its words for a missing or an unknown
/// field, or for text that is no JSON, name no value and are kept.
fn without_the_value(error: &serde_json::Error) -> String {
    let words = error.to_string();
    if words.starts_with("invalid type")
        || words.starts_with("invalid value")
        || words.starts_with("invalid length")
    {
        "a field is of the wrong type or holds a value of the wrong form".to_owned()
    } else {
        words
    }
}

/// Parses and validates one message.
///
/// # Errors
///
/// A [`Refusal`] with the reason: `message_invalid` for what is no message of the five types,
/// or carries a field it should not, or a field of the wrong type, or a value beyond a limit
/// the other reasons do not name; `url_invalid` for an address that is none, or too long, or
/// not of `http` or `https`; `name_invalid` for a file name that is none; `too_many_urls` for
/// more than a thousand links, or more than a hundred addresses of media.
pub fn parse(bytes: &[u8]) -> Result<Message, Refusal> {
    // The id first, so that it is echoed even where the rest of the message is refused: an
    // object with an `id` that is one, whatever else it holds. An object alone: serde reads a
    // struct from a sequence as well, by the position of its fields, and the first element of
    // an array is no id of a message (found by the property tests of Phase 11, subphase 11F).
    let is_an_object = bytes
        .iter()
        .find(|byte| !byte.is_ascii_whitespace())
        .is_some_and(|byte| *byte == b'{');
    let id = is_an_object
        .then(|| serde_json::from_slice::<Head>(bytes).ok())
        .flatten()
        .and_then(|head| head.id)
        .filter(|id| is_an_id(id));
    let wire: Wire = serde_json::from_slice(bytes).map_err(|error| Refusal {
        id: id.clone(),
        reason: "message_invalid",
        message: format!("the message could not be read: {}", without_the_value(&error)),
    })?;
    let (v, id) = match &wire {
        Wire::Ping { v, id } | Wire::Status { v, id } => (*v, id),
        Wire::Capture { v, id, .. } | Wire::AddUrls { v, id, .. } | Wire::OfferMedia { v, id, .. } => {
            (*v, id)
        }
    };
    if !is_an_id(id) {
        return Err(Refusal {
            id: None,
            reason: "message_invalid",
            message: format!("id must be 1 to {ID_BYTES} bytes without control characters"),
        });
    }
    let id = id.clone();
    if v != VERSION {
        return Err(Refusal {
            id: Some(id),
            reason: "message_invalid",
            message: format!("v must be {VERSION}"),
        });
    }
    let refused = |reason: &'static str, message: String| Refusal {
        id: Some(id.clone()),
        reason,
        message,
    };
    let ask = match wire {
        Wire::Ping { .. } => Ask::Ping,
        Wire::Status { .. } => Ask::Status,
        Wire::Capture { browser, item, .. } => {
            browser_address("item.url", &item.url).map_err(|error| refused("url_invalid", error.message))?;
            for (field, address) in [
                ("item.final_url", &item.final_url),
                ("item.referrer", &item.referrer),
            ] {
                if let Some(address) = address {
                    browser_address(field, address).map_err(|error| refused("url_invalid", error.message))?;
                }
            }
            if let Some(name) = &item.filename {
                browser_file_name("item.filename", name)
                    .map_err(|error| refused("name_invalid", error.message))?;
            }
            if let Some(mime) = &item.mime
                && (mime.len() > MIME_BYTES || mime.chars().any(char::is_control))
            {
                return Err(refused(
                    "message_invalid",
                    format!("item.mime must be at most {MIME_BYTES} bytes without control characters"),
                ));
            }
            if item.size.is_some_and(|size| size > MAX_SAFE_INTEGER) {
                return Err(refused(
                    "message_invalid",
                    "item.size must not exceed 2^53 - 1".to_owned(),
                ));
            }
            // The request, field by field: nothing of the message is in it but these.
            let params = CaptureParams {
                browser,
                item: CaptureItem {
                    url: item.url,
                    final_url: item.final_url,
                    referrer: item.referrer,
                    filename: item.filename,
                    mime: item.mime,
                    size: item.size,
                    incognito: item.incognito,
                    // The session of the browser (Phase 8, subphase 8B): the cookies as records
                    // and the user agent, each held to the protocol's limits below, field by
                    // field, before the message is a request. Nothing of them is logged or
                    // answered (`CaptureItem` prints neither), and an empty list is no session.
                    cookies: item.cookies.filter(|records| !records.is_empty()),
                    user_agent: item.user_agent,
                },
            };
            // And the protocol's own check of the same, which the engine makes again: the
            // addresses and the name once more, and the session's records (at most 200, each
            // of cookie characters within its length, a domain in lower case without a dot
            // first or last, a path from `/`), the header they make (at most 16 KiB) and the
            // user agent (at most 1 KiB of printable ASCII). A refusal names the field and
            // never a value.
            params
                .validate()
                .map_err(|error| refused("message_invalid", error.message))?;
            Ask::Capture(params)
        }
        Wire::AddUrls {
            browser, urls, page, ..
        } => {
            if urls.is_empty() {
                return Err(refused(
                    "message_invalid",
                    "urls must name at least one link".to_owned(),
                ));
            }
            if urls.len() > limits::MANY {
                return Err(refused(
                    "too_many_urls",
                    format!("urls must name at most {} links", limits::MANY),
                ));
            }
            for url in &urls {
                browser_address("urls", url).map_err(|error| refused("url_invalid", error.message))?;
            }
            if let Some(page) = &page {
                browser_address("page", page).map_err(|error| refused("url_invalid", error.message))?;
            }
            let params = AddUrlsParams { browser, urls, page };
            params
                .validate()
                .map_err(|error| refused("message_invalid", error.message))?;
            Ask::AddUrls(params)
        }
        Wire::OfferMedia {
            browser, page, urls, ..
        } => {
            // The page is an address, as the links of an offer are; the addresses of the media
            // are at most a hundred (the window's dialog lists them, and a page holds no more
            // that matter), and may be none: the page itself is then what is offered, to be
            // looked up. The request carries no title (D150): the protocol's field stays `None`.
            browser_address("page", &page).map_err(|error| refused("url_invalid", error.message))?;
            if urls.len() > MEDIA_URLS_MOST {
                return Err(refused(
                    "too_many_urls",
                    format!("urls must name at most {MEDIA_URLS_MOST} addresses"),
                ));
            }
            for url in &urls {
                browser_address("urls", url).map_err(|error| refused("url_invalid", error.message))?;
            }
            let params = OfferMediaParams {
                browser,
                page,
                title: None,
                urls,
            };
            params
                .validate()
                .map_err(|error| refused("message_invalid", error.message))?;
            Ask::OfferMedia(params)
        }
    };
    Ok(Message { id, ask })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn framed(bytes: &[u8]) -> Vec<u8> {
        let mut framed = u32::try_from(bytes.len()).unwrap().to_ne_bytes().to_vec();
        framed.extend_from_slice(bytes);
        framed
    }

    #[test]
    fn a_message_is_read_by_its_length_and_a_long_one_is_not_read_at_all() {
        let mut input: &[u8] = &framed(b"{}");
        assert_eq!(read(&mut input).unwrap(), b"{}");
        assert!(input.is_empty());

        let mut nothing: &[u8] = &[];
        assert_eq!(read(&mut nothing).unwrap_err(), Framing::Ended);
        let mut half: &[u8] = &[2, 0];
        assert_eq!(read(&mut half).unwrap_err(), Framing::Ended);

        // A length beyond the limit: refused, with nothing of what follows read.
        let too_long = u32::try_from(MOST_BYTES + 1).unwrap();
        let mut long: Vec<u8> = too_long.to_ne_bytes().to_vec();
        long.extend_from_slice(b"{\"v\":1}");
        let mut long_input: &[u8] = &long;
        assert_eq!(read(&mut long_input).unwrap_err(), Framing::TooLarge(too_long));
        assert_eq!(long_input.len(), 7, "nothing after the length was read");
        let mut largest: &[u8] = &u32::MAX.to_ne_bytes();
        assert_eq!(read(&mut largest).unwrap_err(), Framing::TooLarge(u32::MAX));

        // One that ends inside the message.
        let mut cut: &[u8] = &framed(b"{\"v\":1}")[..6];
        assert_eq!(read(&mut cut).unwrap_err(), Framing::Short);

        // Exactly the limit is read.
        let at_the_limit = vec![b' '; MOST_BYTES];
        let mut input: &[u8] = &framed(&at_the_limit);
        assert_eq!(read(&mut input).unwrap().len(), MOST_BYTES);
    }

    #[test]
    fn an_answer_is_written_with_its_length_first() {
        let mut output = Vec::new();
        write(&mut output, &json!({ "v": 1, "ok": true })).unwrap();
        let (length, body) = output.split_at(4);
        assert_eq!(
            u32::from_ne_bytes(length.try_into().unwrap()),
            u32::try_from(body.len()).unwrap()
        );
        assert_eq!(
            serde_json::from_slice::<Value>(body).unwrap(),
            json!({ "v": 1, "ok": true })
        );
    }

    fn parsed(value: Value) -> Result<Message, Refusal> {
        parse(&serde_json::to_vec(&value).unwrap())
    }

    fn reason_of(value: Value) -> &'static str {
        parsed(value).unwrap_err().reason
    }

    #[test]
    fn each_of_the_five_types_is_read_with_its_fields_and_no_other() {
        assert_eq!(
            parsed(json!({ "v": 1, "id": "a1", "type": "ping" })).unwrap(),
            Message {
                id: "a1".to_owned(),
                ask: Ask::Ping
            }
        );
        assert_eq!(
            parsed(json!({ "v": 1, "id": "a2", "type": "status" }))
                .unwrap()
                .ask,
            Ask::Status
        );
        let capture = parsed(json!({
            "v": 1, "id": "b0f1c2", "type": "capture", "browser": "edge",
            "item": {
                "url": "https://example.org/file.zip", "final_url": "https://cdn.example.org/f/abc",
                "referrer": "https://example.org/downloads", "filename": "file.zip",
                "mime": "application/zip", "size": 73400320, "incognito": false
            }
        }))
        .unwrap();
        let Ask::Capture(params) = capture.ask else {
            panic!("{capture:?}");
        };
        assert_eq!(params.browser, BrowserName::Edge);
        assert_eq!(params.item.url, "https://example.org/file.zip");
        assert_eq!(
            params.item.final_url.as_deref(),
            Some("https://cdn.example.org/f/abc")
        );
        assert_eq!(params.item.filename.as_deref(), Some("file.zip"));
        assert_eq!(params.item.size, Some(73_400_320));
        assert!(!params.item.incognito);
        let links = parsed(json!({
            "v": 1, "id": "c3", "type": "add_urls", "browser": "firefox",
            "urls": ["https://example.org/a", "http://example.org/b"], "page": "https://example.org/"
        }))
        .unwrap();
        let Ask::AddUrls(params) = links.ask else {
            panic!("{links:?}");
        };
        assert_eq!(params.browser, BrowserName::Firefox);
        assert_eq!(params.urls.len(), 2);
        assert_eq!(params.page.as_deref(), Some("https://example.org/"));
        // The media of a page (Phase 8, subphase 8G): the page with its addresses, or the page
        // alone; the request's title is none in either case (D150).
        let media = parsed(json!({
            "v": 1, "id": "d4", "type": "offer_media", "browser": "edge",
            "page": "https://example.org/watch?v=1",
            "urls": ["https://cdn.example.org/film.mp4", "http://cdn.example.org/film.mp3"]
        }))
        .unwrap();
        let Ask::OfferMedia(params) = media.ask else {
            panic!("{media:?}");
        };
        assert_eq!(
            params,
            OfferMediaParams {
                browser: BrowserName::Edge,
                page: "https://example.org/watch?v=1".to_owned(),
                title: None,
                urls: vec![
                    "https://cdn.example.org/film.mp4".to_owned(),
                    "http://cdn.example.org/film.mp3".to_owned()
                ],
            }
        );
        let page_alone = parsed(json!({
            "v": 1, "id": "d5", "type": "offer_media", "browser": "firefox",
            "page": "https://example.org/show", "urls": []
        }))
        .unwrap();
        let Ask::OfferMedia(params) = page_alone.ask else {
            panic!("{page_alone:?}");
        };
        assert_eq!(params.title, None);
        assert!(params.urls.is_empty());

        // A field the type does not have, at the top and inside the item; a type that is none;
        // a version that is not this one; a browser that is no word of the vocabulary; a field
        // of the wrong type; and no JSON at all.
        for wrong in [
            json!({ "v": 1, "id": "x", "type": "ping", "extra": true }),
            json!({ "v": 1, "id": "x", "type": "ping", "item": { "url": "https://a.example/", "incognito": false } }),
            json!({ "v": 1, "id": "x", "type": "capture", "browser": "edge",
                    "item": { "url": "https://a.example/f", "incognito": false, "cookies": "a=b" } }),
            json!({ "v": 1, "id": "x", "type": "capture", "browser": "edge",
                    "item": { "url": "https://a.example/f" } }),
            json!({ "v": 1, "id": "x", "type": "capture", "item": { "url": "https://a.example/f", "incognito": false } }),
            json!({ "v": 1, "id": "x", "type": "capture", "browser": "lynx",
                    "item": { "url": "https://a.example/f", "incognito": false } }),
            json!({ "v": 1, "id": "x", "type": "capture", "browser": "edge",
                    "item": { "url": "https://a.example/f", "incognito": false, "size": "123" } }),
            json!({ "v": 1, "id": "x", "type": "capture", "browser": "edge",
                    "item": { "url": "https://a.example/f", "incognito": false, "size": -1 } }),
            json!({ "v": 1, "id": "x", "type": "capture", "browser": "edge",
                    "item": { "url": "https://a.example/f", "incognito": "no" } }),
            json!({ "v": 1, "id": "x", "type": "open" }),
            json!({ "v": 1, "id": "x" }),
            json!({ "v": 2, "id": "x", "type": "ping" }),
            json!({ "v": "1", "id": "x", "type": "ping" }),
            json!({ "id": "x", "type": "ping" }),
            json!({ "v": 1, "type": "ping" }),
            json!({ "v": 1, "id": 7, "type": "ping" }),
            json!({ "v": 1, "id": "", "type": "ping" }),
            json!({ "v": 1, "id": "a\nb", "type": "ping" }),
            json!({ "v": 1, "id": "i".repeat(ID_BYTES + 1), "type": "ping" }),
            json!({ "v": 1, "id": "x", "type": "add_urls", "browser": "edge", "urls": "https://a.example/" }),
            json!({ "v": 1, "id": "x", "type": "add_urls", "browser": "edge", "urls": [] }),
            json!({ "v": 1, "id": "x", "type": "offer_media", "browser": "edge", "urls": [] }),
            json!({ "v": 1, "id": "x", "type": "offer_media", "browser": "edge", "page": "https://a.example/" }),
            json!({ "v": 1, "id": "x", "type": "offer_media", "browser": "edge", "page": "https://a.example/", "urls": "https://a.example/f" }),
            json!({ "v": 1, "id": "x", "type": "offer_media", "browser": "edge", "page": "https://a.example/", "urls": [], "title": "A film" }),
            json!({ "v": 1, "id": "x", "type": "offer_media", "browser": "edge", "page": "https://a.example/", "urls": [], "cookies": [] }),
            json!({ "v": 1, "id": "x", "type": "offer_media", "browser": "edge", "page": "https://a.example/", "urls": [], "item": { "url": "https://a.example/f", "incognito": false } }),
            json!([1, 2]),
            json!("ping"),
        ] {
            assert_eq!(reason_of(wrong.clone()), "message_invalid", "{wrong}");
        }
        assert_eq!(parse(b"{\"v\":1,").unwrap_err().reason, "message_invalid");
        assert_eq!(parse(b"").unwrap_err().reason, "message_invalid");
        assert_eq!(parse(&[0xff, 0xfe]).unwrap_err().reason, "message_invalid");

        // The id is echoed where it could be read and was one, whatever else was wrong: not
        // for an id that is none, and not where the message is no object.
        let with_id = parsed(json!({ "v": 2, "id": "echo", "type": "ping" })).unwrap_err();
        assert_eq!(with_id.id.as_deref(), Some("echo"));
        let unknown_field = parsed(json!({ "v": 1, "id": "echo", "type": "ping", "extra": 1 })).unwrap_err();
        assert_eq!(unknown_field.id.as_deref(), Some("echo"));
        let no_object = parse(b"[1]").unwrap_err();
        assert_eq!(no_object.id, None);
        let without = parsed(json!({ "v": 1, "id": "", "type": "ping" })).unwrap_err();
        assert_eq!(without.id, None);
    }

    /// One cookie record as the extension writes it, with `extra` fields folded in.
    fn record(name: &str, value: &str, domain: &str, path: &str, extra: Value) -> Value {
        let mut record = json!({
            "name": name, "value": value, "domain": domain, "host_only": true, "path": path, "secure": false
        });
        if let (Some(record), Some(extra)) = (record.as_object_mut(), extra.as_object()) {
            for (key, value) in extra {
                record.insert(key.clone(), value.clone());
            }
        }
        record
    }

    #[test]
    fn every_limit_of_the_bridge_is_held_with_its_own_reason() {
        let capture =
            |item: Value| json!({ "v": 1, "id": "x", "type": "capture", "browser": "chrome", "item": item });
        let long_url = format!("https://example.org/{}", "a".repeat(16 * 1024));
        for (item, reason) in [
            (
                json!({ "url": "ftp://example.org/f", "incognito": false }),
                "url_invalid",
            ),
            (
                json!({ "url": "javascript:alert(1)", "incognito": false }),
                "url_invalid",
            ),
            (json!({ "url": "", "incognito": false }), "url_invalid"),
            (json!({ "url": long_url, "incognito": false }), "url_invalid"),
            (
                json!({ "url": "https://a.example/f", "final_url": "file:///etc/passwd", "incognito": false }),
                "url_invalid",
            ),
            (
                json!({ "url": "https://a.example/f", "referrer": "about:blank", "incognito": false }),
                "url_invalid",
            ),
            (
                json!({ "url": "https://a.example/f", "filename": "a/b", "incognito": false }),
                "name_invalid",
            ),
            (
                json!({ "url": "https://a.example/f", "filename": "a\\b", "incognito": false }),
                "name_invalid",
            ),
            (
                json!({ "url": "https://a.example/f", "filename": "..", "incognito": false }),
                "name_invalid",
            ),
            (
                json!({ "url": "https://a.example/f", "filename": "", "incognito": false }),
                "name_invalid",
            ),
            (
                json!({ "url": "https://a.example/f", "filename": "n".repeat(256), "incognito": false }),
                "name_invalid",
            ),
            (
                json!({ "url": "https://a.example/f", "filename": "a\u{0}b", "incognito": false }),
                "name_invalid",
            ),
            (
                json!({ "url": "https://a.example/f", "mime": "m".repeat(256), "incognito": false }),
                "message_invalid",
            ),
            (
                json!({ "url": "https://a.example/f", "size": u64::MAX, "incognito": false }),
                "message_invalid",
            ),
            // The session (Phase 8, subphase 8B): a record that is no record, a field of a
            // record that is missing or unknown, a name or a value of other characters, a
            // domain with a dot first or last or in capitals, a path not from `/`, a record
            // beyond its length, too many records, a header beyond 16 KiB, and a user agent
            // that is empty, too long or not printable ASCII.
            (
                json!({ "url": "https://a.example/f", "incognito": false, "cookies": "sid=canary-value-3c1a" }),
                "message_invalid",
            ),
            (
                json!({ "url": "https://a.example/f", "incognito": false, "cookies": [{ "name": "sid", "value": "canary-value-3c1a" }] }),
                "message_invalid",
            ),
            (
                json!({ "url": "https://a.example/f", "incognito": false, "cookies": [record("sid", "canary-value-3c1a", "a.example", "/", json!({ "same_site": "lax" }))] }),
                "message_invalid",
            ),
            (
                json!({ "url": "https://a.example/f", "incognito": false, "cookies": [record("s id", "canary-value-3c1a", "a.example", "/", json!({}))] }),
                "message_invalid",
            ),
            (
                json!({ "url": "https://a.example/f", "incognito": false, "cookies": [record("sid", "canary-value-3c1a;", "a.example", "/", json!({}))] }),
                "message_invalid",
            ),
            (
                json!({ "url": "https://a.example/f", "incognito": false, "cookies": [record("sid", "canary-value-3c1a", ".a.example", "/", json!({}))] }),
                "message_invalid",
            ),
            (
                json!({ "url": "https://a.example/f", "incognito": false, "cookies": [record("sid", "canary-value-3c1a", "a.example.", "/", json!({}))] }),
                "message_invalid",
            ),
            (
                json!({ "url": "https://a.example/f", "incognito": false, "cookies": [record("sid", "canary-value-3c1a", "A.example", "/", json!({}))] }),
                "message_invalid",
            ),
            (
                json!({ "url": "https://a.example/f", "incognito": false, "cookies": [record("sid", "canary-value-3c1a", "a.example", "private", json!({}))] }),
                "message_invalid",
            ),
            (
                json!({ "url": "https://a.example/f", "incognito": false, "cookies": [record(&"n".repeat(4097), "canary-value-3c1a", "a.example", "/", json!({}))] }),
                "message_invalid",
            ),
            (
                json!({ "url": "https://a.example/f", "incognito": false, "cookies": [record("sid", &"v".repeat(4097), "a.example", "/", json!({}))] }),
                "message_invalid",
            ),
            (
                json!({ "url": "https://a.example/f", "incognito": false, "cookies": [record("sid", "canary-value-3c1a", "a.example", &format!("/{}", "p".repeat(1024)), json!({}))] }),
                "message_invalid",
            ),
            (
                json!({ "url": "https://a.example/f", "incognito": false, "cookies": (0..201).map(|number| record(&format!("c{number}"), "canary-value-3c1a", "a.example", "/", json!({}))).collect::<Vec<_>>() }),
                "message_invalid",
            ),
            (
                json!({ "url": "https://a.example/f", "incognito": false, "cookies": (0..5).map(|number| record(&format!("c{number}"), &"v".repeat(4000), "a.example", "/", json!({}))).collect::<Vec<_>>() }),
                "message_invalid",
            ),
            (
                json!({ "url": "https://a.example/f", "incognito": false, "user_agent": "" }),
                "message_invalid",
            ),
            (
                json!({ "url": "https://a.example/f", "incognito": false, "user_agent": "u".repeat(1025) }),
                "message_invalid",
            ),
            (
                json!({ "url": "https://a.example/f", "incognito": false, "user_agent": "Mozilla/5.0 (caf\u{e9})" }),
                "message_invalid",
            ),
            (
                json!({ "url": "https://a.example/f", "incognito": false, "user_agent": "Mozilla/5.0\n(x)" }),
                "message_invalid",
            ),
        ] {
            let refused = parsed(capture(item.clone())).unwrap_err();
            assert_eq!(refused.reason, reason, "{item}: {}", refused.message);
            assert_eq!(refused.id.as_deref(), Some("x"));
            // The words name the field, never the value: not the address, not a cookie.
            assert!(!refused.message.contains("example.org"), "{}", refused.message);
            assert!(!refused.message.contains("canary-value"), "{}", refused.message);
            assert!(!refused.message.contains("Mozilla"), "{}", refused.message);
        }
        // Two hundred records whose header is 16 KiB to the byte pass, with the largest user
        // agent; one byte more of either is refused above.
        let at_the_limit = capture(json!({
            "url": "https://a.example/f", "incognito": false,
            "cookies": (0..200).map(|number| record(&format!("c{number:03}"), &"v".repeat(16 * 1024 / 200 - 4 - 3), "a.example", "/", json!({}))).collect::<Vec<_>>(),
            "user_agent": "u".repeat(1024)
        }));
        assert!(parsed(at_the_limit).is_ok());
        // The largest name, the largest kind, the largest size and the largest address pass.
        let largest = capture(json!({
            "url": format!("https://example.org/{}", "a".repeat(16 * 1024 - 20)),
            "filename": "n".repeat(255), "mime": "m".repeat(255), "size": MAX_SAFE_INTEGER, "incognito": true
        }));
        assert!(parsed(largest).is_ok());

        let links = |urls: Vec<String>, page: Option<&str>| json!({ "v": 1, "id": "y", "type": "add_urls", "browser": "brave", "urls": urls, "page": page });
        let many = |count: usize| {
            (0..count)
                .map(|index| format!("https://example.org/{index}"))
                .collect::<Vec<_>>()
        };
        assert!(parsed(links(many(1000), None)).is_ok());
        assert_eq!(reason_of(links(many(1001), None)), "too_many_urls");
        assert_eq!(
            reason_of(links(
                vec!["https://a.example/".to_owned(), "ftp://a.example/".to_owned()],
                None
            )),
            "url_invalid"
        );
        assert_eq!(reason_of(links(many(1), Some("about:blank"))), "url_invalid");

        // The media of a page (Phase 8, subphase 8G): a hundred addresses pass and one more
        // does not; the page and each address are held as the links are, and the refusal
        // names no value. The request carries no title (D150): a message with one is refused
        // above, as any message with a field its type does not have.
        let media = |page: &str, urls: Vec<String>| json!({ "v": 1, "id": "z", "type": "offer_media", "browser": "chrome", "page": page, "urls": urls });
        assert!(parsed(media("https://example.org/", many(100))).is_ok());
        assert_eq!(
            reason_of(media("https://example.org/", many(101))),
            "too_many_urls"
        );
        assert_eq!(
            reason_of(media(
                "https://example.org/",
                vec!["blob:https://example.org/3f1c".to_owned()]
            )),
            "url_invalid"
        );
        assert_eq!(
            reason_of(media("https://example.org/", vec![long_url.clone()])),
            "url_invalid"
        );
        let refused = parsed(media("about:blank", vec![])).unwrap_err();
        assert_eq!(refused.reason, "url_invalid");
        assert!(!refused.message.contains("blank"), "{}", refused.message);
        assert_eq!(
            reason_of(media("chrome-extension://abc/popup.html", vec![])),
            "url_invalid"
        );
    }

    mod fuzzed {
        //! The frames and the messages under property tests (Phase 11, subphase 11F; the table of
        //! docs/security.md, section 14, "Bridge: fuzzed frames"): whatever bytes a browser
        //! sends, the bridge reads a frame or says what was wrong with it, and reads a message or
        //! refuses it with one of its reasons, and never panics. The sizes are bounded well below
        //! the frame's limit, which the test above holds; what is drawn here is the shape.

        use proptest::prelude::*;

        use super::*;

        /// JSON of every shape, a few levels deep, with the words of the protocol among the keys
        /// and the values, so that the draws reach the fields the bridge reads.
        fn json_values() -> impl Strategy<Value = Value> {
            let word = prop_oneof![
                Just("v".to_owned()),
                Just("id".to_owned()),
                Just("type".to_owned()),
                Just("ping".to_owned()),
                Just("status".to_owned()),
                Just("capture".to_owned()),
                Just("add_urls".to_owned()),
                Just("offer_media".to_owned()),
                Just("item".to_owned()),
                Just("url".to_owned()),
                Just("urls".to_owned()),
                Just("browser".to_owned()),
                Just("page".to_owned()),
                Just("filename".to_owned()),
                Just("incognito".to_owned()),
                Just("https://a.example/f".to_owned()),
                Just("javascript:alert(1)".to_owned()),
                "[ -~]{0,24}",
                "\\PC{0,8}",
            ];
            let leaf = prop_oneof![
                Just(Value::Null),
                any::<bool>().prop_map(Value::Bool),
                any::<i64>().prop_map(Value::from),
                any::<f64>()
                    .prop_filter("finite", |number| number.is_finite())
                    .prop_map(Value::from),
                word.clone().prop_map(Value::String),
            ];
            leaf.prop_recursive(4, 48, 6, move |inner| {
                prop_oneof![
                    prop::collection::vec(inner.clone(), 0..6).prop_map(Value::Array),
                    prop::collection::hash_map(word.clone(), inner, 0..6)
                        .prop_map(|map| { Value::Object(map.into_iter().collect()) }),
                ]
            })
        }

        /// What the property tests found first: an array whose first element is a text was
        /// echoed as the id of the message, since serde reads a struct from a sequence by the
        /// position of its fields. An id is read from an object alone.
        #[test]
        fn the_first_element_of_an_array_is_no_id() {
            for bytes in [&b"[\"v\"]"[..], b"  [\"a1\", 1]", b"[]", b"\"a1\"", b"1", b"null"] {
                let refusal = parse(bytes).unwrap_err();
                assert_eq!(refusal.id, None, "{}", String::from_utf8_lossy(bytes));
                assert_eq!(refusal.reason, "message_invalid");
            }
            // An object's id is echoed, whatever else the object holds.
            let refusal = parse(b" {\"id\": \"a1\", \"type\": \"nothing\"}").unwrap_err();
            assert_eq!(refusal.id.as_deref(), Some("a1"));
        }

        proptest! {
            #![proptest_config(ProptestConfig::with_cases(256))]

            #[test]
            fn any_bytes_are_read_as_a_frame_or_refused_and_nothing_panics(
                bytes in prop::collection::vec(any::<u8>(), 0..64)
            ) {
                let mut input: &[u8] = &bytes;
                match read(&mut input) {
                    Ok(body) => {
                        let length = u32::from_ne_bytes(bytes[..4].try_into().unwrap());
                        prop_assert_eq!(body.len(), usize::try_from(length).unwrap());
                        prop_assert_eq!(&body[..], &bytes[4..4 + body.len()]);
                    }
                    Err(Framing::Ended) => prop_assert!(bytes.len() < 4),
                    Err(Framing::TooLarge(length)) => {
                        prop_assert_eq!(length, u32::from_ne_bytes(bytes[..4].try_into().unwrap()));
                        prop_assert!(usize::try_from(length).map_or(true, |count| count > MOST_BYTES));
                    }
                    Err(Framing::Short) => {
                        let length = u32::from_ne_bytes(bytes[..4].try_into().unwrap());
                        prop_assert!(usize::try_from(length).unwrap() > bytes.len() - 4);
                    }
                }
            }

            #[test]
            fn any_bytes_are_a_message_or_a_refusal_with_one_of_the_reasons(
                bytes in prop::collection::vec(any::<u8>(), 0..96)
            ) {
                if let Err(refusal) = parse(&bytes) {
                    prop_assert!(
                        ["message_invalid", "url_invalid", "name_invalid", "too_many_urls"].contains(&refusal.reason),
                        "{}", refusal.reason
                    );
                    prop_assert!(refusal.id.as_ref().is_none_or(|id| is_an_id(id)));
                    prop_assert!(!refusal.message.is_empty());
                }
            }

            #[test]
            fn any_json_is_a_message_or_a_refusal_that_echoes_an_id_that_is_one(value in json_values()) {
                let bytes = serde_json::to_vec(&value).unwrap();
                let id_given = value
                    .get("id")
                    .and_then(Value::as_str)
                    .filter(|id| is_an_id(id))
                    .map(str::to_owned);
                match parse(&bytes) {
                    Ok(message) => {
                        prop_assert_eq!(Some(&message.id), id_given.as_ref());
                        prop_assert_eq!(value.get("v").and_then(Value::as_u64), Some(u64::from(VERSION)));
                    }
                    Err(refusal) => {
                        prop_assert!(
                            ["message_invalid", "url_invalid", "name_invalid", "too_many_urls"].contains(&refusal.reason),
                            "{}", refusal.reason
                        );
                        // An id is echoed only where the message carried one that is one.
                        prop_assert!(refusal.id.is_none() || refusal.id == id_given);
                    }
                }
            }
        }
    }
}
