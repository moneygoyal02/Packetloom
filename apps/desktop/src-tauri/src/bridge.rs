//! The bridge between the interface and the engine.
//!
//! The interface has exactly two ways to reach the engine: a request that is answered with a
//! response, and a stream on which the engine's events arrive. Both carry the envelopes of
//! `ipc-protocol` unchanged. Since Phase 7 the engine is a process of its own, and behind the
//! bridge every session is a connection to its endpoint (`crate::engine`); the page cannot
//! tell, and nothing of what it sends or receives changed with the way.
//!
//! Each window has its own session with the engine. A session ends when its window is closed or its
//! page is loaded again, so a reloaded page starts from a clean handshake and holds no
//! subscription that the previous page made. A session whose connection ended under the page,
//! because the engine went, is replaced by a new one at the page's next request: the page then
//! has to shake hands again, which it is told by the engine's answer. A session on which the
//! engine refused the handshake ends at once, so that no connection is held open to an engine
//! the page cannot use.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use ipc_protocol::{
    ErrorBody, ErrorCode, EventEnvelope, RequestEnvelope, ResponseEnvelope, ShutdownMode, method,
};
use serde_json::{Value, json};
use service_host::EngineClient;
use service_host::endpoint::RemoteClient;

use crate::diagnostics::Deliveries;
use crate::engine::EngineLink;
use crate::shell::{ask, handshake};

/// Receives one event for the interface. Returns `false` when it could not be delivered.
pub type EventSink = Box<dyn Fn(EventEnvelope) -> bool + Send + Sync>;

struct Session {
    client: RemoteClient,
    /// Where this session's events go. Shared with the task that reads them from the engine.
    sink: Arc<Mutex<Option<EventSink>>>,
}

pub struct Bridge {
    /// `None` when this run has no folders, and so no engine.
    link: Option<Arc<EngineLink>>,
    sessions: Mutex<HashMap<String, Arc<Session>>>,
    /// The count of what is handed to the windows, in a run that was asked for it.
    deliveries: Arc<Deliveries>,
    /// Whether the quit leaves the engine at work (docs/roadmap.md, D117): the user said so,
    /// with the setting `engine.background` on.
    keep_the_engine: AtomicBool,
}

impl Bridge {
    /// `deliveries` is told of every event that is handed to a window, or cannot be handed over.
    /// It counts them in a run that was asked to, and in every other run it does nothing.
    pub fn new(link: Option<EngineLink>, deliveries: Arc<Deliveries>) -> Self {
        Self {
            link: link.map(Arc::new),
            sessions: Mutex::new(HashMap::new()),
            deliveries,
            keep_the_engine: AtomicBool::new(false),
        }
    }

    /// The link to the engine, where this run has one.
    pub fn link(&self) -> Option<&Arc<EngineLink>> {
        self.link.as_ref()
    }

    /// Whether the engine answered the last time it was reached for.
    pub fn engine_is_running(&self) -> bool {
        self.link.as_ref().is_some_and(|link| link.is_reachable())
    }

    /// Opens a session for the shell's own use: a connection to the engine's endpoint, with the
    /// engine started first where nothing serves there (`crate::engine`).
    pub async fn connect(&self) -> Option<RemoteClient> {
        self.link.as_ref()?.session().await
    }

    /// Carries one request envelope from a window to the engine and returns the response envelope.
    ///
    /// Every request is answered. If the engine is not running, or the request is not an envelope,
    /// the answer is an error response that says so.
    pub async fn request(&self, window: &str, request: Value) -> Value {
        // Echo the caller's id even when the rest of the request cannot be read.
        let id = request.get("id").and_then(Value::as_u64).unwrap_or(0);
        let response = match serde_json::from_value::<RequestEnvelope>(request) {
            Err(error) => ResponseEnvelope::failure(
                id,
                ErrorBody::bad_request(format!("the request is not a valid envelope: {error}")),
            ),
            Ok(envelope) => match self.session(window).await {
                Some(session) => {
                    let is_hello = envelope.method == method::ENGINE_HELLO;
                    let response = session.client.request(envelope).await;
                    // A handshake the engine refused leaves a session that can ask for nothing:
                    // it is ended at once, so that no connection is held open to an engine the
                    // page cannot use (one of another protocol is left to end by itself when it
                    // has nothing to do; docs/roadmap.md, D117 and D123). The page's next
                    // request opens a new session and shakes hands again.
                    if is_hello && !response.ok {
                        self.end_session(window);
                    }
                    // An answer that the engine is not running came over a session the engine
                    // ended under the window: the reader of its connection may not have seen
                    // the end yet when the request was sent, so that the session passed for
                    // one that is there (the seventy-eighth run of the workflow saw that
                    // moment on Linux). The link is told here, so that `engine_is_running`
                    // says what the window was just told, and the session ends, so that the
                    // next request opens a new one.
                    if !response.ok
                        && response
                            .error
                            .as_ref()
                            .is_some_and(|error| error.code == ErrorCode::EngineUnavailable)
                    {
                        if let Some(link) = &self.link {
                            link.lost();
                        }
                        self.end_session(window);
                    }
                    response
                }
                None => {
                    // A session the engine ended, which was found to be gone, stays in the
                    // map until it is replaced; where no new one could be opened it is ended
                    // here, so that a window's session is either one that is there or none.
                    self.end_session(window);
                    ResponseEnvelope::failure(envelope.id, ErrorBody::engine_unavailable())
                }
            },
        };
        encode(&response)
    }

    /// Starts sending the engine's events for a window to `sink`, replacing any earlier sink of the
    /// same session. Returns `false` when the engine cannot be reached.
    pub async fn subscribe(&self, window: &str, sink: EventSink) -> bool {
        let Some(session) = self.session(window).await else {
            return false;
        };
        *lock(&session.sink) = Some(sink);
        self.deliveries.subscribed();

        // The first subscription of a session starts the task that forwards its events. The task
        // holds the event stream and the sink, but not the session: when the session ends, the
        // engine closes the stream and the task finishes.
        if let Some(mut events) = session.client.take_events() {
            let sink = Arc::clone(&session.sink);
            let deliveries = Arc::clone(&self.deliveries);
            tauri::async_runtime::spawn(async move {
                while let Some(event) = events.recv().await {
                    // The event goes to the window whole. Its name is kept beside it, for the
                    // count of a run that counts what was handed over, and for the log where
                    // it could not be: a word of the protocol, which says nothing of a download.
                    let name = event.event.clone();
                    let delivered = lock(&sink).as_ref().is_some_and(|deliver| deliver(event));
                    deliveries.count(&name, delivered);
                    if !delivered {
                        // Said in the log, and not only in a counted run: a page that misses the
                        // word of a change shows it out of date until it reads again
                        // (docs/roadmap.md, D96).
                        tracing::warn!(event = %name, "an engine event could not be delivered to the interface");
                    }
                }
            });
        }
        true
    }

    /// Ends a window's session. Its next request starts a new one, which has to shake hands again.
    /// Returns whether the window had a session to end.
    pub fn end_session(&self, window: &str) -> bool {
        lock(&self.sessions).remove(window).is_some()
    }

    /// Says that the quit is to leave the engine at work: the user chose so, with the setting
    /// `engine.background` on (D117).
    pub fn keep_the_engine(&self) {
        self.keep_the_engine.store(true, Ordering::SeqCst);
    }

    /// Whether the quit leaves the engine at work.
    pub fn keeps_the_engine(&self) -> bool {
        self.keep_the_engine.load(Ordering::SeqCst)
    }

    /// Ends the sessions of the windows and, unless the quit leaves the engine at work, asks
    /// the engine to shut down in order and waits until it has: every download at work is
    /// ended in order and queued again, the records are brought up to date and the database is
    /// closed, as `engine.shutdown` with `pause_all` does it. An engine that is not running is
    /// asked nothing. First of all, the link is told that the program quits: from here on no
    /// session that is asked for, by a window's last request or by the tray woken by the
    /// engine's last events, starts an engine, so that the one asked to shut down is not
    /// replaced by one that outlives the program (the ninetieth run of the workflow).
    ///
    /// This blocks, so it is called from the main thread when the program exits, never from a task.
    pub fn shut_down(&self) {
        lock(&self.sessions).clear();
        let Some(link) = &self.link else {
            return;
        };
        link.shutting_down();
        if self.keeps_the_engine() {
            tracing::info!("the program quits and leaves the engine at work");
            return;
        }
        if !link.is_reachable() {
            return;
        }
        let asked = tauri::async_runtime::block_on(async {
            let client = link.session().await?;
            handshake(&client).await?;
            ask(
                &client,
                2,
                method::ENGINE_SHUTDOWN,
                &json!({ "mode": ShutdownMode::PauseAll }),
            )
            .await
        });
        if asked.is_some() {
            tracing::info!(
                process = link.started_process(),
                "the engine was asked to shut down, and the program waits for it"
            );
            let _ended_in_time = link.wait_for_the_end();
        }
    }

    /// Asks the engine to shut down in order without waiting for it, for the tray's "Stop
    /// engine" (D117): the user ends its work now, and whatever needs the engine next starts
    /// it again. `false` where the engine could not be asked.
    pub async fn stop_the_engine(&self) -> bool {
        let Some(link) = &self.link else {
            return false;
        };
        let Some(client) = link.session().await else {
            return false;
        };
        if handshake(&client).await.is_none() {
            return false;
        }
        link.stopped_by_the_user();
        ask(
            &client,
            2,
            method::ENGINE_SHUTDOWN,
            &json!({ "mode": ShutdownMode::PauseAll }),
        )
        .await
        .is_some()
    }

    /// The session of a window, opened on first use, and opened anew when the one it had ended
    /// under it.
    async fn session(&self, window: &str) -> Option<Arc<Session>> {
        if let Some(session) = lock(&self.sessions).get(window)
            && !session.client.is_gone()
        {
            return Some(Arc::clone(session));
        }
        let client = self.connect().await?;
        let session = Arc::new(Session {
            client,
            sink: Arc::new(Mutex::new(None)),
        });
        let mut sessions = lock(&self.sessions);
        // Two requests of a page that came at once each opened a session: the second to be
        // put in place is the page's, and the first ends with its client.
        sessions.insert(window.to_owned(), Arc::clone(&session));
        Some(session)
    }
}

fn encode(response: &ResponseEnvelope) -> Value {
    serde_json::to_value(response).unwrap_or_else(|_| {
        // A response envelope is plain data and always encodes. If that ever stopped being true,
        // the caller would still get an answer it can read.
        serde_json::json!({
            "v": response.v,
            "id": response.id,
            "ok": false,
            "error": { "code": "internal", "message": "the response could not be encoded", "retryable": false },
        })
    })
}

/// What a launch that found no program running made of an engine at the endpoint.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EngineEnd {
    /// Nothing answered at the endpoint: no engine was left at work.
    NothingServed,
    /// The engine was asked to shut down in order and ended.
    Ended,
    /// The engine was asked and had not ended within the grace it gives its downloads.
    StillThere,
}

/// Ends an engine left at work at the endpoint of `link` (D117: a quit that kept it
/// downloading), for `--quit --now` with no program running (Phase 12, subphase 12D): asked to
/// shut down in order, every download at work paused and queued again, and waited for. The link
/// starts nothing, whatever it finds.
///
/// This blocks, as the quit of a running program does; it is called from the thread that
/// starts the program, before anything else is set up.
pub fn end_an_engine_left_at_work(link: &EngineLink) -> EngineEnd {
    link.shutting_down();
    let asked = tauri::async_runtime::block_on(async {
        let client = link.session().await?;
        handshake(&client).await?;
        ask(
            &client,
            2,
            method::ENGINE_SHUTDOWN,
            &json!({ "mode": ShutdownMode::PauseAll }),
        )
        .await
    });
    match asked {
        None => EngineEnd::NothingServed,
        Some(_) => {
            if link.wait_for_the_end() {
                EngineEnd::Ended
            } else {
                EngineEnd::StillThere
            }
        }
    }
}

/// Locks a mutex whose data stays valid even if another thread panicked while holding it.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::sync::mpsc;
    use std::time::Duration;

    use ipc_protocol::{PROTOCOL_VERSION, event, method};
    use serde_json::json;

    use super::*;
    use crate::diagnostics::Clock;
    use crate::engine::testing::TestEngine;

    /// A bridge as an ordinary run has it: nothing is counted of what it hands over.
    fn plain_bridge(link: Option<EngineLink>) -> Bridge {
        Bridge::new(link, Arc::new(Deliveries::new(Clock::start(), None)))
    }

    /// An engine of the test's own, served at doors of its own, and a bridge that reaches it.
    fn bridge_with_an_engine(folder: &Path) -> (TestEngine, Bridge) {
        let engine = TestEngine::start(folder);
        let bridge = plain_bridge(Some(engine.link()));
        (engine, bridge)
    }

    fn call(bridge: &Bridge, window: &str, id: u64, method_name: &str, params: Value) -> Value {
        let mut request = json!({ "v": PROTOCOL_VERSION, "id": id, "method": method_name });
        if !params.is_null() {
            request["params"] = params;
        }
        tauri::async_runtime::block_on(bridge.request(window, request))
    }

    fn hello(bridge: &Bridge, window: &str) -> Value {
        let params = json!({ "protocols": [1], "client": { "role": "ui", "name": "test", "version": "0" } });
        call(bridge, window, 1, method::ENGINE_HELLO, params)
    }

    fn code_of(response: &Value) -> ErrorCode {
        assert_eq!(response["ok"], false, "{response}");
        serde_json::from_value(response["error"]["code"].clone()).unwrap()
    }

    /// Subscribes a window and returns the receiving end of its events.
    fn events_of(bridge: &Bridge, window: &str) -> mpsc::Receiver<EventEnvelope> {
        let (sender, receiver) = mpsc::channel();
        let subscribed = tauri::async_runtime::block_on(
            bridge.subscribe(window, Box::new(move |event| sender.send(event).is_ok())),
        );
        assert!(subscribed);
        let subscribed = call(
            bridge,
            window,
            2,
            method::EVENTS_SUBSCRIBE,
            json!({ "topics": ["settings"] }),
        );
        assert_eq!(subscribed["ok"], true, "{subscribed}");
        receiver
    }

    #[test]
    fn requests_reach_the_engine_and_answers_come_back_unchanged() {
        let folder = test_support::scratch_dir();
        let (_engine, bridge) = bridge_with_an_engine(folder.path());

        let greeting = hello(&bridge, "main");
        assert_eq!(greeting["ok"], true, "{greeting}");
        assert_eq!(greeting["id"], 1);
        assert_eq!(greeting["result"]["protocol"], 1);
        assert!(bridge.engine_is_running());

        let changed = call(
            &bridge,
            "main",
            7,
            method::SETTINGS_SET,
            json!({ "general": { "theme": "dark" } }),
        );
        assert_eq!(changed["id"], 7);
        assert_eq!(changed["result"]["general"]["theme"], "dark");

        let read = call(&bridge, "main", 8, method::SETTINGS_GET, Value::Null);
        assert_eq!(
            read["result"]["general"],
            json!({ "theme": "dark", "close_button": "tray" })
        );
        bridge.shut_down();
        assert!(!bridge.engine_is_running());
    }

    #[test]
    fn without_an_engine_every_request_is_answered_with_engine_unavailable() {
        let bridge = plain_bridge(None);
        assert!(bridge.link().is_none());
        assert!(!bridge.engine_is_running());

        let response = hello(&bridge, "main");
        assert_eq!(code_of(&response), ErrorCode::EngineUnavailable);
        assert_eq!(response["id"], 1);
        assert_eq!(response["error"]["retryable"], true);
        let subscribed = tauri::async_runtime::block_on(bridge.subscribe("main", Box::new(|_| true)));
        assert!(!subscribed);
        assert!(tauri::async_runtime::block_on(bridge.connect()).is_none());
        // A quit with no engine asks nothing and waits for nothing.
        bridge.shut_down();
    }

    #[test]
    fn with_an_engine_that_is_gone_every_request_is_answered_with_engine_unavailable() {
        let folder = test_support::scratch_dir();
        let (mut engine, bridge) = bridge_with_an_engine(folder.path());
        assert_eq!(hello(&bridge, "main")["ok"], true);
        engine.end();

        // The session the window had ended with the engine; a new one cannot be opened, since
        // this bridge may start nothing. Whether the session's own reader had seen the end
        // before the request was sent, or the request went out on the dead session and was
        // answered by the client itself, the window is told the same, the link is told that
        // the engine is gone, and the session is ended by the bridge (the seventy-eighth run
        // of the workflow found the second ordering on Linux).
        let response = call(&bridge, "main", 2, method::SETTINGS_GET, Value::Null);
        assert_eq!(code_of(&response), ErrorCode::EngineUnavailable);
        assert_eq!(response["id"], 2);
        assert!(!bridge.engine_is_running());
        assert!(!bridge.end_session("main"), "the bridge ended the session itself");
        let again = call(&bridge, "main", 3, method::SETTINGS_GET, Value::Null);
        assert_eq!(code_of(&again), ErrorCode::EngineUnavailable);
        assert!(!bridge.engine_is_running());
        bridge.shut_down();
    }

    #[test]
    fn a_request_that_is_not_an_envelope_is_refused_with_its_id() {
        let folder = test_support::scratch_dir();
        let (_engine, bridge) = bridge_with_an_engine(folder.path());

        let run = |request: Value| tauri::async_runtime::block_on(bridge.request("main", request));
        let unknown_field = run(json!({ "v": 1, "id": 5, "method": "engine.info", "extra": true }));
        assert_eq!(code_of(&unknown_field), ErrorCode::BadRequest);
        assert_eq!(unknown_field["id"], 5);

        let not_an_object = run(json!("engine.info"));
        assert_eq!(code_of(&not_an_object), ErrorCode::BadRequest);
        assert_eq!(not_an_object["id"], 0);
        bridge.shut_down();
    }

    #[test]
    fn each_window_has_its_own_session() {
        let folder = test_support::scratch_dir();
        let (_engine, bridge) = bridge_with_an_engine(folder.path());

        assert_eq!(hello(&bridge, "main")["ok"], true);
        // Another window has not shaken hands, whatever the first one did.
        let other = call(&bridge, "other", 3, method::SETTINGS_GET, Value::Null);
        assert_eq!(code_of(&other), ErrorCode::HandshakeRequired);
        bridge.shut_down();
    }

    #[test]
    fn a_reloaded_page_starts_from_a_clean_handshake() {
        let folder = test_support::scratch_dir();
        let (_engine, bridge) = bridge_with_an_engine(folder.path());
        assert_eq!(hello(&bridge, "main")["ok"], true);
        assert_eq!(
            call(&bridge, "main", 2, method::SETTINGS_GET, Value::Null)["ok"],
            true
        );

        // The session that ends is said to have been there, and a window without one has none
        // to end: the shell writes into its log when a page was loaded over another one.
        assert!(bridge.end_session("main"));
        assert!(!bridge.end_session("main"));
        assert!(!bridge.end_session("a window that never asked for anything"));

        let before_handshake = call(&bridge, "main", 3, method::SETTINGS_GET, Value::Null);
        assert_eq!(code_of(&before_handshake), ErrorCode::HandshakeRequired);
        assert_eq!(hello(&bridge, "main")["ok"], true);
        bridge.shut_down();
    }

    #[test]
    fn a_handshake_the_engine_refused_leaves_the_window_without_a_session() {
        let folder = test_support::scratch_dir();
        let (_engine, bridge) = bridge_with_an_engine(folder.path());

        // A page that asks for a protocol the engine does not serve is refused, as a page of
        // this program is by an engine of another protocol (D117, D123): the session it was
        // refused on is not kept, so that the window holds no connection to that engine.
        let of_another_protocol =
            json!({ "protocols": [999], "client": { "role": "ui", "name": "test", "version": "0" } });
        let refused = call(&bridge, "main", 1, method::ENGINE_HELLO, of_another_protocol);
        assert_eq!(code_of(&refused), ErrorCode::ProtocolUnsupported);
        assert!(!bridge.end_session("main"));

        // The next request opens a new session, which has to shake hands again, and can.
        let before_handshake = call(&bridge, "main", 2, method::SETTINGS_GET, Value::Null);
        assert_eq!(code_of(&before_handshake), ErrorCode::HandshakeRequired);
        assert_eq!(hello(&bridge, "main")["ok"], true);
        assert!(bridge.end_session("main"));
        bridge.shut_down();
    }

    #[test]
    fn events_reach_the_window_that_subscribed_and_stop_when_its_session_ends() {
        let folder = test_support::scratch_dir();
        let (_engine, bridge) = bridge_with_an_engine(folder.path());
        assert_eq!(hello(&bridge, "main")["ok"], true);
        assert_eq!(hello(&bridge, "other")["ok"], true);
        let events = events_of(&bridge, "main");

        // A change made by another window is announced to the subscriber.
        let patch = json!({ "general": { "close_button": "quit" } });
        assert_eq!(call(&bridge, "other", 9, method::SETTINGS_SET, patch)["ok"], true);
        let announced = events.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(announced.event, event::SETTINGS_CHANGED);
        assert_eq!(announced.data["general"]["close_button"], "quit");

        // After the session ends, the engine closes its stream and nothing more arrives.
        assert!(bridge.end_session("main"));
        let patch = json!({ "general": { "close_button": "tray" } });
        assert_eq!(
            call(&bridge, "other", 10, method::SETTINGS_SET, patch)["ok"],
            true
        );
        assert!(events.recv_timeout(Duration::from_millis(300)).is_err());
        bridge.shut_down();
    }

    /// Writes the delivery report again and again until it says what is waited for, and
    /// returns it. The task that hands events over runs beside the test.
    fn delivery_report_once(
        deliveries: &Deliveries,
        path: &Path,
        waited_for: impl Fn(&Value) -> bool,
    ) -> Value {
        let patience = std::time::Instant::now();
        loop {
            deliveries.write();
            let report: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
            if waited_for(&report) {
                return report;
            }
            assert!(
                patience.elapsed() < Duration::from_secs(5),
                "the delivery report never said what was waited for: {report}"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn a_run_that_counts_is_told_what_was_handed_to_a_window_and_what_could_not_be() {
        let folder = test_support::scratch_dir();
        let path = folder.path().join("delivery.json");
        let deliveries = Arc::new(Deliveries::new(Clock::start(), Some(path.clone())));
        let engine = TestEngine::start(folder.path());
        let bridge = Bridge::new(Some(engine.link()), Arc::clone(&deliveries));
        assert_eq!(hello(&bridge, "main")["ok"], true);
        assert_eq!(hello(&bridge, "other")["ok"], true);
        let events = events_of(&bridge, "main");

        // An event that reaches the window is counted as handed over, under its name.
        let patch = json!({ "general": { "close_button": "quit" } });
        assert_eq!(call(&bridge, "other", 9, method::SETTINGS_SET, patch)["ok"], true);
        let announced = events.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(announced.event, event::SETTINGS_CHANGED);
        let report = delivery_report_once(&deliveries, &path, |report| report["events"][0]["delivered"] == 1);
        assert_eq!(
            report["events"],
            json!([{ "event": "settings.changed", "delivered": 1, "not_delivered": 0 }])
        );
        assert_eq!(report["subscriptions"], 1);
        assert_eq!(report["seconds"].as_array().unwrap().len(), 1);

        // The page is loaded again and asks once more; this time the window takes nothing.
        assert!(tauri::async_runtime::block_on(
            bridge.subscribe("main", Box::new(|_| false))
        ));
        let patch = json!({ "general": { "close_button": "tray" } });
        assert_eq!(
            call(&bridge, "other", 10, method::SETTINGS_SET, patch)["ok"],
            true
        );
        let report = delivery_report_once(&deliveries, &path, |report| {
            report["events"][0]["not_delivered"] == 1
        });
        assert_eq!(
            report["events"],
            json!([{ "event": "settings.changed", "delivered": 1, "not_delivered": 1 }])
        );
        assert_eq!(report["subscriptions"], 2);
        // What could not be handed over is in no second.
        assert_eq!(report["seconds"].as_array().unwrap().len(), 1);
        bridge.shut_down();
        drop(engine);
    }

    #[test]
    fn a_page_that_cannot_subscribe_is_not_counted_as_one_that_did() {
        let folder = test_support::scratch_dir();
        let path = folder.path().join("delivery.json");
        let deliveries = Arc::new(Deliveries::new(Clock::start(), Some(path.clone())));
        let bridge = Bridge::new(None, Arc::clone(&deliveries));

        assert!(!tauri::async_runtime::block_on(
            bridge.subscribe("main", Box::new(|_| true))
        ));

        deliveries.write();
        let report: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(report["subscriptions"], 0);
        assert_eq!(report["events"], json!([]));
    }

    #[test]
    fn after_shutdown_requests_are_answered_instead_of_hanging() {
        let folder = test_support::scratch_dir();
        let (_engine, bridge) = bridge_with_an_engine(folder.path());
        assert_eq!(hello(&bridge, "main")["ok"], true);

        bridge.shut_down();

        assert!(!bridge.engine_is_running());
        assert_eq!(code_of(&hello(&bridge, "main")), ErrorCode::EngineUnavailable);
    }

    /// The ninetieth run of the workflow: the tray, woken by the last events of the engine's
    /// shutdown, reached for the engine, found its endpoint gone, and started a second engine,
    /// which the quit then waited for in vain and left behind. Once the quit has begun, a
    /// session that is asked for starts nothing, whoever asks.
    #[test]
    fn once_the_quit_has_begun_nothing_starts_the_engine_again() {
        let folder = test_support::scratch_dir();
        let mut engine = TestEngine::start(folder.path());
        // A link that may start the engine, as the shell's own is, reaching the engine of
        // the test, which is there already.
        let bridge = plain_bridge(Some(EngineLink::new(engine.names.clone(), None, true)));
        assert_eq!(hello(&bridge, "main")["ok"], true);
        let link = Arc::clone(bridge.link().unwrap());
        assert!(!link.is_shutting_down());
        assert_eq!(link.starts(), 0);

        bridge.shut_down();

        // The engine was asked to shut down and is gone. Whoever reaches for it now, as the
        // tray and a window's last request do, is told that it cannot be reached, at once:
        // no engine is started in its place.
        assert!(link.is_shutting_down());
        assert!(!link.is_reachable());
        let began = std::time::Instant::now();
        assert!(tauri::async_runtime::block_on(bridge.connect()).is_none());
        assert!(began.elapsed() < Duration::from_secs(1), "{:?}", began.elapsed());
        assert_eq!(link.starts(), 0);
        assert!(link.started_process().is_none());
        assert_eq!(code_of(&hello(&bridge, "main")), ErrorCode::EngineUnavailable);
        assert_eq!(link.starts(), 0);
        engine.end();
    }

    #[test]
    fn the_quit_ends_the_engine_unless_it_is_to_keep_downloading() {
        let folder = test_support::scratch_dir();
        let (mut engine, bridge) = bridge_with_an_engine(folder.path());
        assert_eq!(hello(&bridge, "main")["ok"], true);
        bridge.keep_the_engine();
        assert!(bridge.keeps_the_engine());
        bridge.shut_down();
        // The engine is still there for another client.
        let link = engine.link();
        tauri::async_runtime::block_on(async {
            assert!(link.session().await.is_some());
        });
        engine.end();
    }

    /// `--quit --now` with no program running (Phase 12, subphase 12D): an engine left at work
    /// at the endpoint is asked to shut down in order and waited for; nothing is started.
    #[test]
    fn a_launch_that_finds_no_program_ends_an_engine_left_at_work_and_starts_none() {
        let folder = test_support::scratch_dir();
        let mut engine = TestEngine::start(folder.path());
        let link = engine.link();
        let began = std::time::Instant::now();
        assert_eq!(end_an_engine_left_at_work(&link), EngineEnd::Ended);
        assert!(began.elapsed() < Duration::from_secs(30), "{:?}", began.elapsed());
        assert!(link.is_shutting_down());
        assert!(!link.is_reachable());
        // Gone: nothing serves the doors any more, and the link starts nothing.
        tauri::async_runtime::block_on(async {
            assert!(link.session().await.is_none());
        });
        assert_eq!(link.starts(), 0);
        engine.end();

        // With nothing at the endpoint, there is nothing to end, and it says so at once.
        let names = crate::engine::EngineLink::new(engine.names.clone(), None, false);
        let began = std::time::Instant::now();
        assert_eq!(end_an_engine_left_at_work(&names), EngineEnd::NothingServed);
        assert!(began.elapsed() < Duration::from_secs(5), "{:?}", began.elapsed());
    }
}
