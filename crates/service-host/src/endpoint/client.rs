//! A client of the engine over the endpoint: what the shell and the command-line client hold
//! for a session when the engine is a process of its own (Phase 7, subphase 7B).
//!
//! A [`RemoteClient`] is one connection to a door, and one session of the engine: it shakes
//! hands as every client does, and has its own subscriptions. Two tasks on the runtime of
//! whoever connected carry it: one reads what the engine sends, answers to whoever waits for
//! the answer with that number, and events to the one stream of the session; one writes the
//! requests in the order they were sent. Dropping the client ends the connection, and the
//! engine ends the session.

use std::collections::HashMap;
use std::io;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use ipc_protocol::{ErrorBody, EventEnvelope, RequestEnvelope, ResponseEnvelope};
use platform_services::endpoint::{Connection, connect};
use serde_json::Value;
use tokio::sync::{mpsc, oneshot, watch};
use tokio::task::JoinHandle;

use crate::client::EngineClient;

/// Events waiting for the one who reads them: as many as the engine holds for a session
/// before it says what was lost (`crate::host::EVENT_QUEUE_CAPACITY`). A reader that falls
/// behind holds the connection, and the engine sees a client that does not keep up.
const EVENTS_AHEAD: usize = 4096;

/// The answers that are waited for, by the number of their request. `None` once the
/// connection has ended: whoever asks then is told that the engine is not running.
type Waiting = Arc<Mutex<Option<HashMap<u64, oneshot::Sender<ResponseEnvelope>>>>>;

/// One session with the engine over the endpoint.
pub struct RemoteClient {
    /// Frames to be written, in order. The writer ends when this is dropped.
    outgoing: mpsc::UnboundedSender<Vec<u8>>,
    waiting: Waiting,
    events: Mutex<Option<mpsc::Receiver<EventEnvelope>>>,
    /// Turns true when the connection has ended.
    gone: watch::Receiver<bool>,
    reader: JoinHandle<()>,
}

impl RemoteClient {
    /// Connects to the door `name` of an engine of the user who runs this program. The tasks of
    /// the session run on the runtime this is called on.
    ///
    /// # Errors
    ///
    /// If nothing serves the name (`NotFound`), the system refuses the connection, or the
    /// process that serves it is not the user's.
    pub async fn connect(name: &str) -> io::Result<Self> {
        let connection = Arc::new(connect(name).await?);
        Ok(Self::over(connection))
    }

    /// A session over a connection that is there already.
    pub(crate) fn over(connection: Arc<Connection>) -> Self {
        let (outgoing, mut to_write) = mpsc::unbounded_channel::<Vec<u8>>();
        let (say_gone, gone) = watch::channel(false);
        let (hand_over, events) = mpsc::channel(EVENTS_AHEAD);
        let waiting: Waiting = Arc::new(Mutex::new(Some(HashMap::new())));

        let writer = {
            let connection = Arc::clone(&connection);
            tokio::spawn(async move {
                while let Some(frame) = to_write.recv().await {
                    if connection.write_frame(&frame).await.is_err() {
                        break;
                    }
                }
            })
        };
        let reader = {
            let waiting = Arc::clone(&waiting);
            tokio::spawn(async move {
                loop {
                    match connection.read_frame().await {
                        Ok(Some(frame)) => take(&frame, &waiting, &hand_over).await,
                        Ok(None) => break,
                        Err(error) => {
                            tracing::debug!(%error, "the connection to the engine ended");
                            break;
                        }
                    }
                }
                // Whoever waits for an answer is told that the engine is not running; whoever
                // asks from now on is told the same.
                drop(lock(&waiting).take());
                say_gone.send_replace(true);
                writer.abort();
            })
        };
        Self {
            outgoing,
            waiting,
            events: Mutex::new(Some(events)),
            gone,
            reader,
        }
    }

    /// Hands over the stream of events for this session. There is one stream, so the second
    /// call returns `None`. The stream ends when the connection does.
    pub fn take_events(&self) -> Option<mpsc::Receiver<EventEnvelope>> {
        lock(&self.events).take()
    }

    /// Whether the connection has ended: the engine is gone, or ended the session.
    pub fn is_gone(&self) -> bool {
        *self.gone.borrow()
    }

    /// Where the end of the connection is waited for.
    pub fn gone(&self) -> watch::Receiver<bool> {
        self.gone.clone()
    }
}

impl EngineClient for RemoteClient {
    async fn request(&self, request: RequestEnvelope) -> ResponseEnvelope {
        let id = request.id;
        let (reply, answer) = oneshot::channel();
        {
            let mut waiting = lock(&self.waiting);
            let Some(waiting) = waiting.as_mut() else {
                return ResponseEnvelope::failure(id, ErrorBody::engine_unavailable());
            };
            // A number that is waited for already is the caller's mistake: the earlier wait
            // is answered as by an engine that is not running.
            waiting.insert(id, reply);
        }
        let frame = match serde_json::to_vec(&request) {
            Ok(frame) => frame,
            Err(error) => {
                lock(&self.waiting)
                    .as_mut()
                    .and_then(|waiting| waiting.remove(&id));
                return ResponseEnvelope::failure(
                    id,
                    ErrorBody::bad_request(format!("the request could not be encoded: {error}")),
                );
            }
        };
        if self.outgoing.send(frame).is_err() {
            lock(&self.waiting)
                .as_mut()
                .and_then(|waiting| waiting.remove(&id));
            return ResponseEnvelope::failure(id, ErrorBody::engine_unavailable());
        }
        answer
            .await
            .unwrap_or_else(|_| ResponseEnvelope::failure(id, ErrorBody::engine_unavailable()))
    }
}

impl Drop for RemoteClient {
    fn drop(&mut self) {
        // The reader holds the connection; with it gone, the connection is closed and the
        // engine ends the session. The writer ends when the reader does. A runtime that runs
        // lets go of the reader at once; one that is not driven any more does so when it is
        // dropped, and a test that waits for the engine to see the end drops its runtime.
        self.reader.abort();
    }
}

/// Takes one frame from the engine: an answer goes to whoever waits for it, an event to the
/// stream. A frame that is neither is said in the log and let go.
async fn take(frame: &[u8], waiting: &Waiting, events: &mpsc::Sender<EventEnvelope>) {
    let value: Value = match serde_json::from_slice(frame) {
        Ok(value) => value,
        Err(error) => {
            tracing::warn!(%error, "the engine sent a frame that is not JSON");
            return;
        }
    };
    if value.get("event").is_some() {
        match serde_json::from_value::<EventEnvelope>(value) {
            // A reader that does not keep up holds the connection: the engine sees a client
            // that does not read, and tells it what it lost. One that has let go of the
            // stream is given nothing, and the session goes on.
            Ok(event) => drop(events.send(event).await),
            Err(error) => tracing::warn!(%error, "the engine sent an event that could not be read"),
        }
        return;
    }
    match serde_json::from_value::<ResponseEnvelope>(value) {
        Ok(response) => {
            let reply = lock(waiting)
                .as_mut()
                .and_then(|waiting| waiting.remove(&response.id));
            match reply {
                // The one who asked may have stopped waiting.
                Some(reply) => drop(reply.send(response)),
                None => tracing::debug!(id = response.id, "an answer arrived that nobody waits for"),
            }
        }
        Err(error) => {
            tracing::warn!(%error, "the engine sent a frame that is neither an answer nor an event")
        }
    }
}

/// Locks a mutex whose data stays valid even if another thread panicked while holding it.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
