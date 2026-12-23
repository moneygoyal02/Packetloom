//! The two fetches the tools of the media manager ask of the engine (Phase 8, subphase 8C;
//! docs/phase-8-plan.md, Decision D and section 4.4): a release's asset, written to a file the
//! caller names and hashed as it arrives, under a cap; and one request of a project's `latest`
//! address with no redirect followed, which answers with where it points. Both go by the rules
//! of a download's first request: the engine's address rules, its TLS verification and the
//! proxy of the settings. Nothing is put on record.

use std::io::Write;
use std::path::Path;

use ipc_protocol::{DigestAlgorithm, ErrorCode};
use network_manager::headers::ContentCoding;
use network_manager::{
    AddressClass, Body, ConnectionManager, Hop, ProxySetting, Request, RequestOrigin, SystemProxy, fetch,
    parse_url, status_error,
};
use segment_manager::Hasher;

use crate::asking::url_refusal;
use crate::config::{EngineConfig, Environment};
use crate::coordinator::{Halt, new_session};
use crate::types::Failure;

/// What a fetch of a file came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FetchedFile {
    pub bytes: u64,
    /// The SHA-256 of the bytes written, in lower-case hexadecimal.
    pub sha256: String,
    /// The address the redirects ended at, without its query string.
    pub final_url: String,
    pub redirects: usize,
}

/// How much of a body is read at a time.
const PIECE: usize = 64 * 1024;

/// What a fetch of a file is given: where it goes, how much it may be, and who is told how far
/// it has come.
pub struct FileTarget<'a> {
    pub file: &'a Path,
    /// The most bytes taken; one more ends the fetch.
    pub cap: u64,
    pub progress: &'a (dyn Fn(u64) + Send + Sync),
}

/// Fetches the file at `url` to `target.file`: one `GET` by the rules of a download's first
/// request, redirects followed as the engine follows them, the body written as it arrives and
/// hashed, at most `target.cap` bytes; `target.progress` is told the bytes so far after each
/// piece. A file that is not fetched whole is removed.
///
/// # Errors
///
/// `url_invalid` for an address the engine does not accept, or one with a sign-in in it;
/// `proxy_setting` as for a preflight; `size_limit` where the server states a length beyond
/// the cap, or sends more than it; otherwise the failure of the request, or what the server's
/// status means.
pub(crate) async fn fetch_to_file(
    config: &EngineConfig,
    environment: &Environment,
    connections: &ConnectionManager,
    url: &str,
    origin: RequestOrigin,
    target: FileTarget<'_>,
) -> Result<FetchedFile, Failure> {
    let parsed = parse_url(url).map_err(|error| url_refusal(&error))?;
    if parsed.credentials.is_some() {
        return Err(Failure::new(
            ErrorCode::UrlInvalid,
            "a tool is fetched from its project's release page, which asks for no sign-in",
        ));
    }
    let (session, _) = match new_session(config, environment, origin, false, connections.register(1)).await {
        Ok((session, way_notes)) => (session, way_notes.said),
        Err(Halt::Failed(failure) | Halt::Attention(_, failure)) => return Err(failure),
        Err(Halt::Completed(_) | Halt::Skipped { .. } | Halt::Stopped) => {
            return Err(Failure::new(
                ErrorCode::Internal,
                "making the session of a fetch ended like a download",
            ));
        }
    };
    let fetched = fetch(&session, Request::get(parsed.url)).await?;
    let head = fetched.response.head().clone();
    let redirects = fetched.redirected_from.len();
    if !(200..=299).contains(&head.status) {
        return Err(status_error(head.status, false).into());
    }
    if let Some(length) = head.content_length
        && head.coding == ContentCoding::Identity
        && length > target.cap
    {
        return Err(too_large(target.cap));
    }
    let mut body = fetched.response.into_decoded_body()?;
    let result = write_body(&mut body, target.file, target.cap, target.progress).await;
    drop(body);
    match result {
        Ok((bytes, sha256)) => Ok(FetchedFile {
            bytes,
            sha256,
            final_url: head.url.redacted(),
            redirects,
        }),
        Err(failure) => {
            let _ = std::fs::remove_file(target.file);
            Err(failure)
        }
    }
}

async fn write_body(
    body: &mut Body,
    file: &Path,
    cap: u64,
    progress: &(dyn Fn(u64) + Send + Sync),
) -> Result<(u64, String), Failure> {
    // The file is written with the standard library, a piece at a time: a release's asset is
    // tens of megabytes, and each write goes to the system's cache.
    let mut output = std::fs::File::create(file).map_err(not_written)?;
    let mut hasher = Hasher::new(&[DigestAlgorithm::Sha256]);
    let mut piece = vec![0_u8; PIECE];
    let mut bytes: u64 = 0;
    loop {
        let read = body.read(&mut piece).await?;
        if read == 0 {
            break;
        }
        bytes += u64::try_from(read).unwrap_or(u64::MAX);
        if bytes > cap {
            return Err(too_large(cap));
        }
        hasher.update(&piece[..read]);
        output.write_all(&piece[..read]).map_err(not_written)?;
        progress(bytes);
    }
    output.flush().map_err(not_written)?;
    drop(output);
    let sha256 = hasher
        .finish()
        .pop()
        .map(|digest| digest.hex())
        .unwrap_or_default();
    Ok((bytes, sha256))
}

/// A file that could not be written: the disk is full, the folder refuses, or the like.
fn not_written(error: std::io::Error) -> Failure {
    let code = match error.kind() {
        std::io::ErrorKind::PermissionDenied => ErrorCode::FsPermission,
        std::io::ErrorKind::StorageFull => ErrorCode::DiskFull,
        _ => ErrorCode::FsPermission,
    };
    Failure::new(code, format!("the file could not be written: {error}"))
}

fn too_large(cap: u64) -> Failure {
    Failure::new(
        ErrorCode::SizeLimit,
        format!("the file is larger than the {cap} bytes the release names"),
    )
}

/// Judges an address the media manager is to hand to a tool for a probe (Phase 8, subphase
/// 8D; docs/phase-8-plan.md, section 4.7): read as a download's address is, with no sign-in in
/// it (an argument of a program is no place for one, and the tool is given none), and not an
/// address of the local network written as one (the tool resolves names itself and asks
/// nobody; what a name resolves to is the tool's own request). The address as the tool is
/// given it: its fragment left out, as a browser leaves it out.
///
/// # Errors
///
/// `url_invalid` for an address the engine does not accept, or one with a sign-in in it;
/// `url_blocked` for an address of the local network written as one.
pub(crate) fn probe_address(environment: &Environment, url: &str) -> Result<String, Failure> {
    let parsed = parse_url(url).map_err(|error| url_refusal(&error))?;
    if parsed.credentials.is_some() {
        return Err(Failure::new(
            ErrorCode::UrlInvalid,
            "an address with a sign-in in it is not probed: a tool is given no sign-in",
        ));
    }
    let literal = parsed.url.literal_address();
    let host_is_local_by_name = parsed.url.host().eq_ignore_ascii_case("localhost");
    if let Some(address) = literal {
        #[cfg(feature = "testing")]
        let class = match environment.hooks.classifier.as_ref() {
            Some(classifier) => classifier(address),
            None => network_manager::classify(address),
        };
        #[cfg(not(feature = "testing"))]
        let class = {
            let _ = environment;
            network_manager::classify(address)
        };
        if class != AddressClass::Public {
            return Err(Failure::new(
                ErrorCode::UrlBlocked,
                "an address of the local network is not probed",
            ));
        }
    } else if host_is_local_by_name {
        return Err(Failure::new(
            ErrorCode::UrlBlocked,
            "an address of this machine is not probed",
        ));
    }
    Ok(parsed.url.as_str().to_owned())
}

/// What a tool is given of the proxy setting for a request of `url` (Phase 8, Decisions F
/// and M): the proxy the setting in force names for that address, written without a user and
/// a password, or nothing where the address goes to its source. A proxy with a sign-in is
/// never given to a tool, since a tool is given no sign-in.
///
/// # Errors
///
/// `url_invalid` for an address the engine does not accept; `proxy_needs_sign_in` where the
/// proxy in force has a sign-in; `proxy_setting` where the system's setting cannot be followed.
pub(crate) fn proxy_for_tool(
    config: &EngineConfig,
    environment: &Environment,
    url: &str,
) -> Result<Option<String>, Failure> {
    let parsed = parse_url(url).map_err(|error| url_refusal(&error))?;
    let rules = match &config.proxy {
        ProxySetting::System => match (environment.system_proxy)() {
            SystemProxy::Follow { rules, .. } => *rules,
            SystemProxy::CannotFollow { why } => {
                return Err(Failure::new(ErrorCode::ProxySetting, why));
            }
        },
        other => other.rules().unwrap_or_default(),
    };
    match rules.proxy_for(&parsed.url) {
        None => Ok(None),
        Some(proxy) if proxy.credentials().is_some() => Err(Failure::new(
            ErrorCode::ProxyNeedsSignIn,
            "the proxy of the settings has a sign-in, which is never given to a tool",
        )),
        Some(proxy) => Ok(Some(proxy.to_string())),
    }
}

/// Sends one `GET` to `url` and follows nothing: the address the server redirects to, made
/// absolute against `url`, or `None` for an answer that is no redirect. The body of the
/// answer is not read.
///
/// # Errors
///
/// `url_invalid` for an address the engine does not accept; `proxy_setting` as for a
/// preflight; `redirect_invalid` for a redirect without a usable target; otherwise the
/// failure of the request.
pub(crate) async fn redirect_target(
    config: &EngineConfig,
    environment: &Environment,
    connections: &ConnectionManager,
    url: &str,
    origin: RequestOrigin,
) -> Result<Option<String>, Failure> {
    let parsed = parse_url(url).map_err(|error| url_refusal(&error))?;
    let (session, _) = match new_session(config, environment, origin, false, connections.register(1)).await {
        Ok((session, way_notes)) => (session, way_notes.said),
        Err(Halt::Failed(failure) | Halt::Attention(_, failure)) => return Err(failure),
        Err(Halt::Completed(_) | Halt::Skipped { .. } | Halt::Stopped) => {
            return Err(Failure::new(
                ErrorCode::Internal,
                "making the session of a fetch ended like a download",
            ));
        }
    };
    let request = Request::get(parsed.url);
    let response = session.own_line().send(&request, Hop::First).await?;
    let head = response.head().clone();
    drop(response);
    if !head.is_redirect() {
        return Ok(None);
    }
    let location = match &head.location {
        Some(Ok(location)) => location.clone(),
        Some(Err(problem)) => {
            return Err(Failure::new(
                ErrorCode::RedirectInvalid,
                format!("the release page redirects ambiguously: {problem}"),
            ));
        }
        None => {
            return Err(Failure::new(
                ErrorCode::RedirectInvalid,
                "the release page redirects without saying where to",
            ));
        }
    };
    let target = head.url.join(&location).map_err(|problem| {
        Failure::new(
            ErrorCode::RedirectInvalid,
            format!("the release page redirects to an address that cannot be used: {problem}"),
        )
    })?;
    if target.credentials.is_some() {
        return Err(Failure::new(
            ErrorCode::RedirectInvalid,
            "the release page redirects to an address with a sign-in in it",
        ));
    }
    Ok(Some(target.url.as_str().to_owned()))
}
