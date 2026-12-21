//! One session with the engine at the browser's door: the connection, the handshake with the
//! role `browser`, and the one request with its answer, all within a bounded wait.
//!
//! The bridge asks one thing and waits for the answer: there is no second request in flight,
//! and the events the engine sends a session of the role `browser` (none) would be passed over.
//! Where the engine's answer does not come because the connection ends, the engine went, and
//! the browser is told that nothing runs; where it does not come in time, the browser is told
//! that nothing answered.

use std::time::Duration;

use ipc_protocol::{
    ClientInfo, ErrorBody, ErrorCode, HelloParams, HelloResult, PROTOCOL_VERSION, RequestEnvelope,
    ResponseEnvelope, Role, method,
};
use platform_services::endpoint::{Connection, connect};
use serde_json::Value;

/// Why the engine's answer was not had.
#[derive(Debug)]
pub enum Failed {
    /// Nothing serves the door, or the engine went before it answered: the application is not
    /// running, as far as the browser is concerned (D118). The words say which.
    NotRunning(String),
    /// The engine answered with a refusal: the handshake, or the request.
    Refused(ErrorBody),
    /// The engine did not answer within the patience.
    NoAnswer,
}

impl Failed {
    /// The reason the answer to the browser carries.
    pub fn reason(&self) -> &'static str {
        match self {
            Self::NotRunning(_) => "app_not_running",
            Self::Refused(_) => "engine_refused",
            Self::NoAnswer => "no_answer",
        }
    }

    /// The words that go with the reason, for the browser's console: the engine's, or the
    /// bridge's, and nothing of the message.
    pub fn message(&self) -> String {
        match self {
            Self::NotRunning(words) => words.clone(),
            Self::Refused(error) => format!("{} ({})", error.message, error.code),
            Self::NoAnswer => "the engine did not answer in time".to_owned(),
        }
    }

    /// Whether the failure is one the bridge's log should hold: not the ordinary case of an
    /// application that is not running.
    pub fn is_worth_a_line(&self) -> bool {
        !matches!(self, Self::NotRunning(words) if words == NOT_RUNNING)
    }
}

/// The words for a door nothing serves.
const NOT_RUNNING: &str = "no engine is running";

pub struct Session {
    connection: Connection,
    /// The number of the next request. Each is answered before the next is sent.
    next_id: u64,
}

impl Session {
    /// Connects to the browser's door, `name`. Where nothing serves it, that is said as
    /// [`Failed::NotRunning`].
    pub async fn open(name: &str) -> Result<Self, Failed> {
        let connection = connect(name).await.map_err(|error| {
            if error.kind() == std::io::ErrorKind::NotFound {
                Failed::NotRunning(NOT_RUNNING.to_owned())
            } else {
                Failed::NotRunning(format!(
                    "the browser's door of the engine could not be reached: {error}"
                ))
            }
        })?;
        Ok(Self {
            connection,
            next_id: 1,
        })
    }

    /// Shakes hands with the role `browser`, the one the door gives. An engine of another
    /// protocol refuses, and is left as it is (D117): the refusal is the engine's answer.
    pub async fn handshake(&mut self) -> Result<HelloResult, Failed> {
        let hello = HelloParams {
            protocols: vec![PROTOCOL_VERSION],
            client: ClientInfo {
                role: Role::Browser,
                name: env!("CARGO_PKG_NAME").to_owned(),
                version: env!("CARGO_PKG_VERSION").to_owned(),
            },
        };
        let params = serde_json::to_value(&hello)
            .map_err(|error| Failed::Refused(ErrorBody::new(ErrorCode::Internal, error.to_string())))?;
        let answer = self.ask(method::ENGINE_HELLO, params).await?;
        serde_json::from_value(answer).map_err(|error| {
            Failed::Refused(ErrorBody::new(
                ErrorCode::Internal,
                format!("the engine's answer to the handshake could not be read: {error}"),
            ))
        })
    }

    /// Sends one request and waits for its answer. A refusal is the engine's
    /// ([`Failed::Refused`]); a connection that ends first means the engine went.
    pub async fn ask(&mut self, method_name: &str, params: Value) -> Result<Value, Failed> {
        let id = self.next_id;
        self.next_id += 1;
        let request = RequestEnvelope::new(id, method_name, params);
        let frame = serde_json::to_vec(&request)
            .map_err(|error| Failed::Refused(ErrorBody::new(ErrorCode::Internal, error.to_string())))?;
        self.connection
            .write_frame(&frame)
            .await
            .map_err(|error| Failed::NotRunning(format!("the engine took no request: {error}")))?;
        loop {
            let frame = self
                .connection
                .read_frame()
                .await
                .map_err(|error| Failed::NotRunning(format!("the engine answered nothing: {error}")))?;
            let Some(frame) = frame else {
                return Err(Failed::NotRunning(
                    "the engine ended the session before it answered".to_owned(),
                ));
            };
            // An answer carries the number of its request; an event carries none, and is
            // passed over, as is an answer to a request this session never made.
            let Ok(response) = serde_json::from_slice::<ResponseEnvelope>(&frame) else {
                continue;
            };
            if response.id != id {
                continue;
            }
            return if response.ok {
                Ok(response.result.unwrap_or(Value::Null))
            } else {
                Err(Failed::Refused(response.error.unwrap_or_else(|| {
                    ErrorBody::new(
                        ErrorCode::Internal,
                        "the engine refused the request and said not why",
                    )
                })))
            };
        }
    }
}

/// Runs `exchange` with the engine for at most `patience`, and says [`Failed::NoAnswer`] where
/// it took longer. The connection, the handshake and the request are one wait: the browser
/// has one wait of its own for the whole.
pub async fn within<T>(
    patience: Duration,
    exchange: impl Future<Output = Result<T, Failed>>,
) -> Result<T, Failed> {
    match tokio::time::timeout(patience, exchange).await {
        Ok(outcome) => outcome,
        Err(_) => Err(Failed::NoAnswer),
    }
}
