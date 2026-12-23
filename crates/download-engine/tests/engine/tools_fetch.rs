//! The two fetches of the tools (Phase 8, subphase 8C; docs/phase-8-plan.md, section 4.4): a
//! release's asset to a file, hashed as it arrives and capped; and one request of a `latest`
//! address that follows nothing.

use std::sync::{Arc, Mutex};

use crate::common::{Lab, assert_headers_are_the_documented_ones};
use download_engine::{ErrorCode, RequestOrigin};
use test_support::{Content, FileResource, Reply, TestServer, hex, sha256_of};

#[tokio::test]
async fn an_asset_is_fetched_to_the_file_hashed_as_it_arrives_and_its_redirect_followed() {
    let content = Content::new(801, 3_000_000);
    let file = FileResource::new(content);
    let server = TestServer::start(move |request| {
        if request.path() == "/releases/download/2026.12.12/yt-dlp.exe" {
            return Reply::redirect(302, "/objects/abc?token=signed");
        }
        file.respond(request)
    });
    let lab = Lab::new();
    let scratch = test_support::scratch_dir();
    let part = scratch.path().join("yt-dlp.exe.part");
    let seen = Arc::new(Mutex::new(Vec::new()));
    let seen_by_progress = Arc::clone(&seen);
    let progress = move |bytes: u64| seen_by_progress.lock().unwrap().push(bytes);

    let fetched = lab
        .engine()
        .fetch_to_file(
            &server.url("/releases/download/2026.12.12/yt-dlp.exe"),
            RequestOrigin::Typed,
            &part,
            3_000_000,
            &progress,
        )
        .await
        .unwrap();

    assert_eq!(fetched.bytes, 3_000_000);
    assert_eq!(fetched.sha256, hex(&sha256_of(&content.bytes(0..3_000_000))));
    assert_eq!(fetched.redirects, 1);
    assert!(
        fetched.final_url.ends_with("/objects/abc?…"),
        "{}",
        fetched.final_url
    );
    assert_eq!(std::fs::read(&part).unwrap(), content.bytes(0..3_000_000));
    let seen = seen.lock().unwrap();
    assert!(seen.len() >= 2, "{seen:?}");
    assert_eq!(seen.last().copied(), Some(3_000_000));
    assert!(seen.windows(2).all(|pair| pair[0] < pair[1]));
    drop(seen);
    let requests = server.requests();
    assert_eq!(requests.len(), 2);
    assert!(requests.iter().all(|request| request.method == "GET"));
    assert_headers_are_the_documented_ones(&server);
    server.assert_downloads_only();
    // The engine put nothing on record and wrote no file of its own.
    assert!(lab.files().is_empty());
}

#[tokio::test]
async fn an_asset_beyond_the_cap_is_refused_whether_stated_or_sent_and_the_file_removed() {
    let content = Content::new(802, 200_000);
    let stated = FileResource::new(content);
    let server = TestServer::start(move |request| stated.respond(request));
    let lab = Lab::new();
    let scratch = test_support::scratch_dir();
    let part = scratch.path().join("asset.part");
    let no_progress = |_: u64| {};

    // Stated by the server: refused before a byte of the body is read.
    let failure = lab
        .engine()
        .fetch_to_file(
            &server.url("/asset.zip"),
            RequestOrigin::Typed,
            &part,
            199_999,
            &no_progress,
        )
        .await
        .unwrap_err();
    assert_eq!(failure.code, ErrorCode::SizeLimit);
    assert!(!part.exists());

    // Sent without a length: refused as the bytes pass the cap, and what was written removed.
    let without_length = TestServer::start(move |_request| {
        Reply::bytes(200, content.bytes(0..200_000)).without_header("Content-Length")
    });
    let failure = lab
        .engine()
        .fetch_to_file(
            &without_length.url("/asset.zip"),
            RequestOrigin::Typed,
            &part,
            100_000,
            &no_progress,
        )
        .await
        .unwrap_err();
    assert_eq!(failure.code, ErrorCode::SizeLimit);
    assert!(!part.exists());

    // A refusal by the server, and an address with a sign-in in it.
    let refusing = TestServer::start(|_request| Reply::empty(404));
    let failure = lab
        .engine()
        .fetch_to_file(
            &refusing.url("/asset.zip"),
            RequestOrigin::Typed,
            &part,
            100_000,
            &no_progress,
        )
        .await
        .unwrap_err();
    assert_eq!(failure.code, ErrorCode::Http404);
    assert!(!part.exists());
    let signed_in = server.url("/asset.zip").replace("http://", "http://user:secret@");
    let failure = lab
        .engine()
        .fetch_to_file(&signed_in, RequestOrigin::Typed, &part, 100_000, &no_progress)
        .await
        .unwrap_err();
    assert_eq!(failure.code, ErrorCode::UrlInvalid);
    assert!(!format!("{failure:?}").contains("secret"));
    assert_eq!(server.requests().len(), 1);
}

#[tokio::test]
async fn the_latest_address_is_asked_once_and_its_redirect_reported_and_not_followed() {
    let server = TestServer::start(|request| match request.path() {
        "/yt-dlp/yt-dlp/releases/latest" => Reply::redirect(302, "/yt-dlp/yt-dlp/releases/tag/2027.01.05"),
        "/no-redirect" => Reply::web_page(200, "a page"),
        "/to-nowhere" => Reply::empty(302),
        "/to-a-sign-in" => Reply::redirect(302, "http://user:secret@elsewhere.test/x"),
        _ => Reply::empty(404),
    });
    let lab = Lab::new();

    let target = lab
        .engine()
        .redirect_target(
            &server.url("/yt-dlp/yt-dlp/releases/latest"),
            RequestOrigin::Typed,
        )
        .await
        .unwrap();
    assert_eq!(
        target.as_deref(),
        Some(server.url("/yt-dlp/yt-dlp/releases/tag/2027.01.05").as_str())
    );
    // One request: the redirect was reported, not followed.
    assert_eq!(server.requests().len(), 1);
    assert_eq!(server.requests()[0].method, "GET");

    let none = lab
        .engine()
        .redirect_target(&server.url("/no-redirect"), RequestOrigin::Typed)
        .await
        .unwrap();
    assert_eq!(none, None);
    let failure = lab
        .engine()
        .redirect_target(&server.url("/to-nowhere"), RequestOrigin::Typed)
        .await
        .unwrap_err();
    assert_eq!(failure.code, ErrorCode::RedirectInvalid);
    let failure = lab
        .engine()
        .redirect_target(&server.url("/to-a-sign-in"), RequestOrigin::Typed)
        .await
        .unwrap_err();
    assert_eq!(failure.code, ErrorCode::RedirectInvalid);
    assert!(!format!("{failure:?}").contains("secret"));
    assert_eq!(server.requests().len(), 4);
    assert_headers_are_the_documented_ones(&server);
    server.assert_downloads_only();
    assert!(lab.files().is_empty());
}
