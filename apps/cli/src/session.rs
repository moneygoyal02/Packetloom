//! One session with the engine over the endpoint: the connection, the handshake, and one
//! request at a time with its answer.
//!
//! The client asks one thing and waits for the answer: there is no second request in flight,
//! and the events the engine sends to a session of the role `cli` (none, unless asked for) are
//! passed over, but for `stats --follow`, which asks for one topic and reads its events for a
//! span of time (Phase 10, subphase 10A). Where the engine's answer does not come because the
//! connection ends, the engine went, and the command is told so.

use ipc_protocol::{
    ClientInfo, ErrorBody, ErrorCode, EventEnvelope, HelloParams, HelloResult, PROTOCOL_VERSION,
    RequestEnvelope, ResponseEnvelope, Role, method,
};
use platform_services::endpoint::{Connection, EndpointNames, connect};
use serde_json::Value;

use crate::Failure;

pub(crate) struct Session {
    connection: Connection,
    /// The number of the next request. Each is answered before the next is sent.
    next_id: u64,
    /// What the handshake answered.
    hello: Option<HelloResult>,
}

impl Session {
    /// Connects to the main door. Where nothing serves it, that is said as [`Failure::NoEngine`].
    pub(crate) async fn open(names: &EndpointNames) -> Result<Self, Failure> {
        let connection = connect(&names.main).await.map_err(|error| {
            if error.kind() == std::io::ErrorKind::NotFound {
                Failure::NoEngine("no engine is running".to_owned())
            } else {
                Failure::NoEngine(format!("the engine's endpoint could not be reached: {error}"))
            }
        })?;
        Ok(Self {
            connection,
            next_id: 1,
            hello: None,
        })
    }

    /// Shakes hands with the role `cli`. An engine of another protocol refuses, and is left as
    /// it is (docs/roadmap.md, D117): the refusal is the engine's answer.
    pub(crate) async fn handshake(&mut self) -> Result<&HelloResult, Failure> {
        let hello = HelloParams {
            protocols: vec![PROTOCOL_VERSION],
            client: ClientInfo {
                role: Role::Cli,
                name: env!("CARGO_PKG_NAME").to_owned(),
                version: env!("CARGO_PKG_VERSION").to_owned(),
            },
        };
        let params = serde_json::to_value(&hello).map_err(|error| Failure::Mistake(error.to_string()))?;
        let answer = self.ask(method::ENGINE_HELLO, params).await?;
        let taken: HelloResult = serde_json::from_value(answer).map_err(|error| {
            Failure::Refused(ErrorBody::new(
                ErrorCode::Internal,
                format!("the engine's answer to the handshake could not be read: {error}"),
            ))
        })?;
        Ok(self.hello.insert(taken))
    }

    /// What the handshake answered, once it was made.
    pub(crate) fn hello(&self) -> Option<&HelloResult> {
        self.hello.as_ref()
    }

    /// Sends one request and waits for its answer. A refusal is the engine's
    /// ([`Failure::Refused`]); a connection that ends first means the engine went.
    pub(crate) async fn ask(&mut self, method_name: &str, params: Value) -> Result<Value, Failure> {
        let id = self.next_id;
        self.next_id += 1;
        let request = RequestEnvelope::new(id, method_name, params);
        let frame = serde_json::to_vec(&request).map_err(|error| Failure::Mistake(error.to_string()))?;
        self.connection
            .write_frame(&frame)
            .await
            .map_err(|error| Failure::NoEngine(format!("the engine took no request: {error}")))?;
        loop {
            let frame = self
                .connection
                .read_frame()
                .await
                .map_err(|error| Failure::NoEngine(format!("the engine answered nothing: {error}")))?;
            let Some(frame) = frame else {
                return Err(Failure::NoEngine(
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
                Err(Failure::Refused(response.error.unwrap_or_else(|| {
                    ErrorBody::new(
                        ErrorCode::Internal,
                        "the engine refused the request and said not why",
                    )
                })))
            };
        }
    }

    /// Reads the events named `event` that the engine sends this session for `span`, after the
    /// session subscribed to their topic: their payloads, in the order they came. Other
    /// frames meanwhile are passed over. A connection that ends first means the engine went.
    pub(crate) async fn follow(
        &mut self,
        event: &str,
        span: std::time::Duration,
    ) -> Result<Vec<Value>, Failure> {
        let deadline = tokio::time::Instant::now() + span;
        let mut payloads = Vec::new();
        loop {
            let read = tokio::time::timeout_at(deadline, self.connection.read_frame()).await;
            let Ok(read) = read else {
                return Ok(payloads);
            };
            let frame =
                read.map_err(|error| Failure::NoEngine(format!("the engine answered nothing: {error}")))?;
            let Some(frame) = frame else {
                return Err(Failure::NoEngine(
                    "the engine ended the session while it was followed".to_owned(),
                ));
            };
            if let Ok(envelope) = serde_json::from_slice::<EventEnvelope>(&frame)
                && envelope.event == event
            {
                payloads.push(envelope.data);
            }
        }
    }
}
