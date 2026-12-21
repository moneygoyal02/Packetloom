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
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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
        Ok(())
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
        let with_cookies = serde_json::json!({
            "url": "https://example.org/file.zip", "incognito": false, "cookies": "a=b"
        });
        assert!(serde_json::from_value::<CaptureItem>(with_cookies).is_err());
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
                browser: Some(BrowserName::Edge)
            })
            .unwrap(),
            serde_json::json!({ "kind": "browser", "browser": "edge" })
        );
    }
}
