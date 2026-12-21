//! The engine's front door.
//!
//! [`ServiceHost`] owns the engine's own runtime and the local database, and answers the commands
//! defined in `ipc-protocol`. Clients talk to it through [`EngineClient`]. Its implementation is
//! [`InProcessClient`], an in-memory channel used by the tests and by the ways below. [`lines`]
//! carries the same envelopes over two streams of lines, for the program that started the
//! engine and for nobody else (`packetloom-engine serve`). [`endpoint`] carries them over the
//! local endpoint of Phase 7, a named pipe or a Unix socket, for the desktop shell, the
//! command-line client and the browser's bridge, and holds the client's end of it
//! ([`endpoint::RemoteClient`]); nothing above or below this boundary changes with the way.
//!
//! This crate has no knowledge of any user interface and must not depend on one.
//!
//! The download engine is inside: [`records`] joins the engine's records to the database, the
//! download service answers the requests about downloads and runs them (`src/downloads`), and
//! [`keeping`] says who keeps the key under which the user and the password of a download are
//! stored. Until step 11 of Phase 5A all three stood behind a feature of this crate, `engine`,
//! which the desktop program did not ask for before its dependency lists and its import
//! baseline had been reviewed with the engine inside (docs/phase-5a-plan.md, section 5,
//! step 11). Since that step every host has the engine.

pub mod browsers;
mod client;
mod downloads;
pub mod endpoint;
mod host;
pub mod keeping;
pub mod lines;
pub mod logging;
pub mod records;
mod router;
mod schedules;

pub use client::{EngineClient, InProcessClient};
pub use host::{HostConfig, HostError, ServiceHost};
