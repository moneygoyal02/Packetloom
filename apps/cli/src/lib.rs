//! The command-line client, as a library so that its tests run it as the program runs it: the
//! words of the command line in, the text or the JSON out, and the exit code back.
//!
//! One command is one session: the client connects to the main door of the engine's endpoint,
//! shakes hands with the role `cli`, sends the one request the command stands for (two for
//! `status`), writes the answer and ends. Events the engine sends meanwhile are passed over.
//! The exit code says what became of it: [`EXIT_OK`], [`EXIT_REFUSED`] or [`EXIT_NO_ENGINE`].

mod arguments;
mod commands;
mod session;
mod text;

use std::io::{BufRead, Write};

use ipc_protocol::ErrorBody;
use ipc_protocol::brand;
use platform_services::endpoint::{endpoint_names, run_suffix};

pub use arguments::USAGE;

/// The engine answered, and the answer was written.
pub const EXIT_OK: u8 = 0;
/// The request was refused: by the engine, or by this program before it was sent (a mistake
/// in the command line, or input it cannot read).
pub const EXIT_REFUSED: u8 = 1;
/// No engine serves the endpoint, or the engine went before it answered. This program starts
/// none.
pub const EXIT_NO_ENGINE: u8 = 2;

/// Why a command came to nothing.
#[derive(Debug)]
pub enum Failure {
    /// Nothing serves the endpoint, or the engine went before it answered.
    NoEngine(String),
    /// The engine refused the request.
    Refused(ErrorBody),
    /// This program refused the request before it was sent.
    Mistake(String),
}

impl Failure {
    fn exit_code(&self) -> u8 {
        match self {
            Self::NoEngine(_) => EXIT_NO_ENGINE,
            Self::Refused(_) | Self::Mistake(_) => EXIT_REFUSED,
        }
    }

    /// The failure as a JSON object, for `--json`: the error body of the engine's refusal, or
    /// one of this program's making in the same form.
    fn as_json(&self) -> serde_json::Value {
        let error = match self {
            Self::NoEngine(message) => {
                serde_json::json!({ "code": "engine_unavailable", "message": message, "retryable": true })
            }
            Self::Refused(error) => serde_json::to_value(error).unwrap_or_default(),
            Self::Mistake(message) => {
                serde_json::json!({ "code": "bad_request", "message": message, "retryable": false })
            }
        };
        serde_json::json!({ "error": error })
    }
}

impl std::fmt::Display for Failure {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoEngine(message) | Self::Mistake(message) => formatter.write_str(message),
            Self::Refused(error) => write!(formatter, "{} ({})", error.message, error.code),
        }
    }
}

/// Runs one command line: `words` are the arguments after the program's name. Writes the
/// answer to `output`, and what went wrong to `errors` (or, with `--json`, to `output` as a
/// JSON object with `error`). Returns the exit code.
pub fn run(
    words: impl Iterator<Item = String>,
    input: &mut dyn BufRead,
    output: &mut dyn Write,
    errors: &mut dyn Write,
) -> u8 {
    let invocation = match arguments::parse(words) {
        Ok(invocation) => invocation,
        Err(mistake) => {
            let _ = writeln!(errors, "{}: {mistake}\n\n{USAGE}", brand::CLI_PROGRAM);
            return EXIT_REFUSED;
        }
    };
    match invocation.command {
        arguments::Command::Help => {
            let _ = write!(output, "{USAGE}");
            return EXIT_OK;
        }
        arguments::Command::Version => {
            let _ = writeln!(output, "{} {}", brand::CLI_PROGRAM, env!("CARGO_PKG_VERSION"));
            return EXIT_OK;
        }
        _ => {}
    }
    let json = invocation.json;
    let outcome = carry_out(invocation, input);
    match outcome {
        Ok(answer) => {
            let _ = if json {
                writeln!(output, "{}", answer.json)
            } else {
                write!(output, "{}", answer.text)
            };
            answer.exit
        }
        Err(failure) => {
            let _ = if json {
                writeln!(output, "{}", failure.as_json())
            } else {
                writeln!(errors, "{}: {failure}", brand::CLI_PROGRAM)
            };
            failure.exit_code()
        }
    }
}

/// What a command answered with, in both forms.
pub(crate) struct Answer {
    /// For a person: lines that end in a line break.
    text: String,
    /// For a program: one JSON value.
    json: serde_json::Value,
    /// The exit code the answer carries: [`EXIT_REFUSED`] where the engine answered a command
    /// for many and refused every one of them.
    exit: u8,
}

/// Names the endpoint, reads what the command needs of the input, and carries the command out
/// over one session on a runtime of the command's own.
fn carry_out(invocation: arguments::Invocation, input: &mut dyn BufRead) -> Result<Answer, Failure> {
    let run = invocation.folders.as_deref().map(run_suffix);
    let names = endpoint_names(brand::IDENTIFIER, run.as_deref())
        .map_err(|error| Failure::Mistake(format!("the endpoint could not be named: {error}")))?;
    // What is read from the input is read before anything is asked of the engine: a session is
    // not held open while a line is waited for.
    let command = commands::read_input(invocation.command, input)?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| Failure::Mistake(format!("the runtime could not be started: {error}")))?;
    runtime.block_on(async {
        let mut session = session::Session::open(&names).await?;
        session.handshake().await?;
        commands::carry_out(&mut session, command).await
    })
}
