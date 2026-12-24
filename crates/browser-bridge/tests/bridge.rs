//! The bridge against an engine of the tests' own, served at the doors the bridge names for a
//! test run: every type of message, every limit and refusal, the caller check, an engine that
//! is not there, one that answers nothing, and the file of a test run with and without the
//! shell beside the program (docs/phase-7-plan.md, sections 4.6 and 7).
//!
//! The bridge is run as the program runs it: its arguments, one message on its input, one
//! answer on its output, and the exit code back. Every test gives it a folder of its own for
//! its program, with the file of the run beside it, so that the bridge reaches the test's
//! engine and never the user's.

// Test helpers outside `#[test]` functions may unwrap: a failure there should fail the test.
#![allow(clippy::unwrap_used)]

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::thread::JoinHandle;
use std::time::Duration;

use browser_bridge::{
    ANSWER_PATIENCE, EXIT_ANSWERED, EXIT_NOTHING_TO_ANSWER, LOG_FILE, Setup, caller, message, run_file,
};
use ipc_protocol::{
    BrowserRules, Capability, EventEnvelope, HelloResult, PROTOCOL_VERSION, RequestEnvelope,
    ResponseEnvelope, Role, brand, method,
};
use platform_services::endpoint::{EndpointNames, Listener, endpoint_names, run_suffix};
use serde_json::{Value, json};
use service_host::endpoint::{self, Doors, Ended, Policy};
use service_host::{EngineClient, HostConfig, InProcessClient, ServiceHost};
use test_support::{Content, FileResource, Reply, TestServer};
use tokio::sync::oneshot;

/// An engine served at doors of the test's own, on a thread of its own, as the engine process
/// serves its doors; with a session of the role `ui` inside the process, for what the window
/// would do: the settings, and the following of the browser's topic.
struct Served {
    folder: test_support::TempDir,
    ui: InProcessClient,
    runtime: tokio::runtime::Runtime,
    next_id: std::cell::Cell<u64>,
    signal: Option<oneshot::Sender<()>>,
    serving: Option<JoinHandle<Result<Ended, endpoint::ServeError>>>,
}

impl Served {
    /// Served at the doors of the run that keeps to the test's folder, under the product's
    /// identifier, as the end-to-end script's engine is.
    fn of_a_run() -> Self {
        let folder = test_support::scratch_dir();
        let names = endpoint_names(brand::IDENTIFIER, Some(&run_suffix(folder.path()))).unwrap();
        Self::at(folder, names)
    }

    /// Served at the doors a user of `identifier` would have, as the installed engine is: the
    /// test's identifier, so that the user's own doors are never touched.
    fn of_a_user(identifier: &str) -> Self {
        let folder = test_support::scratch_dir();
        let names = endpoint_names(identifier, None).unwrap();
        Self::at(folder, names)
    }

    /// Served as [`Served::of_a_run`], by an engine that takes the loopback address of the
    /// tests' server for a host of the public network: a capture is answered by the engine's
    /// own first request, and a download that was handed over reaches an address of the
    /// machine itself only on the user's word.
    fn of_a_run_that_reaches_the_tests_server() -> Self {
        let folder = test_support::scratch_dir();
        let names = endpoint_names(brand::IDENTIFIER, Some(&run_suffix(folder.path()))).unwrap();
        Self::with(folder, names, HostConfig::with_public_loopback)
    }

    fn at(folder: test_support::TempDir, names: EndpointNames) -> Self {
        Self::with(folder, names, |config| config)
    }

    fn with(
        folder: test_support::TempDir,
        names: EndpointNames,
        adjusted: impl FnOnce(HostConfig) -> HostConfig,
    ) -> Self {
        let own = platform_services::paths::layout_below(folder.path());
        let mut config = HostConfig::new(own);
        config.cloud_sync_roots.clear();
        config.worker_threads = 2;
        let host = ServiceHost::start(adjusted(config)).unwrap();
        let ui = host.connect();
        let (send_signal, signal) = oneshot::channel::<()>();
        let (bound, is_bound) = mpsc::channel();
        let doors_of = names.clone();
        let serving = std::thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            let policy = Policy {
                grace: Duration::from_secs(60),
                ends_when_idle: false,
                ..Policy::default()
            };
            let how = runtime.block_on(async {
                let doors = Doors::bind(&doors_of).unwrap();
                bound.send(()).unwrap();
                endpoint::serve(&host, doors, policy, async move {
                    let _ = signal.await;
                })
                .await
            });
            drop(runtime);
            host.shutdown();
            how
        });
        is_bound.recv_timeout(Duration::from_secs(10)).unwrap();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap();
        let served = Self {
            folder,
            ui,
            runtime,
            next_id: std::cell::Cell::new(1),
            signal: Some(send_signal),
            serving: Some(serving),
        };
        let hello = served.ask(
            method::ENGINE_HELLO,
            json!({ "protocols": [PROTOCOL_VERSION], "client": { "role": "ui", "name": "test", "version": "0" } }),
        );
        assert!(hello.ok, "{hello:?}");
        served
    }

    /// One request of the window's session, answered.
    fn ask(&self, method_name: &str, params: Value) -> ResponseEnvelope {
        let id = self.next_id.get();
        self.next_id.set(id + 1);
        self.runtime
            .block_on(self.ui.request(RequestEnvelope::new(id, method_name, params)))
    }

    /// The result of one request of the window's session, which has to go through.
    fn result(&self, method_name: &str, params: Value) -> Value {
        let response = self.ask(method_name, params);
        assert!(response.ok, "{method_name}: {response:?}");
        response.result.unwrap_or(Value::Null)
    }

    /// The next event of `name` the window's session hears, within a moment; the events of
    /// other names on the way (a download that changes its state) are passed over.
    fn event_named(
        &self,
        events: &mut tokio::sync::mpsc::Receiver<EventEnvelope>,
        name: &str,
    ) -> Option<EventEnvelope> {
        self.runtime.block_on(async {
            for _ in 0..50 {
                let event = tokio::time::timeout(Duration::from_secs(2), events.recv())
                    .await
                    .ok()
                    .flatten()?;
                if event.event == name {
                    return Some(event);
                }
            }
            None
        })
    }

    /// A folder below the test's own for the files of its downloads, made for it and set as
    /// the folder for downloads.
    fn with_a_folder_for_downloads(&self) -> String {
        let files = self.folder.path().join("files");
        std::fs::create_dir_all(&files).unwrap();
        let folder = files.to_string_lossy().into_owned();
        self.result(
            method::SETTINGS_SET,
            json!({ "engine": { "download_folder": folder } }),
        );
        folder
    }

    /// Ends the engine as a signal of the session ends the engine process.
    fn end(&mut self) {
        if let Some(signal) = self.signal.take() {
            let _ = signal.send(());
        }
        if let Some(serving) = self.serving.take() {
            serving.join().unwrap().unwrap();
        }
    }
}

impl Drop for Served {
    fn drop(&mut self) {
        self.end();
    }
}

/// The bridge's own folder for a test: its program's folder, with the file of a run beside
/// it, and a folder for its log.
struct Bridge {
    /// The folder of the program and the log, kept for as long as the bridge is.
    _folder: test_support::TempDir,
    setup: Setup,
}

impl Bridge {
    /// A bridge of a test run: the file beside its program names the run of `served`, and the
    /// shell is not beside it.
    fn of_the_run(served: &Served) -> Self {
        let bridge = Self::bare(brand::IDENTIFIER);
        std::fs::write(
            bridge.program_folder().join(run_file::file_name()),
            format!("{}\n", run_suffix(served.folder.path())),
        )
        .unwrap();
        bridge
    }

    /// A bridge of a test run whose file names a run nothing serves.
    fn of_no_run() -> Self {
        let bridge = Self::bare(brand::IDENTIFIER);
        std::fs::write(
            bridge.program_folder().join(run_file::file_name()),
            "0123456789ab",
        )
        .unwrap();
        bridge
    }

    /// A bridge with nothing beside its program: the installed form, reaching the doors of
    /// `identifier` for the user.
    fn bare(identifier: &str) -> Self {
        let folder = test_support::scratch_dir();
        let program_folder = folder.path().join("program");
        let logs_folder = folder.path().join("logs");
        std::fs::create_dir_all(&program_folder).unwrap();
        let setup = Setup {
            arguments: vec![caller::EXTENSION_ID_FIREFOX.to_owned()],
            identifier: identifier.to_owned(),
            program_folder: Some(program_folder),
            logs_folder: Some(logs_folder),
            patience: ANSWER_PATIENCE,
        };
        Self {
            _folder: folder,
            setup,
        }
    }

    fn program_folder(&self) -> &Path {
        self.setup.program_folder.as_deref().unwrap()
    }

    fn log_file(&self) -> PathBuf {
        self.setup.logs_folder.as_deref().unwrap().join(LOG_FILE)
    }

    /// Runs the bridge as the program runs, with `message` on its input.
    fn run(&self, message: &Value) -> Outcome {
        self.run_bytes(&framed(&serde_json::to_vec(message).unwrap()))
    }

    /// Runs the bridge with these bytes on its input.
    fn run_bytes(&self, input: &[u8]) -> Outcome {
        let mut input: &[u8] = input;
        let mut output = Vec::new();
        let mut errors = Vec::new();
        let code = browser_bridge::run(&self.setup, &mut input, &mut output, &mut errors);
        Outcome {
            code,
            answer: unframed(&output),
            errors: String::from_utf8(errors).unwrap(),
            left: input.len(),
        }
    }
}

/// What one run of the bridge came to.
#[derive(Debug)]
struct Outcome {
    code: u8,
    /// The one answer, where one was written.
    answer: Option<Value>,
    /// What went to the standard error: the bridge's log in a test run.
    errors: String,
    /// How many bytes of the input were left unread.
    left: usize,
}

impl Outcome {
    fn answer(&self) -> &Value {
        assert_eq!(self.code, EXIT_ANSWERED, "{self:?}");
        self.answer.as_ref().unwrap()
    }
}

/// A message as the browser writes one: the length in the machine's byte order, then the JSON.
fn framed(bytes: &[u8]) -> Vec<u8> {
    let mut framed = u32::try_from(bytes.len()).unwrap().to_ne_bytes().to_vec();
    framed.extend_from_slice(bytes);
    framed
}

/// The one answer the bridge wrote, read as the browser reads it: nothing else may be there.
fn unframed(output: &[u8]) -> Option<Value> {
    if output.is_empty() {
        return None;
    }
    let (length, body) = output.split_at(4);
    let length = u32::from_ne_bytes(length.try_into().unwrap());
    assert_eq!(
        usize::try_from(length).unwrap(),
        body.len(),
        "one answer, and nothing after it"
    );
    Some(serde_json::from_slice(body).unwrap())
}

fn ping(id: &str) -> Value {
    json!({ "v": 1, "id": id, "type": "ping" })
}

fn status(id: &str) -> Value {
    json!({ "v": 1, "id": id, "type": "status" })
}

fn capture(id: &str, browser: &str, item: Value) -> Value {
    json!({ "v": 1, "id": id, "type": "capture", "browser": browser, "item": item })
}

fn item(url: &str) -> Value {
    json!({
        "url": url, "referrer": "https://example.org/downloads", "filename": "report.pdf",
        "mime": "application/pdf", "size": 4096, "incognito": false
    })
}

fn add_urls(id: &str, urls: &[&str]) -> Value {
    json!({ "v": 1, "id": id, "type": "add_urls", "browser": "firefox", "urls": urls, "page": "https://example.org/" })
}

fn offer_media(id: &str, urls: &[&str]) -> Value {
    json!({ "v": 1, "id": id, "type": "offer_media", "browser": "edge", "page": "https://example.org/watch?v=1", "urls": urls })
}

#[test]
fn a_ping_and_a_status_say_whether_the_engine_runs_and_what_its_rules_are() {
    let served = Served::of_a_run();
    let bridge = Bridge::of_the_run(&served);

    let pinged = bridge.run(&ping("p1"));
    assert_eq!(
        *pinged.answer(),
        json!({ "v": 1, "id": "p1", "ok": true, "running": true, "version": env!("CARGO_PKG_VERSION") })
    );
    assert_eq!(pinged.left, 0, "the whole message was read");
    assert!(pinged.errors.is_empty(), "{}", pinged.errors);

    // The status is the rules the user set: open until then.
    let asked = bridge.run(&status("s1"));
    let answer = asked.answer();
    assert_eq!(answer["ok"], true);
    assert_eq!(answer["running"], true);
    assert_eq!(answer["enabled"], true);
    assert_eq!(
        answer["rules"],
        serde_json::to_value(BrowserRules::default()).unwrap()
    );
    served.result(
        method::SETTINGS_SET,
        json!({ "browser": { "enabled": false, "rules": { "file_types": ["zip"], "excluded_sites": ["left.example"] } } }),
    );
    let asked = bridge.run(&status("s2"));
    let answer = asked.answer();
    assert_eq!(answer["enabled"], false);
    assert_eq!(answer["rules"]["file_types"], json!(["zip"]));
    assert_eq!(answer["rules"]["excluded_sites"], json!(["left.example"]));
}

#[test]
fn without_an_engine_every_message_says_the_application_is_not_running_and_nothing_is_logged() {
    let bridge = Bridge::of_no_run();
    let pinged = bridge.run(&ping("p1"));
    assert_eq!(
        *pinged.answer(),
        json!({ "v": 1, "id": "p1", "ok": true, "running": false, "reason": "app_not_running", "message": "no engine is running" })
    );
    let asked = bridge.run(&status("s1"));
    assert_eq!(asked.answer()["running"], false);
    assert_eq!(asked.answer()["reason"], "app_not_running");
    let captured = bridge.run(&capture("c1", "edge", item("http://127.0.0.1:1/report.pdf")));
    assert_eq!(
        *captured.answer(),
        json!({ "v": 1, "id": "c1", "ok": true, "accepted": false, "reason": "app_not_running", "message": "no engine is running" })
    );
    let offered = bridge.run(&add_urls("a1", &["https://example.org/a.zip"]));
    assert_eq!(offered.answer()["accepted"], false);
    assert_eq!(offered.answer()["reason"], "app_not_running");
    // The ordinary case of an application that is not running is no line of the log.
    for outcome in [&pinged, &asked, &captured, &offered] {
        assert!(outcome.errors.is_empty(), "{}", outcome.errors);
    }
    assert!(!bridge.log_file().exists());
}

#[test]
fn a_capture_is_taken_when_the_engine_is_given_the_file_and_left_when_not_and_links_reach_the_window() {
    // The file the browser describes (`item`): 4,096 bytes. And the same address behind a
    // login, which the browser is past and the engine is not.
    let content = Content::new(7401, 4096);
    let file = FileResource::new(content);
    let server = TestServer::start(move |request| match request.path() {
        "/login/report.pdf" => Reply::empty(401).with_header("WWW-Authenticate", "Basic realm=\"files\""),
        _ => file.respond(request),
    });
    let served = Served::of_a_run_that_reaches_the_tests_server();
    let bridge = Bridge::of_the_run(&served);
    let folder = served.with_a_folder_for_downloads();
    let mut events = served.ui.take_events().unwrap();
    served.result(
        method::EVENTS_SUBSCRIBE,
        json!({ "topics": ["downloads", "browser"] }),
    );

    // The capture is taken once the engine's own first request has shown the file, and is put
    // on record with the name the browser determined, the page as its referrer and the browser
    // on its record.
    let address = server.url("/files/report.pdf");
    let captured = bridge.run(&capture("c1", "edge", item(&address)));
    let answer = captured.answer();
    assert_eq!(answer["ok"], true);
    assert_eq!(answer["accepted"], true, "{answer}");
    let id = answer["download_id"].as_u64().unwrap();
    let added = served.event_named(&mut events, "download.added").unwrap();
    assert_eq!(added.data["id"], id);
    assert_eq!(added.data["file_name"], "report.pdf");
    assert_eq!(added.data["folder"], folder);
    assert_eq!(
        added.data["origin"],
        json!({ "kind": "browser", "browser": "edge" })
    );
    let detail = served.result(method::DOWNLOADS_GET, json!({ "id": id }));
    assert_eq!(detail["referrer"], "https://example.org/downloads");

    // The same address again is on record already, and the download is named.
    let again = bridge.run(&capture("c2", "edge", item(&address)));
    assert_eq!(again.answer()["accepted"], false);
    assert_eq!(again.answer()["reason"], "already_on_record");
    assert_eq!(again.answer()["download_id"], id);

    // A download the engine is not given, as the browser was, is left to the browser with the
    // engine's words, and nothing of it stays on record.
    let behind_a_login = bridge.run(&capture("c5", "edge", item(&server.url("/login/report.pdf"))));
    let answer = behind_a_login.answer();
    assert_eq!(answer["ok"], true);
    assert_eq!(answer["accepted"], false, "{answer}");
    assert_eq!(answer["reason"], "address_refused");
    assert_eq!(answer.get("download_id"), None, "{answer}");
    assert!(
        answer["message"]
            .as_str()
            .is_some_and(|message| message.contains("without a word of the user")),
        "{answer}"
    );

    // A private window is left to the browser; and with capture off, everything.
    let mut private = item("http://127.0.0.1:1/private.pdf");
    private["incognito"] = json!(true);
    let left = bridge.run(&capture("c3", "chrome", private));
    assert_eq!(left.answer()["reason"], "private_window");
    served.result(method::SETTINGS_SET, json!({ "browser": { "enabled": false } }));
    let off = bridge.run(&capture("c4", "brave", item("http://127.0.0.1:1/another.pdf")));
    assert_eq!(off.answer()["reason"], "capture_disabled");

    // Links go to the window that follows the browser, as an event; with nobody following,
    // the browser keeps them. Nothing of them is put on record.
    let offered = bridge.run(&add_urls(
        "a1",
        &["https://example.org/a.zip", "https://example.org/b.zip"],
    ));
    assert_eq!(
        *offered.answer(),
        json!({ "v": 1, "id": "a1", "ok": true, "accepted": true })
    );
    let heard = served.event_named(&mut events, "browser.urls_offered").unwrap();
    assert_eq!(
        heard.data,
        json!({ "browser": "firefox", "urls": ["https://example.org/a.zip", "https://example.org/b.zip"], "page": "https://example.org/" })
    );
    // And the media of a page the same way (Phase 8, subphase 8G): the page and the addresses
    // of its media go to the window as one event, without a title (D150), and nothing is put on
    // record.
    let media = bridge.run(&offer_media("m1", &["https://cdn.example.org/film.mp4"]));
    assert_eq!(
        *media.answer(),
        json!({ "v": 1, "id": "m1", "ok": true, "accepted": true })
    );
    let heard = served.event_named(&mut events, "browser.media_offered").unwrap();
    assert_eq!(
        heard.data,
        json!({ "browser": "edge", "page": "https://example.org/watch?v=1", "urls": ["https://cdn.example.org/film.mp4"] })
    );
    served.result(method::EVENTS_UNSUBSCRIBE, json!({ "topics": ["browser"] }));
    let nobody = bridge.run(&add_urls("a2", &["https://example.org/c.zip"]));
    assert_eq!(nobody.answer()["accepted"], false);
    assert_eq!(nobody.answer()["reason"], "no_window");
    let nobody = bridge.run(&offer_media("m2", &[]));
    assert_eq!(nobody.answer()["accepted"], false);
    assert_eq!(nobody.answer()["reason"], "no_window");
    // The one download on record is the capture that was taken; its file is the server's, and
    // the address behind the login was asked once.
    let list = served.result(method::DOWNLOADS_LIST, json!({ "length": 10 }));
    assert_eq!(list["matching"], 1, "{list}");
    assert_eq!(list["rows"][0]["id"], id);
    let login: Vec<_> = server
        .requests()
        .into_iter()
        .filter(|request| request.path() == "/login/report.pdf")
        .collect();
    assert_eq!(login.len(), 1, "{login:#?}");
}

#[test]
fn every_refusal_of_the_bridge_is_answered_before_anything_reaches_an_engine() {
    // No engine serves the run: a message that reached for one would be answered
    // `app_not_running` with `ok: true`, and these are all refused with `ok: false`.
    let bridge = Bridge::of_no_run();

    // Too large: the length alone is read.
    let too_long = u32::try_from(message::MOST_BYTES + 1).unwrap();
    let mut long = too_long.to_ne_bytes().to_vec();
    long.extend_from_slice(br#"{"v":1,"id":"x","type":"ping"}"#);
    let refused = bridge.run_bytes(&long);
    assert_eq!(
        *refused.answer(),
        json!({ "v": 1, "ok": false, "reason": "message_too_large", "message": format!("a message is at most {} bytes, and the length said {too_long}", message::MOST_BYTES) })
    );
    assert_eq!(refused.left, long.len() - 4, "nothing after the length was read");

    // Cut short, and not JSON.
    let cut = bridge.run_bytes(&framed(br#"{"v":1,"id":"x","type":"ping"}"#)[..12]);
    assert_eq!(cut.answer()["reason"], "message_invalid");
    let not_json = bridge.run_bytes(&framed(b"ping"));
    assert_eq!(not_json.answer()["ok"], false);
    assert_eq!(not_json.answer()["reason"], "message_invalid");

    // Each limit of the message, by its reason, with the id echoed where it was one.
    let long_url = format!("https://example.org/{}", "a".repeat(16 * 1024));
    let thousand_and_one: Vec<String> = (0..=1000)
        .map(|index| format!("https://example.org/{index}"))
        .collect();
    let hundred_and_one: Vec<String> = (0..=100)
        .map(|index| format!("https://cdn.example.org/{index}.mp4"))
        .collect();
    for (wrong, reason) in [
        (
            json!({ "v": 1, "id": "x", "type": "ping", "extra": 1 }),
            "message_invalid",
        ),
        (json!({ "v": 2, "id": "x", "type": "ping" }), "message_invalid"),
        (json!({ "v": 1, "id": "x", "type": "open" }), "message_invalid"),
        (
            capture(
                "x",
                "edge",
                json!({ "url": "https://a.example/f", "incognito": false, "cookies": "a=b" }),
            ),
            "message_invalid",
        ),
        (
            capture(
                "x",
                "edge",
                json!({ "url": "https://a.example/f", "incognito": false, "size": "4096" }),
            ),
            "message_invalid",
        ),
        (
            capture(
                "x",
                "lynx",
                json!({ "url": "https://a.example/f", "incognito": false }),
            ),
            "message_invalid",
        ),
        (
            capture(
                "x",
                "edge",
                json!({ "url": "ftp://a.example/f", "incognito": false }),
            ),
            "url_invalid",
        ),
        (
            capture("x", "edge", json!({ "url": long_url, "incognito": false })),
            "url_invalid",
        ),
        (
            capture(
                "x",
                "edge",
                json!({ "url": "https://a.example/f", "filename": "../f", "incognito": false }),
            ),
            "name_invalid",
        ),
        (
            capture(
                "x",
                "edge",
                json!({ "url": "https://a.example/f", "filename": "n".repeat(256), "incognito": false }),
            ),
            "name_invalid",
        ),
        (
            json!({ "v": 1, "id": "x", "type": "add_urls", "browser": "edge", "urls": thousand_and_one }),
            "too_many_urls",
        ),
        (
            json!({ "v": 1, "id": "x", "type": "add_urls", "browser": "edge", "urls": ["javascript:alert(1)"] }),
            "url_invalid",
        ),
        (
            json!({ "v": 1, "id": "x", "type": "add_urls", "browser": "edge", "urls": [] }),
            "message_invalid",
        ),
        // The media of a page (Phase 8, subphase 8G).
        (
            json!({ "v": 1, "id": "x", "type": "offer_media", "browser": "edge", "page": "https://a.example/", "urls": hundred_and_one }),
            "too_many_urls",
        ),
        (
            json!({ "v": 1, "id": "x", "type": "offer_media", "browser": "edge", "page": "about:blank", "urls": [] }),
            "url_invalid",
        ),
        (
            json!({ "v": 1, "id": "x", "type": "offer_media", "browser": "edge", "page": "https://a.example/", "urls": ["blob:https://a.example/3f1c"] }),
            "url_invalid",
        ),
        (
            json!({ "v": 1, "id": "x", "type": "offer_media", "browser": "edge", "page": "https://a.example/", "urls": [], "title": "A film" }),
            "message_invalid",
        ),
        (
            json!({ "v": 1, "id": "x", "type": "offer_media", "browser": "edge", "page": "https://a.example/", "urls": [], "cookies": [] }),
            "message_invalid",
        ),
    ] {
        let refused = bridge.run(&wrong);
        let answer = refused.answer();
        assert_eq!(answer["ok"], false, "{wrong}");
        assert_eq!(answer["reason"], reason, "{wrong}: {answer}");
        assert_eq!(answer["id"], "x", "{wrong}");
        assert!(answer["message"].is_string(), "{answer}");
        assert!(
            !answer["message"].as_str().unwrap().contains("a.example"),
            "{answer}"
        );
    }

    // An input that ends before a message: nothing to answer.
    let nothing = bridge.run_bytes(&[]);
    assert_eq!(nothing.code, EXIT_NOTHING_TO_ANSWER);
    assert_eq!(nothing.answer, None);
    assert!(nothing.errors.contains("nothing to answer"), "{}", nothing.errors);
}

/// An input that says whether it was read at all.
struct Watched<'bytes> {
    bytes: &'bytes [u8],
    read: bool,
}

impl Read for Watched<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        self.read = true;
        self.bytes.read(buffer)
    }
}

#[test]
fn a_caller_the_bridge_was_not_built_for_is_refused_before_anything_is_read() {
    let served = Served::of_a_run();
    let mut bridge = Bridge::of_the_run(&served);
    let message = framed(&serde_json::to_vec(&ping("p1")).unwrap());
    let origin = "chrome-extension://abcdefghijklmnopabcdefghijklmnop/";
    for arguments in [
        vec![],
        vec![origin.to_owned()],
        vec![origin.to_owned(), "--parent-window=1234".to_owned()],
        vec!["somebody-else@example.org".to_owned()],
        vec!["manifest.json".to_owned(), "packetloom@example.org".to_owned()],
    ] {
        bridge.setup.arguments = arguments.clone();
        let mut input = Watched {
            bytes: &message,
            read: false,
        };
        let mut output = Vec::new();
        let mut errors = Vec::new();
        let code = browser_bridge::run(&bridge.setup, &mut input, &mut output, &mut errors);
        assert_eq!(code, EXIT_ANSWERED);
        let answer = unframed(&output).unwrap();
        assert_eq!(answer["ok"], false, "{arguments:?}");
        assert_eq!(answer["reason"], caller::REFUSED, "{arguments:?}");
        assert_eq!(
            answer.get("id"),
            None,
            "nothing of the message was read: no id to echo"
        );
        assert!(!input.read, "{arguments:?}: the input was read");
        let errors = String::from_utf8(errors).unwrap();
        assert!(errors.contains("not built for"), "{errors}");
    }
    // Firefox names the add-on after the manifest, and the id alone is enough; a Chromium
    // browser names the origin of the extension's key, with the window's number behind it.
    for arguments in [
        vec![
            "/somewhere/native-messaging-hosts/in.moneygoyal.packetloom.json".to_owned(),
            caller::EXTENSION_ID_FIREFOX.to_owned(),
        ],
        vec![caller::EXTENSION_ID_FIREFOX.to_owned()],
        vec![brand::EXTENSION_ORIGIN_CHROMIUM.to_owned()],
        vec![
            brand::EXTENSION_ORIGIN_CHROMIUM.to_owned(),
            "--parent-window=1234".to_owned(),
        ],
    ] {
        bridge.setup.arguments = arguments;
        assert_eq!(bridge.run(&ping("p2")).answer()["running"], true);
    }
}

/// Answers the handshake at the browser's door of `names` as the engine would, reads the one
/// request that follows, and hands it to the test; then answers nothing, so that the bridge
/// gives up. The frames are read as the engine reads them.
fn a_silent_engine(names: EndpointNames) -> (oneshot::Receiver<RequestEnvelope>, JoinHandle<()>) {
    let (send_request, request) = oneshot::channel();
    let (bound, is_bound) = mpsc::channel();
    let serving = std::thread::spawn(move || {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async move {
            let mut browser = Listener::bind(&names.browser).unwrap();
            bound.send(()).unwrap();
            let connection = browser.accept().await.unwrap();
            let hello: RequestEnvelope =
                serde_json::from_slice(&connection.read_frame().await.unwrap().unwrap()).unwrap();
            assert_eq!(hello.method, method::ENGINE_HELLO);
            assert_eq!(hello.params["client"]["role"], "browser");
            let answered = ResponseEnvelope::success_with(
                hello.id,
                &HelloResult {
                    protocol: PROTOCOL_VERSION,
                    engine_version: "0.0.0".to_owned(),
                    role: Role::Browser,
                    capabilities: vec![Capability::Browser],
                },
            );
            connection
                .write_frame(&serde_json::to_vec(&answered).unwrap())
                .await
                .unwrap();
            let request: RequestEnvelope =
                serde_json::from_slice(&connection.read_frame().await.unwrap().unwrap()).unwrap();
            let _ = send_request.send(request);
            // Nothing more: the bridge is left waiting until the connection ends with the
            // bridge's own end of it.
            let _ = connection.read_frame().await;
        });
    });
    is_bound.recv_timeout(Duration::from_secs(10)).unwrap();
    (request, serving)
}

#[test]
fn the_request_holds_the_validated_fields_and_nothing_else_and_a_silent_engine_is_given_up_on() {
    let folder = test_support::scratch_dir();
    let names = endpoint_names(brand::IDENTIFIER, Some(&run_suffix(folder.path()))).unwrap();
    let (request, serving) = a_silent_engine(names);
    let mut bridge = Bridge::bare(brand::IDENTIFIER);
    std::fs::write(
        bridge.program_folder().join(run_file::file_name()),
        run_suffix(folder.path()),
    )
    .unwrap();
    bridge.setup.patience = Duration::from_millis(400);

    let started = std::time::Instant::now();
    let outcome = bridge.run(&capture(
        "c9",
        "firefox",
        json!({
            "url": "https://example.org/file.zip", "final_url": "https://cdn.example.org/f/abc",
            "referrer": "https://example.org/downloads", "filename": "file.zip",
            "mime": "application/zip", "size": 73400320, "incognito": false
        }),
    ));
    let waited = started.elapsed();
    assert_eq!(
        *outcome.answer(),
        json!({ "v": 1, "id": "c9", "ok": true, "accepted": false, "reason": "no_answer", "message": "the engine did not answer in time" })
    );
    assert!(
        waited >= Duration::from_millis(400) && waited < Duration::from_secs(4),
        "{waited:?}"
    );
    // A silent engine is worth a line of the log: the standard error, in a test run.
    assert!(outcome.errors.contains("no_answer"), "{}", outcome.errors);

    // The request the engine saw: the words of the protocol, and of the message nothing but
    // the validated fields, in the shape of the protocol's own types.
    let request = request.blocking_recv().unwrap();
    assert_eq!(request.v, PROTOCOL_VERSION);
    assert_eq!(request.method, method::BRIDGE_CAPTURE);
    assert_eq!(
        request.params,
        json!({
            "browser": "firefox",
            "item": {
                "url": "https://example.org/file.zip", "final_url": "https://cdn.example.org/f/abc",
                "referrer": "https://example.org/downloads", "filename": "file.zip",
                "mime": "application/zip", "size": 73400320, "incognito": false
            }
        })
    );
    serving.join().unwrap();
}

#[test]
fn the_file_of_a_test_run_is_ignored_beside_the_shell_and_refused_when_it_is_no_suffix() {
    // An installed bridge: the shell's program beside it, and the engine at the user's doors
    // (of the test's identifier, so that the user's own are never touched). A file of a run
    // put beside it redirects nothing: the bridge reaches the user's engine, and says in its
    // log that the file was ignored.
    let identifier = format!(
        "{}.test-{}",
        brand::IDENTIFIER,
        run_suffix(Path::new("the installed form"))
    );
    let served = Served::of_a_user(&identifier);
    let installed = Bridge::bare(&identifier);
    std::fs::write(
        installed.program_folder().join(run_file::shell_program()),
        b"the shell",
    )
    .unwrap();
    std::fs::write(
        installed.program_folder().join(run_file::file_name()),
        "0123456789ab",
    )
    .unwrap();
    let pinged = installed.run(&ping("p1"));
    assert_eq!(pinged.answer()["running"], true, "{:?}", pinged.answer);
    assert!(
        pinged.errors.is_empty(),
        "the installed bridge logs to its file: {}",
        pinged.errors
    );
    let log = std::fs::read_to_string(installed.log_file()).unwrap();
    assert!(log.contains("ignored"), "{log}");
    assert!(log.contains(&run_file::shell_program()), "{log}");
    assert!(!log.contains("0123456789ab"), "{log}");
    drop(served);

    // Without the shell beside it, a file that holds anything but a suffix is refused, and no
    // door is opened: not the user's, not any.
    let wrong = Bridge::bare(&identifier);
    std::fs::write(
        wrong.program_folder().join(run_file::file_name()),
        "\\\\.\\pipe\\somebody-else",
    )
    .unwrap();
    let refused = wrong.run(&ping("p2"));
    assert_eq!(
        *refused.answer(),
        json!({ "v": 1, "id": "p2", "ok": false, "reason": run_file::INVALID, "message": "the file of a test run beside the program is no suffix of a run" })
    );
    assert!(refused.errors.contains("refused"), "{}", refused.errors);
    assert!(!refused.errors.contains("somebody-else"), "{}", refused.errors);
    assert!(
        !wrong.log_file().exists(),
        "a test run logs to the standard error"
    );

    // And a test run's bridge reaches its run's doors: every other test here.
}
