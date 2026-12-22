//! The browser's session, given with a captured download (Phase 8, subphase 8B;
//! docs/phase-8-plan.md, sections 2.2 and 4.2; docs/security.md, section 8): the cookies the
//! browser would have sent to the address, as records the extension read from the browser, and
//! the browser's own user agent.
//!
//! What is sent with a request is decided here, address by address, by the rules of RFC 6265:
//! a record goes with a request whose host matches its domain (equal, for a cookie its host alone
//! may have and for a domain that is an address of IP; equal or a subdomain otherwise), whose
//! path matches its path, and which goes over HTTPS where the cookie is for HTTPS alone. And a
//! session goes only to the hosts it was given for: the download's own, and a host a record's
//! domain covers. A redirect elsewhere drops it ([`crate::redirect`]), as it drops a password.
//!
//! Nothing here prints a cookie or a user agent, and the engine keeps the session in memory only:
//! what is stored of it is sealed by the database (`storage`), never here.

use std::fmt;
use std::net::IpAddr;

use ipc_protocol::CookieRecord;

use crate::checked_url::{CheckedUrl, Scheme};

/// The cookies and the user agent of a browser, for the requests of one download.
#[derive(Clone, PartialEq, Eq)]
pub struct BrowserSession {
    /// The host of the address the session was given for, in lower case.
    given_for: String,
    records: Vec<CookieRecord>,
    user_agent: Option<String>,
}

impl BrowserSession {
    /// A session for the download of `url`, with these records and this user agent. The domain
    /// of each record is taken in lower case without a leading or a trailing dot, as the
    /// protocol holds it to; a record that is not of that form is kept as it is and matches
    /// nothing.
    pub fn new(url: &CheckedUrl, records: Vec<CookieRecord>, user_agent: Option<String>) -> Self {
        Self::for_host(&url.host(), records, user_agent)
    }

    /// As [`BrowserSession::new`], for the download of an address whose host is `host`, as
    /// [`CheckedUrl::host`] gives it.
    pub fn for_host(host: &str, records: Vec<CookieRecord>, user_agent: Option<String>) -> Self {
        Self {
            given_for: host.to_ascii_lowercase(),
            records,
            user_agent,
        }
    }

    /// The records, as given.
    pub fn records(&self) -> &[CookieRecord] {
        &self.records
    }

    /// The browser's user agent, where one was given.
    pub fn user_agent(&self) -> Option<&str> {
        self.user_agent.as_deref()
    }

    /// Whether the session holds anything that could be sent.
    pub fn is_empty(&self) -> bool {
        self.records.is_empty() && self.user_agent.is_none()
    }

    /// Whether the session was given for `host`: the download's own host, or one a record's
    /// domain covers. A request to any other host carries nothing of the session.
    pub fn covers(&self, host: &str) -> bool {
        let host = host.to_ascii_lowercase();
        host == self.given_for
            || self
                .records
                .iter()
                .any(|record| domain_matches(&host, &record.domain, record.host_only))
    }

    /// The value of the `Cookie` header for a request to `url`: the records that match its
    /// host, its path and its scheme, in the order they were given, as `name=value` joined by
    /// `; `. `None` where no record matches, and where the session does not cover the host.
    pub fn cookie_header_for(&self, url: &CheckedUrl) -> Option<String> {
        let host = url.host().to_ascii_lowercase();
        if !self.covers(&host) {
            return None;
        }
        let path = url.path();
        let secure = url.scheme() == Scheme::Https;
        let mut header = String::new();
        for record in &self.records {
            if !domain_matches(&host, &record.domain, record.host_only) {
                continue;
            }
            if !path_matches(path, &record.path) {
                continue;
            }
            if record.secure && !secure {
                continue;
            }
            if !header.is_empty() {
                header.push_str("; ");
            }
            header.push_str(&record.name);
            header.push('=');
            header.push_str(&record.value);
        }
        (!header.is_empty()).then_some(header)
    }
}

impl fmt::Debug for BrowserSession {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "BrowserSession({} records, user agent: {})",
            self.records.len(),
            if self.user_agent.is_some() {
                "<hidden>"
            } else {
                "none"
            }
        )
    }
}

/// Whether `host` matches the domain of a record (RFC 6265, section 5.1.3): equal where the
/// cookie is its host's alone, or where the domain is an address of IP; otherwise equal or a
/// subdomain, with the label boundary kept.
fn domain_matches(host: &str, domain: &str, host_only: bool) -> bool {
    let domain = domain.trim_matches(|character| character == '[' || character == ']');
    let host = host.trim_matches(|character| character == '[' || character == ']');
    if host.is_empty() || domain.is_empty() {
        return false;
    }
    if host == domain {
        return true;
    }
    if host_only || is_an_ip_address(domain) || is_an_ip_address(host) {
        return false;
    }
    host.len() > domain.len()
        && host.ends_with(domain)
        && host.as_bytes()[host.len() - domain.len() - 1] == b'.'
}

/// Whether the path of a request matches the path of a record (RFC 6265, section 5.1.4).
fn path_matches(request_path: &str, cookie_path: &str) -> bool {
    if request_path == cookie_path {
        return true;
    }
    if !request_path.starts_with(cookie_path) {
        return false;
    }
    cookie_path.ends_with('/') || request_path.as_bytes().get(cookie_path.len()) == Some(&b'/')
}

fn is_an_ip_address(text: &str) -> bool {
    text.parse::<IpAddr>().is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checked_url::parse;

    fn url(text: &str) -> CheckedUrl {
        parse(text).unwrap().url
    }

    fn record(name: &str, domain: &str, host_only: bool, path: &str, secure: bool) -> CookieRecord {
        CookieRecord {
            name: name.to_owned(),
            value: format!("{name}-value"),
            domain: domain.to_owned(),
            host_only,
            path: path.to_owned(),
            secure,
        }
    }

    #[test]
    fn a_record_is_sent_where_its_domain_its_path_and_its_scheme_match() {
        let session = BrowserSession::new(
            &url("https://files.example.org/private/archive.zip"),
            vec![
                record("sid", "files.example.org", true, "/", true),
                record("site", "example.org", false, "/", false),
                record("deep", "example.org", false, "/private", false),
                record("other", "example.org", false, "/public", false),
                record("plain", "files.example.org", true, "/", false),
            ],
            Some("Mozilla/5.0 Edge/159".to_owned()),
        );
        assert_eq!(
            session
                .cookie_header_for(&url("https://files.example.org/private/archive.zip"))
                .as_deref(),
            Some("sid=sid-value; site=site-value; deep=deep-value; plain=plain-value")
        );
        // Over plain HTTP the secure cookie stays behind.
        assert_eq!(
            session
                .cookie_header_for(&url("http://files.example.org/private/archive.zip"))
                .as_deref(),
            Some("site=site-value; deep=deep-value; plain=plain-value")
        );
        // The path `/private` matches `/private/x` and `/private`, not `/privateer`.
        assert_eq!(
            session
                .cookie_header_for(&url("https://files.example.org/privateer"))
                .as_deref(),
            Some("sid=sid-value; site=site-value; plain=plain-value")
        );
        // A subdomain gets the domain's cookies and not the host's own.
        assert_eq!(
            session
                .cookie_header_for(&url("https://cdn.example.org/private/x"))
                .as_deref(),
            Some("site=site-value; deep=deep-value")
        );
        // The parent gets the domain's cookies too; a lookalike nothing.
        assert_eq!(
            session
                .cookie_header_for(&url("https://example.org/private/x"))
                .as_deref(),
            Some("site=site-value; deep=deep-value")
        );
        assert_eq!(
            session.cookie_header_for(&url("https://notexample.org/private/x")),
            None
        );
        assert!(!session.covers("notexample.org"));
        assert!(session.covers("CDN.example.org"));
        assert!(session.covers("files.example.org"));
        assert_eq!(session.user_agent(), Some("Mozilla/5.0 Edge/159"));
        assert!(!session.is_empty());
    }

    #[test]
    fn a_domain_that_is_an_address_matches_by_equality_alone() {
        let session = BrowserSession::new(
            &url("http://127.0.0.1:8080/files/a"),
            vec![
                record("local", "127.0.0.1", false, "/", false),
                record("six", "[::1]", false, "/", false),
            ],
            None,
        );
        // Another port is the same host; another loopback address is not.
        assert_eq!(
            session
                .cookie_header_for(&url("http://127.0.0.1:9090/files/b"))
                .as_deref(),
            Some("local=local-value")
        );
        assert_eq!(
            session
                .cookie_header_for(&url("http://[::1]:8080/files/b"))
                .as_deref(),
            Some("six=six-value")
        );
        assert_eq!(
            session.cookie_header_for(&url("http://10.127.0.0.1.nip.io/")),
            None
        );
        assert!(!session.covers("1.127.0.0.1"));
        assert_eq!(
            format!("{session:?}"),
            "BrowserSession(2 records, user agent: none)"
        );
    }

    #[test]
    fn a_session_covers_the_host_it_was_given_for_even_without_a_matching_record() {
        let session = BrowserSession::new(
            &url("https://downloads.example.net/x.bin"),
            vec![],
            Some("Mozilla/5.0".to_owned()),
        );
        assert!(session.covers("downloads.example.net"));
        assert!(!session.covers("example.net"));
        assert_eq!(
            session.cookie_header_for(&url("https://downloads.example.net/x.bin")),
            None
        );
        assert_eq!(
            format!("{session:?}"),
            "BrowserSession(0 records, user agent: <hidden>)"
        );
    }

    #[test]
    fn the_matching_of_a_domain_and_a_path_follows_the_rules_of_cookies() {
        assert!(domain_matches("a.example.org", "example.org", false));
        assert!(domain_matches("example.org", "example.org", false));
        assert!(!domain_matches("aexample.org", "example.org", false));
        assert!(!domain_matches("example.org", "a.example.org", false));
        assert!(!domain_matches("a.example.org", "example.org", true));
        assert!(domain_matches("a.example.org", "a.example.org", true));
        assert!(!domain_matches("x.127.0.0.1", "127.0.0.1", false));
        assert!(domain_matches("::1", "[::1]", false));
        assert!(!domain_matches("", "example.org", false));

        assert!(path_matches("/", "/"));
        assert!(path_matches("/a/b", "/"));
        assert!(path_matches("/a/b", "/a"));
        assert!(path_matches("/a/b", "/a/"));
        assert!(!path_matches("/ab", "/a"));
        assert!(!path_matches("/", "/a"));
    }
}
