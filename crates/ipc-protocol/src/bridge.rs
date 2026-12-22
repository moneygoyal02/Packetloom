//! The words of the browser's bridge (Phase 7, subphase 7D; docs/phase-7-plan.md, section 4.7;
//! docs/api.md, sections 1.19 and 2): what the bridge asks the engine with the role `browser`,
//! and what the engine answers.
//!
//! The bridge builds each request from the fields of the browser's message it has validated,
//! and never from the message as it came (`security.md` §7): what is here is the whole of what
//! the engine takes from a browser.

use serde::{Deserialize, Serialize};

use crate::downloads::vocabulary;
use crate::{ErrorBody, limits};

vocabulary! {
    /// The browser a message came from, as the extension names itself. The record keeps it
    /// with the download (`DownloadOrigin`).
    pub enum BrowserName {
        Chrome => "chrome",
        Edge => "edge",
        Brave => "brave",
        Firefox => "firefox",
        /// A browser the extension does not know by name.
        Other => "other",
    }
}

vocabulary! {
    /// Why a capture, or an offer of links, was not taken: the vocabulary the bridge hands the
    /// extension as it is (docs/api.md, section 2.2). Every one means the same to the
    /// extension: the browser keeps what it has.
    pub enum CaptureRefusal {
        /// Capture is switched off in the application (`browser.enabled`).
        CaptureDisabled => "capture_disabled",
        /// The download is of a private window, and the rules do not take those.
        PrivateWindow => "private_window",
        /// A rule of the user's leaves it to the browser: its site, its kind or its size.
        ExcludedByRules => "excluded_by_rules",
        /// The engine would refuse the address: what it says is in `message`.
        AddressRefused => "address_refused",
        /// A download of the address is on record already, and is not one that failed:
        /// `download_id` names it.
        AlreadyOnRecord => "already_on_record",
        /// Links are offered to the window, and no window is there to take them (D118).
        NoWindow => "no_window",
    }
}

/// One download as the browser hands it over (`api.md` §2.2, the `item` of `capture`).
///
/// `{:?}` prints neither the cookies nor the user agent: the session of the browser is a
/// secret of the download from the moment it is read (docs/phase-8-plan.md, section 4.2).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
#[serde(deny_unknown_fields)]
pub struct CaptureItem {
    /// The address the browser was given, of `http` or `https`, at most 16 KiB.
    pub url: String,
    /// Where the browser was sent, if elsewhere.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub final_url: Option<String>,
    /// The page the download was started from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub referrer: Option<String>,
    /// The name the browser determined for the file: at most 255 bytes, without a path
    /// separator.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filename: Option<String>,
    /// The kind of file the server stated.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mime: Option<String>,
    /// The size the server stated, in bytes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
    /// Whether the download is of a private window.
    pub incognito: bool,
    /// The cookies the browser would send to the address, where the user granted the host
    /// (Phase 8, subphase 8A; docs/phase-8-plan.md, section 2.2): at most 200 records, whose
    /// header form is at most 16 KiB. The engine seals them with the download and sends them
    /// to the host they were given for and to no other.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cookies: Option<Vec<CookieRecord>>,
    /// The browser's own user agent, at most 1 KiB of printable ASCII, sent with every request
    /// that carries the session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_agent: Option<String>,
}

impl std::fmt::Debug for CaptureItem {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("CaptureItem")
            .field("url", &self.url)
            .field("final_url", &self.final_url)
            .field("referrer", &self.referrer)
            .field("filename", &self.filename)
            .field("mime", &self.mime)
            .field("size", &self.size)
            .field("incognito", &self.incognito)
            .field(
                "cookies",
                &self
                    .cookies
                    .as_ref()
                    .map(|records| format!("<hidden: {} records>", records.len())),
            )
            .field("user_agent", &self.user_agent.as_ref().map(|_| "<hidden>"))
            .finish()
    }
}

/// One cookie of the browser's session, as the extension read it from the browser
/// (docs/phase-8-plan.md, sections 4.1 and 4.2). The engine matches a request's address against
/// `domain`, `host_only`, `path` and `secure` by the rules of RFC 6265 before it sends the
/// cookie, and sends it to no host the records were not given for.
///
/// `{:?}` prints nothing of it.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(deny_unknown_fields)]
pub struct CookieRecord {
    pub name: String,
    pub value: String,
    /// The host the cookie belongs to, in lower case, without a leading or a trailing dot. An
    /// address of IP matches a host by equality alone.
    pub domain: String,
    /// The cookie was set without a `Domain` attribute: it matches its host and no subdomain.
    pub host_only: bool,
    /// Beginning with `/`.
    pub path: String,
    /// Sent over HTTPS alone.
    pub secure: bool,
}

impl std::fmt::Debug for CookieRecord {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("CookieRecord(..)")
    }
}

impl CookieRecord {
    /// What one record is held to (docs/phase-8-plan.md, section 4.2): a name of cookie
    /// characters, a value of the same with spaces allowed, a domain that is a host name, a
    /// path that begins with `/`, each within its length.
    ///
    /// # Errors
    ///
    /// `bad_request` naming the field, as `item.cookies.name`, and never its value.
    pub fn validate(&self) -> Result<(), ErrorBody> {
        limits::text("item.cookies.name", &self.name, limits::COOKIE_NAME_BYTES)?;
        if !self.name.bytes().all(is_a_cookie_name_byte) {
            return Err(ErrorBody::bad_request(
                "item.cookies.name must be made of the characters of a cookie's name",
            ));
        }
        limits::text_within("item.cookies.value", &self.value, limits::COOKIE_VALUE_BYTES)?;
        if !self.value.bytes().all(is_a_cookie_value_byte) {
            return Err(ErrorBody::bad_request(
                "item.cookies.value must be made of the characters of a cookie's value",
            ));
        }
        cookie_domain("item.cookies.domain", &self.domain)?;
        limits::text("item.cookies.path", &self.path, limits::COOKIE_PATH_BYTES)?;
        if !self.path.starts_with('/') || !self.path.bytes().all(is_a_cookie_value_byte) {
            return Err(ErrorBody::bad_request(
                "item.cookies.path must begin with / and hold no control character and no semicolon",
            ));
        }
        Ok(())
    }

    /// How many bytes the record takes in a `Cookie` header: `name=value` and the `; ` that
    /// joins it to the next.
    pub fn header_bytes(&self) -> usize {
        self.name.len() + 1 + self.value.len() + 2
    }

    /// How many bytes the record is counted as when the records are written out.
    pub fn written_bytes(&self) -> usize {
        self.name.len()
            + self.value.len()
            + self.domain.len()
            + self.path.len()
            + limits::COOKIE_RECORD_FORM_BYTES
    }
}

/// A byte of a cookie's name: printable ASCII other than a space, a semicolon, an equals sign
/// and a comma.
fn is_a_cookie_name_byte(byte: u8) -> bool {
    byte.is_ascii_graphic() && !matches!(byte, b';' | b'=' | b',')
}

/// A byte of a cookie's value or path: printable ASCII or a space, other than a semicolon.
fn is_a_cookie_value_byte(byte: u8) -> bool {
    (byte.is_ascii_graphic() || byte == b' ') && byte != b';'
}

/// The domain of a cookie record: 1 to 253 bytes of lower-case letters, digits, dots, dashes
/// and, for an address of IPv6, colons; no dot first or last, no empty label.
fn cookie_domain(field: &str, domain: &str) -> Result<(), ErrorBody> {
    limits::text(field, domain, limits::SITE_BYTES)?;
    let well_formed = domain
        .bytes()
        .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'.' | b'-' | b':'))
        && !domain.starts_with('.')
        && !domain.ends_with('.')
        && !domain.contains("..");
    if !well_formed {
        return Err(ErrorBody::bad_request(format!(
            "{field} must be a host name in lower case, without a dot first or last"
        )));
    }
    Ok(())
}

/// The records of a session, together: at most [`limits::COOKIES_MOST`], a header of at most
/// [`limits::COOKIE_HEADER_BYTES`], written out at most [`limits::COOKIES_WRITTEN_BYTES`], each
/// record right by itself.
///
/// # Errors
///
/// `bad_request` naming the field.
pub fn session_records(field: &str, records: &[CookieRecord]) -> Result<(), ErrorBody> {
    if records.len() > limits::COOKIES_MOST {
        return Err(ErrorBody::bad_request(format!(
            "{field} must hold at most {} records",
            limits::COOKIES_MOST
        )));
    }
    let mut header = 0usize;
    let mut written = 0usize;
    for record in records {
        record.validate()?;
        header += record.header_bytes();
        written += record.written_bytes();
    }
    if header > limits::COOKIE_HEADER_BYTES {
        return Err(ErrorBody::bad_request(format!(
            "{field} must make a header of at most {} bytes",
            limits::COOKIE_HEADER_BYTES
        )));
    }
    if written > limits::COOKIES_WRITTEN_BYTES {
        return Err(ErrorBody::bad_request(format!(
            "{field} must be at most {} bytes written out",
            limits::COOKIES_WRITTEN_BYTES
        )));
    }
    Ok(())
}

/// A user agent as a browser names itself: 1 to [`limits::USER_AGENT_BYTES`] bytes of
/// printable ASCII and spaces.
///
/// # Errors
///
/// `bad_request` naming the field.
pub fn user_agent(field: &str, value: &str) -> Result<(), ErrorBody> {
    limits::text(field, value, limits::USER_AGENT_BYTES)?;
    if !value.bytes().all(|byte| byte.is_ascii_graphic() || byte == b' ') {
        return Err(ErrorBody::bad_request(format!("{field} must be printable ASCII")));
    }
    Ok(())
}

/// The longest kind of file, as a server states it, that is taken.
pub const MIME_BYTES: usize = 255;

/// The longest address the bridge and the engine take from a browser, in bytes (`api.md`
/// §2.3).
pub const URL_BYTES: usize = 16 * 1024;

impl CaptureItem {
    /// Checks the limits of `api.md` §2.3: the addresses of `http` or `https` and at most
    /// 16 KiB, the name at most 255 bytes without a separator, the kind at most 255 bytes.
    ///
    /// # Errors
    ///
    /// `bad_request` naming the field.
    pub fn validate(&self) -> Result<(), ErrorBody> {
        address("item.url", &self.url)?;
        if let Some(final_url) = &self.final_url {
            address("item.final_url", final_url)?;
        }
        if let Some(referrer) = &self.referrer {
            address("item.referrer", referrer)?;
        }
        if let Some(name) = &self.filename {
            file_name("item.filename", name)?;
        }
        limits::optional_text("item.mime", self.mime.as_deref(), MIME_BYTES)?;
        if let Some(size) = self.size {
            limits::whole("item.size", size)?;
        }
        if let Some(records) = &self.cookies {
            session_records("item.cookies", records)?;
        }
        if let Some(agent) = &self.user_agent {
            user_agent("item.user_agent", agent)?;
        }
        Ok(())
    }

    /// Whether the item carries the browser's session: cookies, a user agent, or both.
    pub fn has_session(&self) -> bool {
        self.cookies.as_ref().is_some_and(|records| !records.is_empty()) || self.user_agent.is_some()
    }
}

/// An address as a browser gives one: of `http` or `https`, at most [`URL_BYTES`] long, and
/// without a control character.
///
/// # Errors
///
/// `bad_request` naming the field.
pub fn address(field: &str, url: &str) -> Result<(), ErrorBody> {
    limits::text(field, url, URL_BYTES)?;
    let lower = url.get(..8).map(str::to_ascii_lowercase).unwrap_or_default();
    if !(lower.starts_with("http://") || lower.starts_with("https://")) {
        return Err(ErrorBody::bad_request(format!(
            "{field} must be an address of http or https"
        )));
    }
    if url.chars().any(char::is_control) {
        return Err(ErrorBody::bad_request(format!(
            "{field} must not contain control characters"
        )));
    }
    Ok(())
}

/// A name as a browser determined it: 1 to 255 bytes, no separator of a path, no control
/// character, and not a name of a folder (`.` or `..`).
///
/// # Errors
///
/// `bad_request` naming the field.
pub fn file_name(field: &str, name: &str) -> Result<(), ErrorBody> {
    limits::text(field, name, limits::FILE_NAME_BYTES)?;
    if name.contains(['/', '\\']) || name.contains('\0') || name.chars().any(char::is_control) {
        return Err(ErrorBody::bad_request(format!(
            "{field} must be the name of a file, without a separator of a path"
        )));
    }
    if name == "." || name == ".." {
        return Err(ErrorBody::bad_request(format!(
            "{field} must be the name of a file"
        )));
    }
    Ok(())
}

/// The parameters of `bridge.capture`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(deny_unknown_fields)]
pub struct CaptureParams {
    pub browser: BrowserName,
    pub item: CaptureItem,
}

impl CaptureParams {
    /// What [`CaptureItem::validate`] checks.
    ///
    /// # Errors
    ///
    /// `bad_request` naming the field.
    pub fn validate(&self) -> Result<(), ErrorBody> {
        self.item.validate()
    }
}

/// The answer to `bridge.capture`: taken, with the number of the download, or not, with the
/// reason.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct CaptureResult {
    pub accepted: bool,
    /// The download that was put on record; for `already_on_record`, the one that is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub download_id: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<CaptureRefusal>,
    /// What the engine said, where the reason is `address_refused`: its words hold nothing of
    /// the address but its host, and no secret.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

impl CaptureResult {
    pub const fn accepted(download_id: u64) -> Self {
        Self {
            accepted: true,
            download_id: Some(download_id),
            reason: None,
            message: None,
        }
    }

    pub const fn refused(reason: CaptureRefusal) -> Self {
        Self {
            accepted: false,
            download_id: None,
            reason: Some(reason),
            message: None,
        }
    }
}

/// The parameters of `bridge.add_urls`: links from a page, for the window's dialog (D118).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
#[serde(deny_unknown_fields)]
pub struct AddUrlsParams {
    pub browser: BrowserName,
    /// The links, at most a thousand, each an address of `http` or `https`.
    pub urls: Vec<String>,
    /// The page they were found on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<String>,
}

impl AddUrlsParams {
    /// Checks the limits of `api.md` §2.3.
    ///
    /// # Errors
    ///
    /// `bad_request` naming the field: no link, too many, or one that is no address.
    pub fn validate(&self) -> Result<(), ErrorBody> {
        limits::many("urls", self.urls.len())?;
        for url in &self.urls {
            address("urls", url)?;
        }
        if let Some(page) = &self.page {
            address("page", page)?;
        }
        Ok(())
    }
}

/// The answer to `bridge.add_urls`: offered to the window, or not, with the reason.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct AddUrlsResult {
    pub accepted: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<CaptureRefusal>,
}

/// The answer to `bridge.status`: whether the application captures, and the rules the
/// extension applies before it asks (the settings `browser.enabled` and `browser.rules`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct BridgeStatus {
    pub enabled: bool,
    pub rules: crate::BrowserRules,
}

/// The browser of `browsers.register` and `browsers.unregister` (Phase 7, subphase 7F;
/// docs/api.md, section 1.20): one of the four the application registers its bridge with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(deny_unknown_fields)]
pub struct BrowserParams {
    pub browser: BrowserName,
}

impl BrowserParams {
    /// # Errors
    ///
    /// `bad_request` for `other`: a browser the application does not know by name has no
    /// place where the application could register with it.
    pub fn validate(&self) -> Result<(), ErrorBody> {
        if self.browser == BrowserName::Other {
            return Err(ErrorBody::bad_request(
                "browser must be one of chrome, edge, brave and firefox: the application registers with no other",
            ));
        }
        Ok(())
    }
}

/// How one browser stands to the application's bridge.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct BrowserRegistration {
    pub browser: BrowserName,
    /// A sign of the browser was found for the user who runs the engine: its program, or its
    /// folder of the user's data.
    pub installed: bool,
    /// The browser is told of the bridge of this copy of the application: an extension that
    /// asks for it is given it.
    pub registered: bool,
    /// The browser is told of a bridge, and not of this one: another copy of the application
    /// registered itself, or this one was moved. What the browser is told of, as a path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub other: Option<String>,
}

/// The answer to `browsers.list`, `browsers.register` and `browsers.unregister`: the four
/// browsers as they stand after the request, and what this copy of the application registers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct BrowsersResult {
    pub browsers: Vec<BrowserRegistration>,
    /// The program the browsers are told to start, by its path. Left out by an engine that
    /// registers nothing: one that was started without a bridge beside it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bridge: Option<String>,
    /// Whether that program is there.
    pub bridge_found: bool,
    /// The folder that holds the unpacked packages of the extension, where this copy of the
    /// application has them beside it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extensions: Option<String>,
}

/// The event `browser.urls_offered`, for the role `ui`: the links of `bridge.add_urls`, for
/// the window's dialog of many addresses.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct UrlsOffered {
    pub browser: BrowserName,
    pub urls: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<String>,
}

/// Where a download came from, where it did not come from the user's own hand: an optional
/// field of the row and the detail.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DownloadOrigin {
    /// Captured from a browser, through the bridge.
    Browser {
        /// Which browser, where the record says.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        browser: Option<BrowserName>,
        /// The download uses the browser's session (Phase 8, subphase 8A): its cookies and
        /// user agent are sealed with it. That it does is all that is said of them. Left out
        /// where it does not.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        session: Option<bool>,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(url: &str) -> CaptureItem {
        CaptureItem {
            url: url.to_owned(),
            final_url: None,
            referrer: None,
            filename: None,
            mime: None,
            size: None,
            incognito: false,
            cookies: None,
            user_agent: None,
        }
    }

    fn record(name: &str, value: &str, domain: &str, path: &str) -> CookieRecord {
        CookieRecord {
            name: name.to_owned(),
            value: value.to_owned(),
            domain: domain.to_owned(),
            host_only: true,
            path: path.to_owned(),
            secure: true,
        }
    }

    #[test]
    fn the_words_of_the_registration_are_as_the_page_reads_them() {
        // One of the four browsers, and no other.
        for name in ["chrome", "edge", "brave", "firefox"] {
            let params: BrowserParams =
                serde_json::from_value(serde_json::json!({ "browser": name })).unwrap();
            assert!(params.validate().is_ok(), "{name}");
        }
        let other: BrowserParams = serde_json::from_value(serde_json::json!({ "browser": "other" })).unwrap();
        assert!(other.validate().is_err());
        assert!(serde_json::from_value::<BrowserParams>(serde_json::json!({ "browser": "opera" })).is_err());
        assert!(
            serde_json::from_value::<BrowserParams>(serde_json::json!({ "browser": "edge", "more": 1 }))
                .is_err()
        );

        // What is not known is left out, and read as not there.
        let stand = BrowsersResult {
            browsers: vec![
                BrowserRegistration {
                    browser: BrowserName::Edge,
                    installed: true,
                    registered: true,
                    other: None,
                },
                BrowserRegistration {
                    browser: BrowserName::Brave,
                    installed: true,
                    registered: false,
                    other: Some("C:\\elsewhere\\brave.json".to_owned()),
                },
            ],
            bridge: Some("C:\\Programs\\packetloom-bridge.exe".to_owned()),
            bridge_found: true,
            extensions: None,
        };
        let wire = serde_json::to_value(&stand).unwrap();
        assert_eq!(
            wire,
            serde_json::json!({
                "browsers": [
                    { "browser": "edge", "installed": true, "registered": true },
                    { "browser": "brave", "installed": true, "registered": false, "other": "C:\\elsewhere\\brave.json" }
                ],
                "bridge": "C:\\Programs\\packetloom-bridge.exe",
                "bridge_found": true
            })
        );
        assert_eq!(serde_json::from_value::<BrowsersResult>(wire).unwrap(), stand);
    }

    #[test]
    fn an_item_is_held_to_the_limits_of_the_bridge() {
        assert!(item("https://example.org/file.zip").validate().is_ok());
        assert!(item("HTTP://example.org/file.zip").validate().is_ok());
        for wrong in [
            "ftp://example.org/file",
            "file:///etc/passwd",
            "",
            "example.org/file",
            "https://a\nb",
        ] {
            let refused = item(wrong).validate().unwrap_err();
            assert!(refused.message.starts_with("item.url"), "{wrong}: {refused:?}");
        }
        let long = format!("https://example.org/{}", "a".repeat(URL_BYTES));
        assert!(item(&long).validate().is_err());

        let mut named = item("https://example.org/file.zip");
        named.filename = Some("file.zip".to_owned());
        assert!(named.validate().is_ok());
        for wrong in ["", "a/b", "a\\b", "..", ".", "a\u{0}b", &"n".repeat(256)] {
            named.filename = Some((*wrong).to_owned());
            let refused = named.validate().unwrap_err();
            assert!(
                refused.message.starts_with("item.filename"),
                "{wrong:?}: {refused:?}"
            );
        }
        named.filename = Some("n".repeat(255));
        assert!(named.validate().is_ok());

        let mut sized = item("https://example.org/file.zip");
        sized.size = Some(u64::MAX);
        assert!(sized.validate().unwrap_err().message.starts_with("item.size"));
        sized.size = Some(1);
        sized.referrer = Some("not an address".to_owned());
        assert!(sized.validate().unwrap_err().message.starts_with("item.referrer"));
        sized.referrer = None;
        sized.mime = Some("m".repeat(MIME_BYTES + 1));
        assert!(sized.validate().unwrap_err().message.starts_with("item.mime"));
    }

    #[test]
    fn an_item_with_a_field_the_bridge_does_not_know_is_refused() {
        // Until Phase 8 `cookies` was such a field; it is taken now, as records and not as a
        // header's text (docs/phase-8-plan.md, section 2.2, point 6).
        let header_text = serde_json::json!({
            "url": "https://example.org/file.zip", "incognito": false, "cookies": "a=b"
        });
        assert!(serde_json::from_value::<CaptureItem>(header_text).is_err());
        let with_a_record = serde_json::json!({
            "url": "https://example.org/file.zip", "incognito": false,
            "cookies": [{ "name": "a", "value": "b", "domain": "example.org", "host_only": true, "path": "/", "secure": false }]
        });
        assert!(serde_json::from_value::<CaptureItem>(with_a_record).is_ok());
        let unknown = serde_json::json!({
            "url": "https://example.org/file.zip", "incognito": false, "authorization": "Bearer x"
        });
        assert!(serde_json::from_value::<CaptureItem>(unknown).is_err());
        let without_the_flag = serde_json::json!({ "url": "https://example.org/file.zip" });
        assert!(serde_json::from_value::<CaptureItem>(without_the_flag).is_err());
    }

    #[test]
    fn links_are_at_most_a_thousand_and_each_an_address() {
        let links = |count: usize| AddUrlsParams {
            browser: BrowserName::Edge,
            urls: (0..count)
                .map(|index| format!("https://example.org/{index}"))
                .collect(),
            page: None,
        };
        assert!(links(1).validate().is_ok());
        assert!(links(1000).validate().is_ok());
        assert!(links(1001).validate().is_err());
        assert!(links(0).validate().is_err());
        let mut wrong = links(2);
        wrong.urls[1] = "javascript:alert(1)".to_owned();
        assert!(wrong.validate().unwrap_err().message.starts_with("urls"));
        let mut paged = links(1);
        paged.page = Some("about:blank".to_owned());
        assert!(paged.validate().unwrap_err().message.starts_with("page"));
    }

    #[test]
    fn the_words_are_written_as_the_bridge_writes_them() {
        assert_eq!(serde_json::to_value(BrowserName::Firefox).unwrap(), "firefox");
        assert_eq!(
            serde_json::to_value(CaptureRefusal::NoWindow).unwrap(),
            "no_window"
        );
        assert_eq!(
            serde_json::to_value(CaptureResult::accepted(17)).unwrap(),
            serde_json::json!({ "accepted": true, "download_id": 17 })
        );
        assert_eq!(
            serde_json::to_value(CaptureResult::refused(CaptureRefusal::CaptureDisabled)).unwrap(),
            serde_json::json!({ "accepted": false, "reason": "capture_disabled" })
        );
        assert_eq!(
            serde_json::to_value(DownloadOrigin::Browser {
                browser: Some(BrowserName::Edge),
                session: None,
            })
            .unwrap(),
            serde_json::json!({ "kind": "browser", "browser": "edge" })
        );
        assert_eq!(
            serde_json::to_value(DownloadOrigin::Browser {
                browser: Some(BrowserName::Edge),
                session: Some(true),
            })
            .unwrap(),
            serde_json::json!({ "kind": "browser", "browser": "edge", "session": true })
        );
    }

    #[test]
    fn a_session_is_held_to_its_records_and_printed_by_nothing() {
        let mut captured = item("https://files.example.org/private.zip");
        captured.cookies = Some(vec![
            record("sid", "abc123", "files.example.org", "/"),
            record("theme", "dark light", "example.org", "/files"),
        ]);
        captured.user_agent = Some("Mozilla/5.0 (Windows NT 10.0; Win64; x64) Edge/159".to_owned());
        assert!(captured.validate().is_ok());
        assert!(captured.has_session());
        assert!(!item("https://files.example.org/public.zip").has_session());

        let printed = format!("{captured:?}");
        assert!(printed.contains("<hidden: 2 records>"), "{printed}");
        assert!(printed.contains("user_agent: Some(\"<hidden>\")"), "{printed}");
        assert!(
            !printed.contains("abc123") && !printed.contains("Edge/159"),
            "{printed}"
        );
        assert_eq!(
            format!("{:?}", record("sid", "abc123", "a.example", "/")),
            "CookieRecord(..)"
        );

        // The records are written out as the extension writes them, and read back.
        let wire = serde_json::to_value(&captured).unwrap();
        assert_eq!(
            wire["cookies"][0],
            serde_json::json!({
                "name": "sid", "value": "abc123", "domain": "files.example.org",
                "host_only": true, "path": "/", "secure": true
            })
        );
        assert_eq!(serde_json::from_value::<CaptureItem>(wire).unwrap(), captured);

        // Each record is held to its form, and the refusal names the field and never the value.
        let refused_as = |records: Vec<CookieRecord>| {
            let mut wrong = item("https://files.example.org/private.zip");
            wrong.cookies = Some(records);
            let refused = wrong.validate().unwrap_err();
            assert!(!refused.message.contains("abc123"), "{refused:?}");
            refused.message
        };
        assert!(refused_as(vec![record("", "abc123", "a.example", "/")]).starts_with("item.cookies.name"));
        assert!(refused_as(vec![record("s=d", "abc123", "a.example", "/")]).starts_with("item.cookies.name"));
        assert!(refused_as(vec![record("s d", "abc123", "a.example", "/")]).starts_with("item.cookies.name"));
        assert!(
            refused_as(vec![record("sid", "abc;123", "a.example", "/")]).starts_with("item.cookies.value")
        );
        assert!(
            refused_as(vec![record("sid", "abc\n123", "a.example", "/")]).starts_with("item.cookies.value")
        );
        assert!(
            refused_as(vec![record("sid", &"v".repeat(4097), "a.example", "/")])
                .starts_with("item.cookies.value")
        );
        for domain in [
            ".example.org",
            "example.org.",
            "Example.org",
            "a..b",
            "",
            "a b",
            &"d".repeat(254),
        ] {
            assert!(
                refused_as(vec![record("sid", "abc123", domain, "/")]).starts_with("item.cookies.domain"),
                "{domain:?}"
            );
        }
        assert!(refused_as(vec![record("sid", "abc123", "a.example", "")]).starts_with("item.cookies.path"));
        assert!(
            refused_as(vec![record("sid", "abc123", "a.example", "files")]).starts_with("item.cookies.path")
        );
        assert!(
            refused_as(vec![record("sid", "abc123", "a.example", "/a;b")]).starts_with("item.cookies.path")
        );
        assert!(
            refused_as(vec![record(
                "sid",
                "abc123",
                "a.example",
                &format!("/{}", "p".repeat(1024))
            )])
            .starts_with("item.cookies.path")
        );
        // An address of IP and a port-less IPv6 are hosts too.
        assert!(
            item_with(vec![record("sid", "abc123", "127.0.0.1", "/")])
                .validate()
                .is_ok()
        );
        assert!(
            item_with(vec![record("sid", "abc123", "::1", "/")])
                .validate()
                .is_ok()
        );
        // An empty value is a cookie.
        assert!(
            item_with(vec![record("sid", "", "a.example", "/")])
                .validate()
                .is_ok()
        );

        // Together: at most two hundred, a header of at most 16 KiB.
        let many = |count: usize| {
            (0..count)
                .map(|index| record(&format!("c{index}"), "v", "a.example", "/"))
                .collect::<Vec<_>>()
        };
        assert!(item_with(many(200)).validate().is_ok());
        assert!(refused_as(many(201)).starts_with("item.cookies must hold at most 200"));
        let heavy = (0..5)
            .map(|index| record(&format!("c{index}"), &"v".repeat(4000), "a.example", "/"))
            .collect::<Vec<_>>();
        assert!(refused_as(heavy).starts_with("item.cookies must make a header of at most 16384"));

        // The user agent is printable ASCII of at most a kibibyte.
        let mut agent = item("https://files.example.org/private.zip");
        for wrong in ["", "Mozilla/5.0\n", "Mozilla \u{20ac}", &"a".repeat(1025)] {
            agent.user_agent = Some((*wrong).to_owned());
            assert!(
                agent
                    .validate()
                    .unwrap_err()
                    .message
                    .starts_with("item.user_agent"),
                "{wrong:?}"
            );
        }
    }

    fn item_with(records: Vec<CookieRecord>) -> CaptureItem {
        let mut captured = item("https://files.example.org/private.zip");
        captured.cookies = Some(records);
        captured
    }
}
