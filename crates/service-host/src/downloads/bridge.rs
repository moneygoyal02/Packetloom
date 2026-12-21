//! The words of the browser's bridge that the download service answers (Phase 7, subphase 7D;
//! docs/phase-7-plan.md, section 4.7; docs/api.md, section 1.19): a capture, which is a
//! download put on record by the rules the user set, and the status, which is those rules.
//!
//! A capture is held to the rules twice: the extension reads them (`bridge.status`) and applies
//! them before it asks, and the engine applies them again to what it is asked, since nothing
//! the bridge brings is trusted to have been judged. What is refused is refused with a word of
//! the vocabulary and nothing else; the browser keeps its download then (`api.md` §2.2).

use ipc_protocol::{
    AddOptions, AddParams, BridgeStatus, BrowserRules, CaptureItem, CaptureParams, CaptureRefusal,
    CaptureResult, DownloadState, ErrorCode,
};
use serde_json::Value;

use super::{Service, encode, number};
use ipc_protocol::ErrorBody;

impl Service {
    /// `bridge.status`: whether captures are taken, and the rules the extension applies before
    /// it asks.
    pub(super) fn bridge_status(&self) -> Result<Value, ErrorBody> {
        encode(BridgeStatus {
            enabled: self.settings.browser.enabled,
            rules: self.settings.browser.rules.clone(),
        })
    }

    /// `bridge.capture`: a download the browser hands over, put on record as `downloads.add`
    /// puts one, by the rules of the user and with what the browser knows of it: the name it
    /// determined, as a name the user typed; the page it was started from, as the referrer;
    /// the folder, the category and the policy by the rules of Phase 6. The record says which
    /// browser it came from.
    ///
    /// Refused, with the reason: capture switched off; a private window, where the rules take
    /// none; a site, a kind or a size the rules leave to the browser; an address the engine
    /// would not add; and an address that is on record already as a download that did not
    /// fail, which is named. A download of the address that failed is added again.
    pub(super) async fn capture(&mut self, params: CaptureParams) -> Result<Value, ErrorBody> {
        let CaptureParams { browser, item } = params;
        let rules = &self.settings.browser;
        if !rules.enabled {
            return encode(CaptureResult::refused(CaptureRefusal::CaptureDisabled));
        }
        if item.incognito && !rules.rules.private_windows {
            return encode(CaptureResult::refused(CaptureRefusal::PrivateWindow));
        }
        if let Some(why) = excluded_by(&rules.rules, &item) {
            tracing::info!(browser = %browser, why, "a capture is left to the browser by the rules");
            return encode(CaptureResult::refused(CaptureRefusal::ExcludedByRules));
        }
        let request = |again: bool| AddParams {
            url: item.url.clone(),
            options: Some(AddOptions {
                file_name: item.filename.clone(),
                referrer: item.referrer.clone(),
                again: again.then_some(true),
                ..AddOptions::default()
            }),
        };
        let added = match self.add_captured(request(false), browser).await {
            Ok(download) => download,
            Err(error) if error.code == ErrorCode::Conflict && error.download.is_some() => {
                // On record already. One that failed is tried again, as the user tried again in
                // the browser; any other is the user's to resume, and the browser keeps this one.
                let on_record = error.download.unwrap_or_default();
                let failed = self
                    .database
                    .download_rows(vec![number(on_record)])
                    .await
                    .map_err(|error| {
                        self.faults
                            .internal("reading the download a capture is on record as", &error)
                    })?
                    .first()
                    .and_then(Option::as_ref)
                    .is_some_and(|row| row.status == DownloadState::Failed);
                if !failed {
                    return encode(CaptureResult {
                        accepted: false,
                        download_id: Some(on_record),
                        reason: Some(CaptureRefusal::AlreadyOnRecord),
                        message: None,
                    });
                }
                match self.add_captured(request(true), browser).await {
                    Ok(download) => download,
                    Err(error) => return encode(refused_by_the_engine(error)),
                }
            }
            Err(error) => return encode(refused_by_the_engine(error)),
        };
        tracing::info!(browser = %browser, download = added.id, "a download was captured from the browser");
        encode(CaptureResult::accepted(added.id))
    }
}

/// What the engine's refusal of the address is told the browser as: `address_refused`, with
/// the engine's words, which hold nothing of the address but its host and no secret.
fn refused_by_the_engine(error: ErrorBody) -> CaptureResult {
    CaptureResult {
        accepted: false,
        download_id: None,
        reason: Some(CaptureRefusal::AddressRefused),
        message: Some(error.message),
    }
}

/// Why the rules leave a download to the browser, if they do: its site is one that is left
/// out, its kind is not one that is captured, or it is smaller than the least size.
fn excluded_by(rules: &BrowserRules, item: &CaptureItem) -> Option<&'static str> {
    if let Some(host) = host_of(&item.url)
        && rules
            .excluded_sites
            .iter()
            .any(|site| is_of_the_site(&host, site))
    {
        return Some("its site is left to the browser");
    }
    if !rules.file_types.is_empty() {
        let name = item
            .filename
            .clone()
            .or_else(|| last_segment_of(&item.url))
            .unwrap_or_default();
        let ending = name
            .rsplit_once('.')
            .map(|(_, ending)| ending.to_ascii_lowercase());
        let is_captured = ending.is_some_and(|ending| rules.file_types.contains(&ending));
        if !is_captured {
            return Some("its kind is not one that is captured");
        }
    }
    if let (Some(least), Some(size)) = (rules.min_size, item.size)
        && size < least
    {
        return Some("it is smaller than the least size that is captured");
    }
    None
}

/// The host of an address, in lower case, without a user, a password or a port.
fn host_of(url: &str) -> Option<String> {
    let after_scheme = url.split_once("://")?.1;
    let authority = after_scheme.split(['/', '?', '#']).next()?;
    let host = authority.rsplit_once('@').map_or(authority, |(_, host)| host);
    let host = if host.starts_with('[') {
        host.split_once(']').map_or(host, |(inside, _)| &inside[1..])
    } else {
        host.rsplit_once(':').map_or(host, |(name, port)| {
            if port.chars().all(|digit| digit.is_ascii_digit()) {
                name
            } else {
                host
            }
        })
    };
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    (!host.is_empty()).then_some(host)
}

/// Whether `host` is `site` or below it.
fn is_of_the_site(host: &str, site: &str) -> bool {
    let site = site.trim_end_matches('.').to_ascii_lowercase();
    host == site || host.strip_suffix(&site).is_some_and(|above| above.ends_with('.'))
}

/// The last segment of the path of an address, without a query or a fragment: where the name
/// of a file stands where the browser named none.
fn last_segment_of(url: &str) -> Option<String> {
    let after_scheme = url.split_once("://")?.1;
    let path = after_scheme.split(['?', '#']).next()?;
    let segment = path.rsplit('/').next()?;
    (!segment.is_empty() && segment.contains('.')).then(|| segment.to_owned())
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
    fn the_host_of_an_address_is_read_without_a_user_a_password_or_a_port() {
        assert_eq!(
            host_of("https://Example.org/a/b.zip").as_deref(),
            Some("example.org")
        );
        assert_eq!(
            host_of("https://user:pass@files.example.org:8443/a").as_deref(),
            Some("files.example.org")
        );
        assert_eq!(host_of("http://[::1]:8080/a").as_deref(), Some("::1"));
        assert_eq!(
            host_of("https://example.org.?x=1").as_deref(),
            Some("example.org")
        );
        assert_eq!(host_of("nothing"), None);
        assert_eq!(host_of("https:///a"), None);
    }

    #[test]
    fn a_site_covers_the_hosts_below_it_and_no_other() {
        assert!(is_of_the_site("example.org", "example.org"));
        assert!(is_of_the_site("files.example.org", "example.org"));
        assert!(is_of_the_site("files.example.org", "Example.ORG"));
        assert!(!is_of_the_site("notexample.org", "example.org"));
        assert!(!is_of_the_site("example.org.evil", "example.org"));
        assert!(!is_of_the_site("org", "example.org"));
    }

    #[test]
    fn the_rules_leave_a_download_to_the_browser_by_its_site_its_kind_and_its_size() {
        let rules = BrowserRules {
            file_types: vec!["zip".to_owned(), "iso".to_owned()],
            min_size: Some(1024),
            excluded_sites: vec!["example.net".to_owned()],
            private_windows: false,
        };
        let mut taken = item("https://example.org/file.ZIP");
        taken.size = Some(4096);
        assert_eq!(excluded_by(&rules, &taken), None);

        let mut small = taken.clone();
        small.size = Some(1023);
        assert!(excluded_by(&rules, &small).is_some());
        // A size the browser does not know leaves the download in.
        let mut unknown = taken.clone();
        unknown.size = None;
        assert_eq!(excluded_by(&rules, &unknown), None);

        let other_kind = item("https://example.org/file.exe");
        assert!(excluded_by(&rules, &other_kind).is_some());
        let mut named = item("https://example.org/download?id=5");
        named.filename = Some("Disc.iso".to_owned());
        named.size = Some(1_000_000);
        assert_eq!(excluded_by(&rules, &named), None);
        let no_name = item("https://example.org/download?id=5");
        assert!(excluded_by(&rules, &no_name).is_some());

        let mut of_the_site = item("https://cdn.example.net/file.zip");
        of_the_site.size = Some(4096);
        assert!(excluded_by(&rules, &of_the_site).is_some());

        // No rule at all: everything is captured.
        assert_eq!(excluded_by(&BrowserRules::default(), &no_name), None);
        assert_eq!(excluded_by(&BrowserRules::default(), &of_the_site), None);
    }
}
