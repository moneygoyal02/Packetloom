//! The native-messaging host the browser starts, `packetloom-bridge`, as a library so that its
//! tests run it as the program runs it: the browser's arguments and one message on the input
//! in, one answer on the output, and the exit code back (Phase 7, subphase 7D;
//! docs/phase-7-plan.md, section 4.6; docs/api.md, section 2; docs/security.md, sections 6
//! and 7).
//!
//! The browser starts the bridge for one message and ends it after the answer. In order:
//!
//! 1. It looks beside its own program for the file of a test run, and decides whose door it
//!    opens: the user's, or a run's ([`run_file`]).
//! 2. It checks who started it, by the arguments the browser passes: the origin of the
//!    extension for the Chromium browsers, the id of the add-on for Firefox, against the ids
//!    compiled into it ([`caller`]). Nothing of an unknown caller is read.
//! 3. It reads the one message: four bytes of length in the machine's byte order, then that
//!    many bytes of UTF-8 JSON; above [`message::MOST_BYTES`] nothing of the message is read.
//! 4. It parses the message as one of the four types, with no field the type does not have,
//!    and holds every field to the limits of `api.md` §2.3 ([`message`]); what comes out is a
//!    request built from the validated fields and nothing else.
//! 5. It connects to the browser's door of the engine, shakes hands with the role `browser`,
//!    sends the one request, waits for the answer for at most [`Setup::patience`], and writes
//!    the one answer to the browser ([`session`]).
//!
//! It starts no engine: where nothing serves the door, the answer says `app_not_running`, and
//! the browser keeps the download (docs/roadmap.md, D118). Nothing is written to the output but
//! the one answer. A line of the bridge's own log goes to `logs/bridge.log` of the user's
//! folders when something is wrong that is not the ordinary case of an application that is not
//! running, and to the standard error in a test run.

pub mod caller;
pub mod message;
pub mod run_file;
mod session;

use std::io::{Read, Write};
use std::path::PathBuf;
use std::time::Duration;

use ipc_protocol::{brand, method};
use platform_services::endpoint::endpoint_names;
use serde_json::{Map, Value, json};

use message::{Ask, Framing, Message};
use run_file::Door;
use session::{Failed, Session};

/// An answer was written to the browser, whatever it said.
pub const EXIT_ANSWERED: u8 = 0;
/// Nothing could be answered: the input ended before a message, or the browser took no answer.
pub const EXIT_NOTHING_TO_ANSWER: u8 = 1;

/// How long the engine has to answer, from the connection to the answer: longer than the
/// extension's own wait (docs/phase-7-plan.md, section 4.11), so that the bridge's answer is
/// the engine's wherever the extension still listens, and bounded, so that no bridge process
/// outlives a silent engine for long.
pub const ANSWER_PATIENCE: Duration = Duration::from_secs(5);

/// The name of the bridge's own log, in the `logs` folder of the user's folders.
pub const LOG_FILE: &str = "bridge.log";

/// The most the log file may hold before it is started over, in bytes: a line a failure, and a
/// browser that asks every minute of an application that is not installed any more would fill
/// it otherwise.
const LOG_MOST_BYTES: u64 = 1024 * 1024;

/// How one run of the bridge is set up: what the program takes from its surroundings, so that
/// a test can give it surroundings of its own.
#[derive(Debug, Clone)]
pub struct Setup {
    /// The arguments the browser passed, after the program's name.
    pub arguments: Vec<String>,
    /// The identifier the engine's doors are named by: the product's
    /// ([`brand::IDENTIFIER`]); a test serves doors of an identifier of its own.
    pub identifier: String,
    /// The folder of the bridge's own program, where the file of a test run would be
    /// ([`run_file`]). `None` where the program does not know where it is.
    pub program_folder: Option<PathBuf>,
    /// The `logs` folder of the user's folders, for the bridge's own log. `None` where the
    /// folders are not known: the standard error then.
    pub logs_folder: Option<PathBuf>,
    /// How long the engine has to answer ([`ANSWER_PATIENCE`]).
    pub patience: Duration,
}

/// Runs the bridge once: reads the one message from `input`, writes the one answer to
/// `output`, and what there is to say to `errors` where the log is the standard error. Returns
/// the exit code.
pub fn run(setup: &Setup, input: &mut dyn Read, output: &mut dyn Write, errors: &mut dyn Write) -> u8 {
    let chosen = run_file::choose(setup.program_folder.as_deref());
    let log = if chosen.is_test_run() {
        Log::Stderr
    } else {
        setup
            .logs_folder
            .as_ref()
            .map_or(Log::Stderr, |folder| Log::File(folder.join(LOG_FILE)))
    };
    for note in &chosen.notes {
        log.line(errors, note);
    }

    let answer = match caller::check(&setup.arguments) {
        Err(reason) => {
            log.line(
                errors,
                "started by a caller this bridge was not built for: refused, and nothing was read",
            );
            refused(
                None,
                reason,
                "the caller is not an extension this bridge was built for",
            )
        }
        Ok(_caller) => match message::read(input) {
            Err(Framing::Ended) => {
                log.line(
                    errors,
                    "the input ended before a message: there is nothing to answer",
                );
                return EXIT_NOTHING_TO_ANSWER;
            }
            Err(Framing::TooLarge(length)) => refused(
                None,
                "message_too_large",
                &format!(
                    "a message is at most {} bytes, and the length said {length}",
                    message::MOST_BYTES
                ),
            ),
            Err(Framing::Short) => refused(None, "message_invalid", "the input ended inside the message"),
            Ok(bytes) => match message::parse(&bytes) {
                Err(refusal) => refused(refusal.id.as_deref(), refusal.reason, &refusal.message),
                Ok(message) => match &chosen.door {
                    Err(reason) => refused(
                        Some(&message.id),
                        reason,
                        "the file of a test run beside the program is no suffix of a run",
                    ),
                    Ok(door) => answer_through(setup, door, &message, &log, errors),
                },
            },
        },
    };
    match message::write(output, &answer) {
        Ok(()) => EXIT_ANSWERED,
        Err(error) => {
            log.line(
                errors,
                &format!("the answer could not be written to the browser: {error}"),
            );
            EXIT_NOTHING_TO_ANSWER
        }
    }
}

/// Names the door, opens one session with the engine on a runtime of the bridge's own, and
/// makes the engine's answer, or the failure to have one, into the answer for the browser.
fn answer_through(setup: &Setup, door: &Door, message: &Message, log: &Log, errors: &mut dyn Write) -> Value {
    let suffix = match door {
        Door::User => None,
        Door::Run(suffix) => Some(suffix.as_str()),
    };
    let names = match endpoint_names(&setup.identifier, suffix) {
        Ok(names) => names,
        Err(error) => {
            let failed = Failed::NotRunning(format!("the endpoint could not be named: {error}"));
            log.line(errors, &failed.message());
            return said_failure(message, &failed);
        }
    };
    let runtime = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
        Ok(runtime) => runtime,
        Err(error) => {
            let failed = Failed::NotRunning(format!("the runtime could not be started: {error}"));
            log.line(errors, &failed.message());
            return said_failure(message, &failed);
        }
    };
    let outcome = runtime.block_on(session::within(
        setup.patience,
        exchange(&names.browser, &message.ask),
    ));
    match outcome {
        Ok(fields) => said(message, fields),
        Err(failed) => {
            if failed.is_worth_a_line() {
                log.line(errors, &format!("{}: {}", failed.reason(), failed.message()));
            }
            said_failure(message, &failed)
        }
    }
}

/// The exchange with the engine for one message: the handshake, and the one request the
/// message stands for, built from its validated fields. What comes back is the fields of the
/// answer beyond `v`, `id` and `ok`.
async fn exchange(door: &str, ask: &Ask) -> Result<Value, Failed> {
    let mut session = Session::open(door).await?;
    let hello = session.handshake().await?;
    match ask {
        Ask::Ping => Ok(json!({ "running": true, "version": hello.engine_version })),
        Ask::Status => {
            let status = session.ask(method::BRIDGE_STATUS, Value::Null).await?;
            let mut fields = Map::new();
            fields.insert("running".to_owned(), Value::Bool(true));
            if let Value::Object(status) = status {
                fields.extend(status);
            }
            Ok(Value::Object(fields))
        }
        Ask::Capture(params) => {
            let params =
                serde_json::to_value(params).map_err(|error| Failed::NotRunning(error.to_string()))?;
            session.ask(method::BRIDGE_CAPTURE, params).await
        }
        Ask::AddUrls(params) => {
            let params =
                serde_json::to_value(params).map_err(|error| Failed::NotRunning(error.to_string()))?;
            session.ask(method::BRIDGE_ADD_URLS, params).await
        }
        Ask::OfferMedia(params) => {
            let params =
                serde_json::to_value(params).map_err(|error| Failed::NotRunning(error.to_string()))?;
            session.ask(method::BRIDGE_OFFER_MEDIA, params).await
        }
    }
}

/// An answer the engine gave: `v`, the id of the message, `ok: true`, and the engine's fields.
fn said(message: &Message, fields: Value) -> Value {
    let mut answer = Map::new();
    answer.insert("v".to_owned(), json!(message::VERSION));
    answer.insert("id".to_owned(), Value::String(message.id.clone()));
    answer.insert("ok".to_owned(), Value::Bool(true));
    if let Value::Object(fields) = fields {
        answer.extend(fields);
    }
    Value::Object(answer)
}

/// An answer without the engine's: `ok: true` still, since the message was one, with
/// `running: false` or `accepted: false` as the type of the message asks for, and the reason
/// (docs/api.md, section 2.2): `app_not_running`, `engine_refused` or `no_answer`.
fn said_failure(message: &Message, failed: &Failed) -> Value {
    let running = !matches!(failed, Failed::NotRunning(_));
    let fields = match message.ask {
        Ask::Ping | Ask::Status => {
            json!({ "running": running, "reason": failed.reason(), "message": failed.message() })
        }
        Ask::Capture(_) | Ask::AddUrls(_) | Ask::OfferMedia(_) => {
            json!({ "accepted": false, "reason": failed.reason(), "message": failed.message() })
        }
    };
    said(message, fields)
}

/// A refusal of the bridge's own: `ok: false`, the reason, and words that name what was wrong
/// and never a value of the message.
fn refused(id: Option<&str>, reason: &str, words: &str) -> Value {
    let mut answer = Map::new();
    answer.insert("v".to_owned(), json!(message::VERSION));
    if let Some(id) = id {
        answer.insert("id".to_owned(), Value::String(id.to_owned()));
    }
    answer.insert("ok".to_owned(), Value::Bool(false));
    answer.insert("reason".to_owned(), Value::String(reason.to_owned()));
    answer.insert("message".to_owned(), Value::String(words.to_owned()));
    Value::Object(answer)
}

/// Where the bridge's own lines go.
enum Log {
    /// The standard error: a test run, or a program that does not know the user's folders.
    Stderr,
    /// The bridge's own file in the `logs` folder of the user's folders.
    File(PathBuf),
}

impl Log {
    fn line(&self, errors: &mut dyn Write, text: &str) {
        let line = format!(
            "{}  {} {}  {text}\n",
            utc_stamp(std::time::SystemTime::now()),
            brand::BRIDGE_PROGRAM,
            env!("CARGO_PKG_VERSION")
        );
        match self {
            Self::Stderr => {
                let _ = errors.write_all(line.as_bytes());
            }
            Self::File(path) => {
                if append(path, &line).is_err() {
                    let _ = errors.write_all(line.as_bytes());
                }
            }
        }
    }
}

/// Appends a line to the log file, making its folder where it is missing, and starting the file
/// over where it has grown beyond [`LOG_MOST_BYTES`].
fn append(path: &std::path::Path, line: &str) -> std::io::Result<()> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let too_long = std::fs::metadata(path).is_ok_and(|metadata| metadata.len() > LOG_MOST_BYTES);
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(!too_long)
        .write(true)
        .truncate(too_long)
        .open(path)?;
    file.write_all(line.as_bytes())
}

/// A moment as `2026-12-21T02:59:04Z`, from the clock of the system, without a library for
/// dates: the civil date from the days since 1970, by the arithmetic of the proleptic Gregorian
/// calendar.
fn utc_stamp(moment: std::time::SystemTime) -> String {
    let seconds = moment
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    let (days, rest) = (seconds / 86_400, seconds % 86_400);
    let (hour, minute, second) = (rest / 3600, rest % 3600 / 60, rest % 60);
    let z = i64::try_from(days).unwrap_or(0) + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z.rem_euclid(146_097);
    let year_of_era = (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted_month + 2) / 5 + 1;
    let month = if shifted_month < 10 {
        shifted_month + 3
    } else {
        shifted_month - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, UNIX_EPOCH};

    use super::*;

    #[test]
    fn a_moment_is_written_as_a_date_and_a_time_of_the_utc_day() {
        let at = |seconds: u64| utc_stamp(UNIX_EPOCH + Duration::from_secs(seconds));
        assert_eq!(at(0), "1970-01-01T00:00:00Z");
        assert_eq!(at(951_782_400), "2000-02-29T00:00:00Z");
        assert_eq!(at(1_700_000_000), "2023-11-14T22:13:20Z");
        assert_eq!(at(1_766_282_344), "2025-12-21T01:59:04Z");
        assert_eq!(at(4_102_444_799), "2099-12-31T23:59:59Z");
    }

    #[test]
    fn the_log_file_is_appended_to_and_started_over_once_it_is_too_long() {
        let folder = test_support::scratch_dir();
        let path = folder.path().join("logs").join(LOG_FILE);
        let log = Log::File(path.clone());
        let mut errors = Vec::new();
        log.line(&mut errors, "first");
        log.line(&mut errors, "second");
        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!(text.lines().count(), 2);
        assert!(
            text.lines().all(|line| line.contains(brand::BRIDGE_PROGRAM)),
            "{text}"
        );
        assert!(text.ends_with("second\n"), "{text}");
        assert!(errors.is_empty());

        // Beyond the most, the next line starts the file over.
        let long = "x".repeat(usize::try_from(LOG_MOST_BYTES).unwrap() + 1);
        std::fs::write(&path, long).unwrap();
        log.line(&mut errors, "again");
        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!(text.lines().count(), 1);
        assert!(text.ends_with("again\n"), "{text}");
    }

    #[test]
    fn a_refusal_and_an_answer_carry_the_version_the_id_and_the_fields() {
        let refusal = refused(Some("b0f1c2"), "url_invalid", "item.url must be an address");
        assert_eq!(
            refusal,
            json!({ "v": 1, "id": "b0f1c2", "ok": false, "reason": "url_invalid", "message": "item.url must be an address" })
        );
        let without_id = refused(None, "caller_refused", "nobody");
        assert_eq!(without_id.get("id"), None);
        let message = Message {
            id: "p1".to_owned(),
            ask: Ask::Ping,
        };
        assert_eq!(
            said(&message, json!({ "running": true })),
            json!({ "v": 1, "id": "p1", "ok": true, "running": true })
        );
        let not_running = said_failure(&message, &Failed::NotRunning("no engine is running".to_owned()));
        assert_eq!(not_running["running"], false);
        assert_eq!(not_running["reason"], "app_not_running");
        let silent = said_failure(&message, &Failed::NoAnswer);
        assert_eq!(silent["running"], true);
        assert_eq!(silent["reason"], "no_answer");
    }
}
