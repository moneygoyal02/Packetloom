//! The endpoint of the engine process: the two doors served, with a session of the router for
//! every connection (Phase 7, subphase 7B; docs/phase-7-plan.md, sections 4.2 and 4.3;
//! docs/api.md, sections 1.2 and 1.5; docs/roadmap.md, D116 and D117).
//!
//! The doors themselves are `platform_services::endpoint`'s: the named pipes of Windows and
//! the Unix sockets of Linux and macOS, which belong to the user who runs the engine and to
//! nobody else, with the check of the process at the other end. What is served through them
//! is the protocol, in frames of four bytes of length and a JSON envelope each.
//!
//! - **The main door** is for the shell and the command-line client. A session there asks
//!   for its role in the handshake, `ui` or `cli`, and is refused `browser`.
//! - **The browser's door** gives the role `browser` and no other, by the way in (D75): the
//!   bridge that the browser starts connects there, and could not ask for more by asking.
//!   The door has a rate, [`BROWSER_BURST`] messages at once and [`BROWSER_PER_MINUTE`]
//!   sustained (docs/api.md, section 2.3), held across every connection of the door together
//!   and not per session, since the bridge exits after one message and would pass a count of
//!   its own by being started again (the owner's addition of 2026-12-19). A message beyond
//!   the rate is answered with `bad_request` and its connection is closed.
//! - **A session** is served as `serve` of the lines serves its one client
//!   ([`crate::lines`]): at most [`MAX_IN_FLIGHT`] requests wait for their answers at once,
//!   and until one of them is answered no further frame is read; answers and events are
//!   written as they come; a frame that is no request is answered with `bad_request`; a
//!   client that does not read what it is sent is not read from either, and loses events
//!   as every client that does not keep up does (`events.lost`). A client that has not
//!   shaken hands within [`HANDSHAKE`] of its connection is let go of ([`Policy::handshake`]),
//!   and no door holds more than [`WITHOUT_A_HANDSHAKE_MOST`] such clients at once: a
//!   connection beyond that is closed as it comes, with nothing read, so that a process that
//!   connects and says nothing cannot hold tasks of the engine without bound (the owner's note
//!   of 2026-12-20, subphase 7D).
//! - **The engine ends** when a client with the role `ui` or `cli` asks it to
//!   (`engine.shutdown`), when the signals of the session end it, and by itself when it has
//!   nobody and nothing: no client connected and the download service with nothing to do
//!   ([`crate::ServiceHost::idle`]), both at once for [`Policy::grace`] without a break, so
//!   that a page loaded again finds its engine, and a download that ends with the next in
//!   its line keeps it. A client counts as connected from the moment its handshake went
//!   through: one the engine refused, an engine of another protocol's shell for one, which
//!   asks again every few seconds (docs/roadmap.md, D123), holds nothing and does not begin
//!   the grace anew; nor does one that connected and never shook hands, which can ask for
//!   nothing. However it ends, it ends in order: every download at work is ended and queued
//!   again, the records are brought up to date and the database is closed.
//!
//! The acceptor runs on the runtime of whoever calls [`serve`], which has to drive the pipes
//! or the sockets and the timers; the engine's own runtime is the engine's, as in the shell.

mod client;

use std::io;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ipc_protocol::{ErrorBody, ErrorCode, EventEnvelope, RequestEnvelope, ResponseEnvelope, Role, method};
use platform_services::endpoint::{Connection, EndpointNames, Listener};
use serde_json::Value;
use tokio::sync::{mpsc, watch};
use tokio::task::{JoinHandle, JoinSet};

pub use client::RemoteClient;

use crate::ServiceHost;
use crate::client::InProcessClient;
use crate::host::Connector;

/// How many requests of one session may wait for their answers at once.
pub const MAX_IN_FLIGHT: usize = crate::lines::MAX_IN_FLIGHT;

/// How many messages the browser's door takes at once, and how many a minute sustained
/// (docs/api.md, section 2.3), from every connection of the door together.
pub const BROWSER_BURST: u32 = 20;
pub const BROWSER_PER_MINUTE: u32 = 300;

/// How long the engine waits with nobody connected and nothing to do before it ends by itself
/// (D117).
pub const GRACE: Duration = Duration::from_secs(10);

/// How many clients one door holds at once that have not shaken hands: the shell and the
/// client shake hands as soon as they connect, and the bridge too, so a door with this many
/// silent clients is being flooded by a process of the user's own; the next connection is
/// closed as it comes, and said so in the log, no more than ten times a second.
pub const WITHOUT_A_HANDSHAKE_MOST: usize = 32;

/// How many frames the reader of a session holds ahead of the session.
const FRAMES_AHEAD: usize = 16;

/// How long the end of the serving waits for the sessions to write what they still hold.
const CLOSING_PATIENCE: Duration = Duration::from_secs(5);

/// The two doors, bound.
pub struct Doors {
    main: Listener,
    browser: Listener,
}

impl Doors {
    /// Binds both doors for the user who runs this program, on the runtime of the caller, which
    /// is the one that drives them ([`serve`]). A name that is bound already, by this program
    /// or another, is refused: there is one engine for a name.
    ///
    /// # Errors
    ///
    /// If either name is bound already, or the system refuses a pipe or a socket.
    pub fn bind(names: &EndpointNames) -> io::Result<Self> {
        let main = Listener::bind(&names.main)?;
        let browser = Listener::bind(&names.browser)?;
        Ok(Self { main, browser })
    }
}

/// How long a client has from its connection to a handshake that goes through. One that has
/// not shaken hands by then is let go of: it can ask for nothing, and holds no socket and no
/// task of the engine beyond this (D124).
pub const HANDSHAKE: Duration = Duration::from_secs(10);

/// How the engine's lifetime is decided while it serves, and how long it waits for a client.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Policy {
    /// How long nobody and nothing has to last before the engine ends by itself.
    pub grace: Duration,
    /// Whether the engine ends by itself at all. A test that wants the engine to stay says no.
    pub ends_when_idle: bool,
    /// How long a client has to shake hands.
    pub handshake: Duration,
}

impl Default for Policy {
    fn default() -> Self {
        Self {
            grace: GRACE,
            ends_when_idle: true,
            handshake: HANDSHAKE,
        }
    }
}

/// How the serving ended. The engine has ended in order in every case.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ended {
    /// A client asked for the engine to shut down, and it has.
    ShutDown,
    /// Nobody was connected and nothing was to be done, for the grace of the policy.
    Idle,
    /// A signal of the session ended the engine.
    Signalled,
}

/// Why the serving could not be brought to its end.
#[derive(Debug, thiserror::Error)]
pub enum ServeError {
    /// The download service went without saying that it had ended, which it does only if
    /// something in it failed. Its downloads were not ended in order: the next start sorts
    /// their records, as after a forced end.
    #[error("the download service ended without saying so; the next start sorts what it left")]
    EngineLost,
}

/// Serves the doors until the engine has ended, and says why it did. `signal` completes when
/// a signal of the session says the engine is to end.
///
/// The host is ended in order when this returns, and is to be shut down by the caller
/// ([`ServiceHost::shutdown`]), which ends its runtime and lets go of the data folder.
///
/// # Errors
///
/// If the download service went without saying that it had ended.
pub async fn serve(
    host: &ServiceHost,
    doors: Doors,
    policy: Policy,
    signal: impl Future<Output = ()>,
) -> Result<Ended, ServeError> {
    let connector = host.connector();
    let mut ended = host.ended();
    // How many clients are connected, counted by the sessions themselves from the handshake
    // that went through to the session's end.
    let (count, connected) = watch::channel(0_usize);
    let count = Arc::new(count);
    let rate = Arc::new(Mutex::new(Bucket::new(BROWSER_BURST, BROWSER_PER_MINUTE)));

    let Doors { main, browser } = doors;
    let mut doors = JoinSet::new();
    doors.spawn(accept_at(
        main,
        Door::Main,
        connector.clone(),
        Arc::clone(&count),
        None,
        ended.clone(),
        policy.handshake,
    ));
    doors.spawn(accept_at(
        browser,
        Door::Browser,
        connector.clone(),
        Arc::clone(&count),
        Some(rate),
        ended.clone(),
        policy.handshake,
    ));

    let mut how = None;
    // The task that waits for nobody and nothing: its end says that the grace has passed.
    let lifetime = policy
        .ends_when_idle
        .then(|| tokio::spawn(nobody_and_nothing(connected.clone(), host.idle(), policy.grace)));
    let give_up_the_wait = lifetime.as_ref().map(JoinHandle::abort_handle);
    let grace_passed = async move {
        match lifetime {
            Some(lifetime) => {
                let _ = lifetime.await;
            }
            None => std::future::pending::<()>().await,
        }
    };
    tokio::pin!(signal);
    tokio::pin!(grace_passed);
    let said_so = loop {
        tokio::select! {
            biased;
            said = ended.wait_for(|ended| *ended) => break said.is_ok(),
            () = &mut signal, if how.is_none() => {
                tracing::info!("a signal of the session ends the engine");
                how = Some(Ended::Signalled);
                connector.end_in_order();
            }
            () = &mut grace_passed, if how.is_none() => {
                tracing::info!(
                    grace_seconds = policy.grace.as_secs(),
                    "nobody is connected and nothing is to be done: the engine ends by itself"
                );
                how = Some(Ended::Idle);
                connector.end_in_order();
            }
        }
    };
    // Nobody comes in any more. The sessions that are there hear that the engine has ended,
    // write what they still hold, and end; they are given a moment for it.
    doors.abort_all();
    if let Some(give_up) = give_up_the_wait {
        give_up.abort();
    }
    let gone = tokio::time::timeout(CLOSING_PATIENCE, async {
        let mut connected = connected;
        let _ = connected.wait_for(|count| *count == 0).await;
    });
    let _ = gone.await;
    if !said_so {
        return Err(ServeError::EngineLost);
    }
    Ok(how.unwrap_or(Ended::ShutDown))
}

/// Returns when no client has been connected and the service has had nothing to do for
/// `grace` without a break.
async fn nobody_and_nothing(
    mut connected: watch::Receiver<usize>,
    mut idle: watch::Receiver<bool>,
    grace: Duration,
) {
    loop {
        // Both at once, first.
        if connected.wait_for(|count| *count == 0).await.is_err() {
            return std::future::pending().await;
        }
        if idle.wait_for(|idle| *idle).await.is_err() {
            return std::future::pending().await;
        }
        if *connected.borrow() != 0 {
            continue;
        }
        // Then for the grace, unless either changes meanwhile.
        tokio::select! {
            () = tokio::time::sleep(grace) => return,
            _ = connected.wait_for(|count| *count > 0) => {}
            _ = idle.wait_for(|idle| !*idle) => {}
        }
    }
}

/// Waits until the engine has ended. `false` where the service went without saying so.
async fn has_ended(ended: &mut watch::Receiver<bool>) -> bool {
    ended.wait_for(|ended| *ended).await.is_ok()
}

/// Which door a session came in by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Door {
    Main,
    Browser,
}

impl Door {
    fn name(self) -> &'static str {
        match self {
            Self::Main => "main",
            Self::Browser => "browser",
        }
    }
}

/// Accepts clients at one door for as long as the task lives, and gives each a session.
async fn accept_at(
    mut door: Listener,
    which: Door,
    connector: Connector,
    count: Arc<watch::Sender<usize>>,
    rate: Option<Arc<Mutex<Bucket>>>,
    ended: watch::Receiver<bool>,
    handshake: Duration,
) {
    // How many sessions of this door have not shaken hands yet.
    let without_a_handshake = Arc::new(AtomicUsize::new(0));
    loop {
        match door.accept().await {
            Ok(connection) => {
                if without_a_handshake.load(Ordering::Relaxed) >= WITHOUT_A_HANDSHAKE_MOST {
                    // Closed as it came: nothing of it is read, and no task is given to it.
                    drop(connection);
                    tracing::warn!(
                        door = which.name(),
                        most = WITHOUT_A_HANDSHAKE_MOST,
                        "as many clients as the door holds without a handshake are connected: a connection is closed"
                    );
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    continue;
                }
                without_a_handshake.fetch_add(1, Ordering::Relaxed);
                // The role comes by the way in (D75): the browser's door gives `browser` and
                // no other, and the main door everything but it.
                let client = match which {
                    Door::Main => connector.connect_but(Role::Browser),
                    Door::Browser => connector.connect_as(Role::Browser),
                };
                let count = Arc::clone(&count);
                let rate = rate.clone();
                let ended = ended.clone();
                let session = Session::new(
                    client,
                    connection,
                    which,
                    rate,
                    count,
                    Arc::clone(&without_a_handshake),
                );
                tokio::spawn(session.serve(ended, handshake));
            }
            Err(error) if error.kind() == io::ErrorKind::ConnectionAborted => {
                // The client closed its connection before the door looked at it (on macOS the
                // credentials of a peer are read while it is connected; platform-services,
                // endpoint.rs): nothing was refused and nothing is served, and the door waits
                // for the next at once, as it does for a client that connects and says nothing.
                tracing::debug!(door = which.name(), %error, "a client went before the door looked at it");
            }
            Err(error) => {
                // A process that is not the user's was refused, or the system failed the wait:
                // said in the log, and the door waits for the next.
                tracing::warn!(door = which.name(), %error, "a connection to the endpoint was refused");
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        }
    }
}

/// The rate of the browser's door: a bucket of tokens, one a message, filled at the sustained
/// rate up to the burst.
struct Bucket {
    tokens: f64,
    capacity: f64,
    per_second: f64,
    filled_at: Instant,
}

impl Bucket {
    fn new(burst: u32, per_minute: u32) -> Self {
        Self {
            tokens: f64::from(burst),
            capacity: f64::from(burst),
            per_second: f64::from(per_minute) / 60.0,
            filled_at: Instant::now(),
        }
    }

    /// Takes one token at `now`, where there is one.
    fn take(&mut self, now: Instant) -> bool {
        let since = now.saturating_duration_since(self.filled_at).as_secs_f64();
        self.tokens = (self.tokens + since * self.per_second).min(self.capacity);
        self.filled_at = now;
        if self.tokens >= 1.0 {
            self.tokens -= 1.0;
            true
        } else {
            false
        }
    }
}

/// What a frame of a client is: a request, or something that is answered here.
fn request_of(frame: &[u8]) -> Result<RequestEnvelope, ResponseEnvelope> {
    let refused = |id: u64, why: String| ResponseEnvelope::failure(id, ErrorBody::bad_request(why));
    let text = std::str::from_utf8(frame).map_err(|_| refused(0, "a frame is not UTF-8".to_owned()))?;
    let value: Value =
        serde_json::from_str(text).map_err(|error| refused(0, format!("a frame is not JSON: {error}")))?;
    // The caller's id is echoed even when the rest of the request cannot be read.
    let id = value.get("id").and_then(Value::as_u64).unwrap_or(0);
    serde_json::from_value::<RequestEnvelope>(value)
        .map_err(|error| refused(id, format!("the request is not a valid envelope: {error}")))
}

/// An answer or an event as bytes. An envelope is plain data and always encodes; if that ever
/// stopped being true, the client would still get an answer it can read.
fn bytes_of_an_answer(response: &ResponseEnvelope) -> Vec<u8> {
    serde_json::to_vec(response).unwrap_or_else(|_| {
        let unreadable = ResponseEnvelope::failure(
            response.id,
            ErrorBody::new(ErrorCode::Internal, "the response could not be encoded"),
        );
        serde_json::to_vec(&unreadable).unwrap_or_default()
    })
}

/// One client at a door.
struct Session {
    client: InProcessClient,
    connection: Arc<Connection>,
    which: Door,
    /// The rate of the door, for the browser's door.
    rate: Option<Arc<Mutex<Bucket>>>,
    /// The answers that are waited for, each marked as the handshake's or another's.
    in_flight: JoinSet<(bool, ResponseEnvelope)>,
    /// `false` once the client takes nothing any more.
    writes: bool,
    /// The count of connected clients, which this session joins when its handshake goes
    /// through and leaves when it ends.
    count: Arc<watch::Sender<usize>>,
    counted: bool,
    /// The count of the door's sessions without a handshake, which this session leaves when
    /// its handshake goes through, or when it ends without one.
    without_a_handshake: Arc<AtomicUsize>,
}

impl Session {
    fn new(
        client: InProcessClient,
        connection: Connection,
        which: Door,
        rate: Option<Arc<Mutex<Bucket>>>,
        count: Arc<watch::Sender<usize>>,
        without_a_handshake: Arc<AtomicUsize>,
    ) -> Self {
        Self {
            client,
            connection: Arc::new(connection),
            which,
            rate,
            in_flight: JoinSet::new(),
            writes: true,
            count,
            counted: false,
            without_a_handshake,
        }
    }

    /// Serves until the client goes, the engine ends, the client is refused, or the client has
    /// not shaken hands within `handshake`.
    async fn serve(mut self, mut ended: watch::Receiver<bool>, handshake: Duration) {
        let (hand_over, mut frames) = mpsc::channel(FRAMES_AHEAD);
        let reader = {
            let connection = Arc::clone(&self.connection);
            tokio::spawn(async move {
                loop {
                    match connection.read_frame().await {
                        Ok(Some(frame)) => {
                            if hand_over.send(frame).await.is_err() {
                                break;
                            }
                        }
                        Ok(None) => break,
                        Err(error) => {
                            tracing::debug!(%error, "a connection to the endpoint ended");
                            break;
                        }
                    }
                }
            })
        };
        // A session has one stream of events. This one was made for this session.
        let (_nobody, silence) = mpsc::channel(1);
        let mut events = self.client.take_events().unwrap_or(silence);
        // A client that has not shaken hands by then is let go of: one that says nothing, or
        // one the engine refused and that stays, would otherwise hold its socket and this task
        // for as long as it liked, without counting as connected.
        let no_handshake = tokio::time::sleep(handshake);
        tokio::pin!(no_handshake);
        let engine_ended = loop {
            let reads = self.writes && self.in_flight.len() < MAX_IN_FLIGHT;
            tokio::select! {
                biased;
                // The guard the watch hands out is let go of before anything waits.
                said = has_ended(&mut ended) => break said,
                () = &mut no_handshake, if !self.counted => {
                    tracing::warn!(
                        door = self.which.name(),
                        seconds = handshake.as_secs(),
                        "a client did not shake hands in time: its session is ended"
                    );
                    break false;
                }
                Some(answered) = self.in_flight.join_next(), if !self.in_flight.is_empty() => {
                    if let Ok(answer) = answered {
                        self.answer(answer).await;
                    }
                }
                Some(event) = events.recv() => self.write_event(&event).await,
                frame = frames.recv(), if reads => match frame {
                    Some(frame) => {
                        if !self.take(&frame).await {
                            break false;
                        }
                    }
                    None => break false,
                },
            }
            if !self.writes {
                break false;
            }
        };
        reader.abort();
        if engine_ended {
            // What the engine said before it ended it handed to its router, which takes
            // everything in order: when the router answers a request that is sent now, it has
            // passed all of that on.
            let _ = self
                .client
                .send(RequestEnvelope::new(0, method::ENGINE_INFO, Value::Null))
                .answer()
                .await;
        }
        // Frames that were read before the end are answered as by an engine that is not
        // running; the answers that are still on their way are written.
        while let Ok(frame) = frames.try_recv() {
            if !self.take(&frame).await {
                break;
            }
        }
        while let Some(answered) = self.in_flight.join_next().await {
            if let Ok(answer) = answered {
                self.answer(answer).await;
            }
        }
        while let Ok(event) = events.try_recv() {
            self.write_event(&event).await;
        }
        if self.counted {
            self.count.send_modify(|count| *count = count.saturating_sub(1));
        } else {
            self.without_a_handshake.fetch_sub(1, Ordering::Relaxed);
        }
    }

    /// Writes one answer to the client. The answer that takes the handshake makes the client
    /// a connected one, for the count the engine's lifetime is held to.
    async fn answer(&mut self, (is_hello, response): (bool, ResponseEnvelope)) {
        if is_hello && response.ok && !self.counted {
            self.counted = true;
            self.count.send_modify(|count| *count += 1);
            self.without_a_handshake.fetch_sub(1, Ordering::Relaxed);
        }
        self.write(&bytes_of_an_answer(&response)).await;
    }

    /// Takes one frame: a request is handed to the engine at once, so that the engine has the
    /// requests in the order of their frames, and its answer is waited for beside the others.
    /// `false` where the session is to end: the browser's door refused the message by its rate.
    async fn take(&mut self, frame: &[u8]) -> bool {
        match request_of(frame) {
            Ok(request) => {
                if let Some(rate) = &self.rate
                    && request.method != method::ENGINE_HELLO
                {
                    let allowed = rate
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .take(Instant::now());
                    if !allowed {
                        tracing::warn!(
                            door = self.which.name(),
                            "a message beyond the rate of the browser's door was refused"
                        );
                        let refused = ResponseEnvelope::failure(
                            request.id,
                            ErrorBody::bad_request(format!(
                                "the browser's door takes {BROWSER_BURST} messages at once and {BROWSER_PER_MINUTE} a minute"
                            )),
                        );
                        self.write(&bytes_of_an_answer(&refused)).await;
                        return false;
                    }
                }
                let is_hello = request.method == method::ENGINE_HELLO;
                let sent = self.client.send(request);
                self.in_flight
                    .spawn(async move { (is_hello, sent.answer().await) });
            }
            Err(response) => self.write(&bytes_of_an_answer(&response)).await,
        }
        true
    }

    async fn write_event(&mut self, event: &EventEnvelope) {
        // An event is plain data as well. One that did not encode would be left out.
        if let Ok(bytes) = serde_json::to_vec(event) {
            self.write(&bytes).await;
        }
    }

    /// Writes one frame to the client, and remembers a client that takes nothing any more.
    async fn write(&mut self, bytes: &[u8]) {
        if self.writes && self.connection.write_frame(bytes).await.is_err() {
            self.writes = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bucket_takes_the_burst_at_once_and_then_the_sustained_rate() {
        let began = Instant::now();
        let mut bucket = Bucket::new(20, 300);
        for _ in 0..20 {
            assert!(bucket.take(began));
        }
        assert!(!bucket.take(began));
        // Five a second sustained: a fifth of a second later there is one token.
        assert!(!bucket.take(began + Duration::from_millis(150)));
        assert!(bucket.take(began + Duration::from_millis(200)));
        assert!(!bucket.take(began + Duration::from_millis(200)));
        // A minute later the bucket is full again, and no fuller than the burst.
        let later = began + Duration::from_secs(60);
        for _ in 0..20 {
            assert!(bucket.take(later));
        }
        assert!(!bucket.take(later));
        // The clock that goes backwards fills nothing.
        assert!(!bucket.take(began));
    }

    #[test]
    fn a_frame_is_a_request_or_is_refused_with_its_id() {
        let request = request_of(br#"{"v":1,"id":7,"method":"engine.info"}"#).unwrap();
        assert_eq!(request, RequestEnvelope::new(7, "engine.info", Value::Null));
        let refusal = |frame: &[u8]| {
            let response = request_of(frame).unwrap_err();
            let error = response.error.unwrap();
            assert_eq!(error.code, ErrorCode::BadRequest);
            (response.id, error.message)
        };
        assert_eq!(
            refusal(&[b'{', 0xff, b'}']),
            (0, "a frame is not UTF-8".to_owned())
        );
        assert!(refusal(b"pause").1.starts_with("a frame is not JSON: "));
        let (id, why) = refusal(br#"{"v":1,"id":9,"method":"engine.info","extra":true}"#);
        assert_eq!(id, 9);
        assert!(why.starts_with("the request is not a valid envelope: "), "{why}");
    }
}
