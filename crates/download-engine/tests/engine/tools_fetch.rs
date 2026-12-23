//! The two fetches of the tools (Phase 8, subphase 8C; docs/phase-8-plan.md, section 4.4): a
//! release's asset to a file, hashed as it arrives and capped; and one request of a `latest`
//! address that follows nothing. And the two judgements the probe asks of the engine (subphase
//! 8D, section 4.7): an address a tool may be handed, and the proxy a tool is given for it.

use std::sync::{Arc, Mutex};

use crate::common::{Lab, assert_headers_are_the_documented_ones, lab_following};
use download_engine::{
    BypassList, Credentials, EnvironmentSetting, ErrorCode, Proxy, ProxySetting, RequestOrigin, SystemProxy,
};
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

#[tokio::test]
async fn an_address_for_a_probe_is_judged_without_a_sign_in_and_off_the_local_network() {
    let lab = Lab::new();
    let engine = lab.engine();
    // Taken as given, its fragment left out.
    assert_eq!(
        engine
            .probe_address("https://media.example/watch?v=1#t=10")
            .unwrap(),
        "https://media.example/watch?v=1"
    );
    assert_eq!(
        engine.probe_address("http://cdn.example/a.mp4").unwrap(),
        "http://cdn.example/a.mp4"
    );
    // Refused: a sign-in in the address (never an argument of a program), another scheme, no
    // address at all.
    let signed = engine
        .probe_address("https://user:secret@media.example/x")
        .unwrap_err();
    assert_eq!(signed.code, ErrorCode::UrlInvalid);
    assert!(!format!("{signed:?}").contains("secret"));
    assert_eq!(
        engine.probe_address("ftp://media.example/x").unwrap_err().code,
        ErrorCode::UrlInvalid
    );
    assert_eq!(
        engine.probe_address("not an address").unwrap_err().code,
        ErrorCode::UrlInvalid
    );
    // Refused: the local network, written as an address or as this machine's name. The lab's
    // engine, like the product's, takes the loopback address for what it is.
    for local in [
        "http://127.0.0.1:8080/clip.mp4",
        "http://10.0.0.7/clip.mp4",
        "http://192.168.1.20/clip.mp4",
        "http://[::1]/clip.mp4",
        "http://localhost/clip.mp4",
        "http://LOCALHOST:9/clip.mp4",
    ] {
        assert_eq!(
            engine.probe_address(local).unwrap_err().code,
            ErrorCode::UrlBlocked,
            "{local}"
        );
    }
    // A test whose server plays a public host says so with the classifier of the hooks, as the
    // service's tests do: the loopback address is then public, and no other.
    let mut public = Lab::new();
    public.environment.hooks.classifier = Some(download_engine::testing::public_loopback());
    let engine = public.engine();
    assert!(engine.probe_address("http://127.0.0.1:8080/clip.mp4").is_ok());
    assert_eq!(
        engine.probe_address("http://10.0.0.7/clip.mp4").unwrap_err().code,
        ErrorCode::UrlBlocked
    );
}

/// A hold on one connection of the engine's budget, for a transfer the tool makes (subphase
/// 8E): it counts as one connection while it is kept, and as none once it is dropped; an
/// address the engine does not take is refused.
#[tokio::test]
async fn a_connection_is_held_for_a_transfer_of_the_tools_and_given_back_when_the_hold_is_dropped() {
    let lab = Lab::new();
    let engine = lab.engine();
    assert_eq!(engine.connections().open(), 0);
    let hold = engine
        .hold_a_connection("https://media.example/watch?v=1")
        .await
        .unwrap();
    assert_eq!(engine.connections().open(), 1);
    let second = engine.hold_a_connection("https://other.example/x").await.unwrap();
    assert_eq!(engine.connections().open(), 2);
    drop(hold);
    assert_eq!(engine.connections().open(), 1);
    drop(second);
    assert_eq!(engine.connections().open(), 0);
    assert_eq!(
        engine.hold_a_connection("nonsense").await.unwrap_err().code,
        ErrorCode::UrlInvalid
    );
}

#[tokio::test]
async fn the_proxy_a_tool_is_given_is_the_settings_without_its_sign_in_or_nothing() {
    // The test names the setting itself. In a run through a proxy the engines of a lab are given
    // the proxy of the run in its place, which has a sign-in: the eighty-sixth run answered the
    // first question below with `proxy_needs_sign_in` on every proxy suite.
    let mut lab = Lab::new().directly(
        "the test is about the proxy setting it names itself, and the proxy of the run, which has a sign-in, would stand in its place",
    );
    lab.config.proxy = ProxySetting::Direct;
    assert_eq!(
        lab.engine()
            .proxy_for_tool("https://media.example/watch?v=1")
            .unwrap(),
        None
    );

    let plain = Proxy::parse("http://proxy.example:3128").unwrap();
    lab.config.proxy = ProxySetting::Named {
        proxy: plain.clone(),
        bypass: BypassList::parse("media.example").unwrap(),
    };
    let engine = lab.engine();
    assert_eq!(
        engine
            .proxy_for_tool("https://other.example/x")
            .unwrap()
            .as_deref(),
        Some("http://proxy.example:3128")
    );
    // The list of exceptions covers the host: the tool goes to the source.
    assert_eq!(
        engine.proxy_for_tool("https://media.example/watch?v=1").unwrap(),
        None
    );
    assert_eq!(
        engine.proxy_for_tool("nonsense").unwrap_err().code,
        ErrorCode::UrlInvalid
    );

    // A proxy with a sign-in is never given to a tool, and the refusal names no secret.
    lab.config.proxy = ProxySetting::Named {
        proxy: plain.with_credentials(Credentials::new("user", "secret")),
        bypass: BypassList::none(),
    };
    let refused = lab
        .engine()
        .proxy_for_tool("https://other.example/x")
        .unwrap_err();
    assert_eq!(refused.code, ErrorCode::ProxyNeedsSignIn);
    assert!(!format!("{refused:?}").contains("secret"));

    // The system's setting is followed for a tool as for a download: what it names for the
    // kind of the address, given without a sign-in or refused for having one.
    let (mut lab, _, system) = lab_following(SystemProxy::from_environment(&EnvironmentSetting {
        https_proxy: Some("http://user:secret@proxy.example:3128"),
        http_proxy: Some("http://proxy.example:3128"),
        ..EnvironmentSetting::default()
    }));
    let engine = lab.engine();
    assert_eq!(
        engine
            .proxy_for_tool("http://cdn.example/a.mp4")
            .unwrap()
            .as_deref(),
        Some("http://proxy.example:3128")
    );
    let refused = engine.proxy_for_tool("https://other.example/x").unwrap_err();
    assert_eq!(refused.code, ErrorCode::ProxyNeedsSignIn);
    assert!(!format!("{refused:?}").contains("secret"));
    assert_eq!(system.times_read(), 2);
    // Told to connect directly, the engine asks the system nothing: what the environment names,
    // sign-in or none, is not the setting.
    lab.config.proxy = ProxySetting::Direct;
    assert_eq!(
        lab.engine().proxy_for_tool("https://other.example/x").unwrap(),
        None
    );
    assert_eq!(system.times_read(), 2);
}
