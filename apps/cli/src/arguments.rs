//! The command line of the client, read by hand as the harness reads its own
//! (docs/phase-7-plan.md, section 4.5).
//!
//! ```text
//! packetloom-cli [--folders <folder>] [--json] <command> [arguments]
//! ```

use std::path::PathBuf;

use ipc_protocol::{
    AddOptions, AudioCodec, Container, DownloadState, ListParams, MediaConvertParams, MediaOperation,
    ShutdownMode, VideoCodec, limits,
};
use serde_json::Value;

/// The text printed for `--help`, and after a mistake in the command line.
pub const USAGE: &str = "\
Usage:
  packetloom-cli [--folders <folder>] [--json] <command> [arguments]
  packetloom-cli --help | --version

Commands:
  status                      The engine: its version, its protocol, its mode and its folders.
  list [options]              The downloads on record.
      --state <state>         Only downloads in this state; may be given more than once.
      --queue <id>            Only downloads of this queue, in the queue's order.
      --text <text>           Only downloads whose name or address holds this text.
      --offset <n>            Skip this many of the downloads that match.
      --length <n>            At most this many rows, up to 500. Without it, 100.
  add <url>... [options]      Puts downloads on record. `add -` reads the addresses from the
                              standard input, one a line.
      --folder <folder>       The folder the file goes into, as an absolute path.
      --name <file name>      The name of the file; for one address only.
      --queue <id>            The queue the downloads go into.
      --paused                On record as paused: nothing is fetched until `resume`.
  start <id>...               Starts downloads by hand, ahead of their queues.
  pause <id>...               Pauses downloads; what was fetched is kept.
  resume <id>...              Resumes paused or stopped downloads.
  stop <id>...                Stops downloads; they are left out of automatic starts.
  remove <id>... [--delete-file]
                              Takes downloads off the record; with --delete-file the file of
                              a completed download goes too.
  settings get                The settings, as JSON.
  settings set <json>         Changes the settings the JSON object names, and shows them all.
  queues list                 The queues, with their counts.
  queues start <id>...        Starts queues.
  queues stop <id>...         Stops queues.
  shutdown [--when-idle]      Ends the engine in order: now, or once nothing is at work.
  convert <id> <operation> [options]
                              Queues a job of FFmpeg on the file of a completed download: a
                              new file beside it, the file itself never changed.
      --remux <container>     Puts the picture and the sound into mp4, mkv or webm by stream
                              copy; subtitles, attachments and data streams are left out.
      --extract-audio         Takes the sound out by stream copy, into its codec's container.
      --audio <codec>         Encodes the sound to aac, opus, mp3 or flac.
      --video h264            Encodes the picture to H.264 with the encoder that works here.
      --split-chapters        One file a chapter, into a folder named after the file.
      --quality <n>           For --audio, kbit/s (32 to 512; 128 without); for --video, the
                              H.264 scale (0 to 51, lower is better; 23 without).
      --name <name>           The name of the output, or of the folder of a split.
  jobs                        The jobs queued or running, and the last that ended.
  job cancel <id>             Cancels a job: ended by force where it runs, taken out of the
                              line where it waits.
  stats [--follow <seconds>]  One sample of the resource monitor: what the engine's process
                              costs and what it is busy with. With --follow, a sample a
                              second for that many seconds (1 to 60), through the topic,
                              printed together once the seconds are over.
  request <method> [<json>]   Any request of the protocol, with its parameters as JSON.

Options:
  --folders <folder>          Reach the engine of a run that keeps to this folder, written as
                              the desktop program was given it (its diagnostic argument).
  --json                      Write the engine's answer as JSON, in one line, instead of text.

Exit codes: 0 answered; 1 refused, by the engine or by this program before the request was
sent; 2 no engine serves the endpoint, or it went before it answered. This program starts no
engine, and reads nothing but its arguments and, for `add -`, its standard input.
";

/// How many rows `list` asks for when it is not told.
pub const DEFAULT_LENGTH: u32 = 100;

/// One command line, read.
#[derive(Debug, Clone, PartialEq)]
pub struct Invocation {
    /// The folder of a run that keeps to one, whose engine is reached in place of the user's.
    pub folders: Option<PathBuf>,
    /// Whether the answer is written as JSON.
    pub json: bool,
    pub command: Command,
}

/// What the command line asks for.
#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    Help,
    Version,
    Status,
    List(ListParams),
    Add {
        addresses: Addresses,
        options: AddOptions,
    },
    /// `start`, `pause`, `resume` and `stop`: one request for the downloads named.
    Downloads {
        action: DownloadsAction,
        ids: Vec<u64>,
    },
    Remove {
        ids: Vec<u64>,
        delete_file: bool,
    },
    SettingsGet,
    SettingsSet(Value),
    QueuesList,
    /// `queues start` and `queues stop`.
    Queues {
        action: QueuesAction,
        ids: Vec<u64>,
    },
    Shutdown(ShutdownMode),
    /// `convert`: one job of FFmpeg on a completed download (Phase 9, subphase 9C).
    Convert(MediaConvertParams),
    /// `jobs`: the jobs queued or running, and the last that ended.
    Jobs,
    /// `job cancel <id>`.
    JobCancel(u64),
    /// `stats`: one sample of the resource monitor (Phase 10, subphase 10A), or, with
    /// `--follow <seconds>`, a sample a second for that long.
    Stats {
        follow_seconds: Option<u64>,
    },
    Request {
        method: String,
        params: Value,
    },
}

/// Where the addresses of `add` come from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Addresses {
    Given(Vec<String>),
    /// `add -`: from the standard input, one a line.
    FromInput,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DownloadsAction {
    Start,
    Pause,
    Resume,
    Stop,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueuesAction {
    Start,
    Stop,
}

/// Reads the words after the program's name.
///
/// # Errors
///
/// A sentence that says what is wrong, for the user; the usage is printed after it.
pub fn parse(words: impl Iterator<Item = String>) -> Result<Invocation, String> {
    // The two options of the program itself may stand anywhere; they are taken out first.
    let mut folders = None;
    let mut json = false;
    let mut rest = Vec::new();
    let mut words = words.peekable();
    while let Some(word) = words.next() {
        match word.as_str() {
            "--folders" => {
                let folder = words
                    .next()
                    .ok_or_else(|| "--folders needs a folder".to_owned())?;
                if folders.replace(PathBuf::from(folder)).is_some() {
                    return Err("--folders is given twice".to_owned());
                }
            }
            "--json" => json = true,
            _ => rest.push(word),
        }
    }
    let mut rest = rest.into_iter();
    let Some(first) = rest.next() else {
        return Err("a command is needed".to_owned());
    };
    let command = match first.as_str() {
        "--help" | "-h" | "help" => Command::Help,
        "--version" | "-V" | "version" => Command::Version,
        "status" => {
            nothing_more("status", rest)?;
            Command::Status
        }
        "list" => parse_list(rest)?,
        "add" => parse_add(rest)?,
        "start" => Command::Downloads {
            action: DownloadsAction::Start,
            ids: parse_ids("start", rest)?,
        },
        "pause" => Command::Downloads {
            action: DownloadsAction::Pause,
            ids: parse_ids("pause", rest)?,
        },
        "resume" => Command::Downloads {
            action: DownloadsAction::Resume,
            ids: parse_ids("resume", rest)?,
        },
        "stop" => Command::Downloads {
            action: DownloadsAction::Stop,
            ids: parse_ids("stop", rest)?,
        },
        "remove" => parse_remove(rest)?,
        "settings" => parse_settings(rest)?,
        "queues" => parse_queues(rest)?,
        "shutdown" => parse_shutdown(rest)?,
        "convert" => parse_convert(rest)?,
        "jobs" => {
            nothing_more("jobs", rest)?;
            Command::Jobs
        }
        "job" => parse_job(rest)?,
        "stats" => parse_stats(rest)?,
        "request" => parse_request(rest)?,
        other if other.starts_with('-') => return Err(format!("unknown option: {other}")),
        other => return Err(format!("unknown command: {other}")),
    };
    Ok(Invocation {
        folders,
        json,
        command,
    })
}

fn nothing_more(command: &str, mut rest: impl Iterator<Item = String>) -> Result<(), String> {
    match rest.next() {
        Some(extra) => Err(format!("{command} takes no `{extra}`")),
        None => Ok(()),
    }
}

/// The value after an option, or a mistake that names the option.
fn value_of(option: &str, rest: &mut impl Iterator<Item = String>) -> Result<String, String> {
    rest.next().ok_or_else(|| format!("{option} needs a value"))
}

/// A number after an option.
fn number_of<T: std::str::FromStr>(
    option: &str,
    rest: &mut impl Iterator<Item = String>,
) -> Result<T, String> {
    let value = value_of(option, rest)?;
    value
        .parse()
        .map_err(|_| format!("{option} needs a number, not `{value}`"))
}

fn parse_list(mut rest: impl Iterator<Item = String>) -> Result<Command, String> {
    let mut params = ListParams {
        states: None,
        text: None,
        sort: None,
        order: None,
        offset: None,
        length: DEFAULT_LENGTH,
        queue: None,
        category: None,
    };
    while let Some(word) = rest.next() {
        match word.as_str() {
            "--state" => {
                let state = value_of("--state", &mut rest)?;
                let state = DownloadState::ALL
                    .iter()
                    .copied()
                    .find(|known| known.as_str() == state)
                    .ok_or_else(|| {
                        let known: Vec<&str> =
                            DownloadState::ALL.iter().map(|state| state.as_str()).collect();
                        format!(
                            "`{state}` is no state of a download; the states are {}",
                            known.join(", ")
                        )
                    })?;
                params.states.get_or_insert_with(Vec::new).push(state);
            }
            "--queue" => params.queue = Some(number_of("--queue", &mut rest)?),
            "--text" => params.text = Some(value_of("--text", &mut rest)?),
            "--offset" => params.offset = Some(number_of("--offset", &mut rest)?),
            "--length" => {
                let length: u32 = number_of("--length", &mut rest)?;
                if length > limits::LIST_WINDOW {
                    return Err(format!("--length is at most {}", limits::LIST_WINDOW));
                }
                params.length = length;
            }
            other => return Err(format!("list takes no `{other}`")),
        }
    }
    Ok(Command::List(params))
}

fn parse_add(mut rest: impl Iterator<Item = String>) -> Result<Command, String> {
    let mut given = Vec::new();
    let mut from_input = false;
    let mut options = AddOptions {
        folder: None,
        file_name: None,
        digest: None,
        checksum_text: None,
        conflict_policy: None,
        referrer: None,
        size_cap: None,
        max_connections: None,
        priority: None,
        credentials: None,
        start_paused: None,
        again: None,
        queue: None,
        category: None,
        speed_limit: None,
    };
    while let Some(word) = rest.next() {
        match word.as_str() {
            "-" => from_input = true,
            "--folder" => options.folder = Some(value_of("--folder", &mut rest)?),
            "--name" => options.file_name = Some(value_of("--name", &mut rest)?),
            "--queue" => options.queue = Some(number_of("--queue", &mut rest)?),
            "--paused" => options.start_paused = Some(true),
            other if other.starts_with('-') => return Err(format!("add takes no `{other}`")),
            address => given.push(address.to_owned()),
        }
    }
    let addresses = match (from_input, given.is_empty()) {
        (true, true) => Addresses::FromInput,
        (true, false) => {
            return Err("add takes addresses, or `-` for the standard input, not both".to_owned());
        }
        (false, true) => return Err("add needs an address, or `-` for the standard input".to_owned()),
        (false, false) => Addresses::Given(given),
    };
    Ok(Command::Add { addresses, options })
}

/// The numbers of downloads or of queues: at least one, each a number.
fn parse_ids(command: &str, rest: impl Iterator<Item = String>) -> Result<Vec<u64>, String> {
    let mut ids = Vec::new();
    for word in rest {
        let id: u64 = word
            .parse()
            .map_err(|_| format!("{command} takes numbers of downloads, not `{word}`"))?;
        ids.push(id);
    }
    if ids.is_empty() {
        return Err(format!("{command} needs at least one number"));
    }
    Ok(ids)
}

fn parse_remove(rest: impl Iterator<Item = String>) -> Result<Command, String> {
    let mut delete_file = false;
    let mut words = Vec::new();
    for word in rest {
        if word == "--delete-file" {
            delete_file = true;
        } else {
            words.push(word);
        }
    }
    Ok(Command::Remove {
        ids: parse_ids("remove", words.into_iter())?,
        delete_file,
    })
}

fn parse_settings(mut rest: impl Iterator<Item = String>) -> Result<Command, String> {
    match rest.next().as_deref() {
        Some("get") => {
            nothing_more("settings get", rest)?;
            Ok(Command::SettingsGet)
        }
        Some("set") => {
            let patch = value_of("settings set", &mut rest)?;
            nothing_more("settings set", rest)?;
            let patch = json_object("settings set", &patch)?;
            Ok(Command::SettingsSet(patch))
        }
        Some(other) => Err(format!("settings takes `get` or `set`, not `{other}`")),
        None => Err("settings needs `get` or `set`".to_owned()),
    }
}

fn parse_queues(mut rest: impl Iterator<Item = String>) -> Result<Command, String> {
    match rest.next().as_deref() {
        Some("list") => {
            nothing_more("queues list", rest)?;
            Ok(Command::QueuesList)
        }
        Some("start") => Ok(Command::Queues {
            action: QueuesAction::Start,
            ids: parse_ids("queues start", rest)?,
        }),
        Some("stop") => Ok(Command::Queues {
            action: QueuesAction::Stop,
            ids: parse_ids("queues stop", rest)?,
        }),
        Some(other) => Err(format!("queues takes `list`, `start` or `stop`, not `{other}`")),
        None => Err("queues needs `list`, `start` or `stop`".to_owned()),
    }
}

fn parse_shutdown(rest: impl Iterator<Item = String>) -> Result<Command, String> {
    let mut mode = ShutdownMode::PauseAll;
    for word in rest {
        match word.as_str() {
            "--when-idle" => mode = ShutdownMode::WhenIdle,
            other => return Err(format!("shutdown takes no `{other}`")),
        }
    }
    Ok(Command::Shutdown(mode))
}

/// `convert <id> <one operation> [--quality <n>] [--name <name>]`: the parameters of
/// `media.convert`, judged as the protocol judges them before anything is sent.
fn parse_convert(mut rest: impl Iterator<Item = String>) -> Result<Command, String> {
    let id = rest
        .next()
        .ok_or_else(|| "convert needs the number of a download".to_owned())?;
    let download: u64 = id
        .parse()
        .map_err(|_| format!("convert needs the number of a download, not `{id}`"))?;
    let mut operation: Option<MediaOperation> = None;
    let mut container = None;
    let mut audio_codec = None;
    let mut video_codec = None;
    let mut quality = None;
    let mut output_name = None;
    let one = |chosen: MediaOperation, operation: &mut Option<MediaOperation>| -> Result<(), String> {
        if operation.replace(chosen).is_some() {
            return Err("convert takes one operation".to_owned());
        }
        Ok(())
    };
    while let Some(word) = rest.next() {
        match word.as_str() {
            "--remux" => {
                let name = value_of("--remux", &mut rest)?;
                container = Some(match name.as_str() {
                    "mp4" => Container::Mp4,
                    "mkv" => Container::Mkv,
                    "webm" => Container::Webm,
                    other => return Err(format!("--remux takes mp4, mkv or webm, not `{other}`")),
                });
                one(MediaOperation::Remux, &mut operation)?;
            }
            "--extract-audio" => one(MediaOperation::ExtractAudio, &mut operation)?,
            "--audio" => {
                let name = value_of("--audio", &mut rest)?;
                audio_codec = Some(match name.as_str() {
                    "aac" => AudioCodec::Aac,
                    "opus" => AudioCodec::Opus,
                    "mp3" => AudioCodec::Mp3,
                    "flac" => AudioCodec::Flac,
                    other => return Err(format!("--audio takes aac, opus, mp3 or flac, not `{other}`")),
                });
                one(MediaOperation::Convert, &mut operation)?;
            }
            "--video" => {
                let name = value_of("--video", &mut rest)?;
                if name != "h264" {
                    return Err(format!("--video takes h264, not `{name}`"));
                }
                video_codec = Some(VideoCodec::H264);
                one(MediaOperation::Convert, &mut operation)?;
            }
            "--split-chapters" => one(MediaOperation::SplitChapters, &mut operation)?,
            "--quality" => {
                let number = value_of("--quality", &mut rest)?;
                quality = Some(
                    number
                        .parse::<u32>()
                        .map_err(|_| format!("--quality needs a whole number, not `{number}`"))?,
                );
            }
            "--name" => output_name = Some(value_of("--name", &mut rest)?),
            other => return Err(format!("convert takes no `{other}`")),
        }
    }
    let Some(operation) = operation else {
        return Err(
            "convert needs one operation: --remux, --extract-audio, --audio, --video or --split-chapters"
                .to_owned(),
        );
    };
    let params = MediaConvertParams {
        download,
        operation,
        container,
        audio_codec,
        video_codec,
        quality,
        output_name,
    };
    params.validate().map_err(|refusal| refusal.message)?;
    Ok(Command::Convert(params))
}

fn parse_job(mut rest: impl Iterator<Item = String>) -> Result<Command, String> {
    match rest.next().as_deref() {
        Some("cancel") => {
            let ids = parse_ids("job cancel", rest)?;
            match ids.as_slice() {
                [id] => Ok(Command::JobCancel(*id)),
                _ => Err("job cancel takes the number of one job".to_owned()),
            }
        }
        Some(other) => Err(format!("job takes `cancel`, not `{other}`")),
        None => Err("job needs `cancel <id>`".to_owned()),
    }
}

/// The most seconds `stats --follow` runs for: a minute of samples.
pub const FOLLOW_SECONDS_MOST: u64 = 60;

fn parse_stats(mut rest: impl Iterator<Item = String>) -> Result<Command, String> {
    let mut follow_seconds = None;
    while let Some(word) = rest.next() {
        match word.as_str() {
            "--follow" => {
                let text = value_of("--follow", &mut rest)?;
                let seconds: u64 = text
                    .parse()
                    .map_err(|_| format!("--follow takes a number of seconds, not `{text}`"))?;
                if seconds == 0 || seconds > FOLLOW_SECONDS_MOST {
                    return Err(format!(
                        "--follow takes between 1 and {FOLLOW_SECONDS_MOST} seconds"
                    ));
                }
                follow_seconds = Some(seconds);
            }
            other => return Err(format!("stats takes no `{other}`")),
        }
    }
    Ok(Command::Stats { follow_seconds })
}

fn parse_request(mut rest: impl Iterator<Item = String>) -> Result<Command, String> {
    let method =
        value_of("request", &mut rest).map_err(|_| "request needs the name of a method".to_owned())?;
    let params = match rest.next() {
        Some(text) => serde_json::from_str(&text)
            .map_err(|error| format!("the parameters of the request are not JSON: {error}"))?,
        None => Value::Null,
    };
    nothing_more("request", rest)?;
    Ok(Command::Request { method, params })
}

/// A JSON object from the command line, for the patch of the settings.
fn json_object(what: &str, text: &str) -> Result<Value, String> {
    let value: Value =
        serde_json::from_str(text).map_err(|error| format!("{what} takes a JSON object: {error}"))?;
    if !value.is_object() {
        return Err(format!("{what} takes a JSON object"));
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(line: &str) -> Result<Invocation, String> {
        parse(line.split_whitespace().map(str::to_owned))
    }

    #[test]
    fn the_options_of_the_program_stand_anywhere() {
        let before = read("--json --folders a-run status").unwrap();
        let after = read("status --folders a-run --json").unwrap();
        assert_eq!(before, after);
        assert!(before.json);
        assert_eq!(before.folders.as_deref(), Some(std::path::Path::new("a-run")));
        assert_eq!(before.command, Command::Status);
        assert!(read("status --folders").is_err());
        assert!(read("--folders a --folders b status").is_err());
    }

    #[test]
    fn every_command_is_read_and_a_mistake_is_said() {
        assert_eq!(read("--help").unwrap().command, Command::Help);
        assert_eq!(read("--version").unwrap().command, Command::Version);
        let listed =
            read("list --state paused --state queued --queue 2 --text abc --offset 10 --length 50").unwrap();
        assert_eq!(
            listed.command,
            Command::List(ListParams {
                states: Some(vec![DownloadState::Paused, DownloadState::Queued]),
                text: Some("abc".to_owned()),
                sort: None,
                order: None,
                offset: Some(10),
                length: 50,
                queue: Some(2),
                category: None,
            })
        );
        assert!(
            read("list --state nowhere")
                .unwrap_err()
                .contains("no state of a download")
        );
        assert!(read("list --length 501").unwrap_err().contains("at most 500"));
        assert!(read("list --length x").is_err());

        let added = read("add http://a/one http://a/two --folder /tmp --queue 3 --paused").unwrap();
        match added.command {
            Command::Add { addresses, options } => {
                assert_eq!(
                    addresses,
                    Addresses::Given(vec!["http://a/one".to_owned(), "http://a/two".to_owned()])
                );
                assert_eq!(options.folder.as_deref(), Some("/tmp"));
                assert_eq!(options.queue, Some(3));
                assert_eq!(options.start_paused, Some(true));
                assert_eq!(options.file_name, None);
            }
            other => panic!("{other:?}"),
        }
        assert!(matches!(
            read("add - --name a.bin").unwrap().command,
            Command::Add {
                addresses: Addresses::FromInput,
                ..
            }
        ));
        assert!(read("add").is_err());
        assert!(read("add - http://a/one").is_err());
        assert!(read("add http://a/one --bogus").is_err());

        for (word, action) in [
            ("start", DownloadsAction::Start),
            ("pause", DownloadsAction::Pause),
            ("resume", DownloadsAction::Resume),
            ("stop", DownloadsAction::Stop),
        ] {
            assert_eq!(
                read(&format!("{word} 1 2 3")).unwrap().command,
                Command::Downloads {
                    action,
                    ids: vec![1, 2, 3]
                }
            );
            assert!(read(word).is_err());
            assert!(read(&format!("{word} one")).is_err());
        }
        assert_eq!(
            read("remove 4 --delete-file 5").unwrap().command,
            Command::Remove {
                ids: vec![4, 5],
                delete_file: true
            }
        );
        assert_eq!(
            read("remove 4").unwrap().command,
            Command::Remove {
                ids: vec![4],
                delete_file: false
            }
        );
        assert_eq!(read("settings get").unwrap().command, Command::SettingsGet);
        assert_eq!(
            read(r#"settings set {"engine":{"background":true}}"#)
                .unwrap()
                .command,
            Command::SettingsSet(serde_json::json!({ "engine": { "background": true } }))
        );
        assert!(read("settings set [1]").is_err());
        assert!(read("settings set {").is_err());
        assert!(read("settings").is_err());
        assert_eq!(read("queues list").unwrap().command, Command::QueuesList);
        assert_eq!(
            read("queues stop 1").unwrap().command,
            Command::Queues {
                action: QueuesAction::Stop,
                ids: vec![1]
            }
        );
        assert_eq!(
            read("shutdown").unwrap().command,
            Command::Shutdown(ShutdownMode::PauseAll)
        );
        assert_eq!(
            read("shutdown --when-idle").unwrap().command,
            Command::Shutdown(ShutdownMode::WhenIdle)
        );
        assert_eq!(
            read(r#"request engine.info"#).unwrap().command,
            Command::Request {
                method: "engine.info".to_owned(),
                params: Value::Null
            }
        );
        assert_eq!(
            read(r#"request downloads.counts {"a":1}"#).unwrap().command,
            Command::Request {
                method: "downloads.counts".to_owned(),
                params: serde_json::json!({ "a": 1 })
            }
        );
        assert!(read("request").is_err());
        assert!(read("request x {").is_err());
        assert!(read("").unwrap_err().contains("a command is needed"));
        assert!(read("dance").unwrap_err().contains("unknown command"));
        assert!(read("--dance").unwrap_err().contains("unknown option"));
        assert!(read("status now").unwrap_err().contains("takes no"));
    }

    /// The words of Phase 9 (subphase 9C): one operation of `convert` with what it takes,
    /// judged as the protocol judges it before anything is sent; `jobs`; `job cancel`.
    #[test]
    fn a_conversion_is_read_with_one_operation_and_the_jobs_are_asked_for() {
        let remux = read("convert 7 --remux mkv --name film.mkv").unwrap().command;
        assert_eq!(
            remux,
            Command::Convert(MediaConvertParams {
                download: 7,
                operation: MediaOperation::Remux,
                container: Some(Container::Mkv),
                audio_codec: None,
                video_codec: None,
                quality: None,
                output_name: Some("film.mkv".to_owned()),
            })
        );
        let audio = read("convert 7 --audio opus --quality 96").unwrap().command;
        assert!(matches!(
            audio,
            Command::Convert(MediaConvertParams {
                operation: MediaOperation::Convert,
                audio_codec: Some(AudioCodec::Opus),
                quality: Some(96),
                ..
            })
        ));
        let video = read("convert 7 --video h264").unwrap().command;
        assert!(matches!(
            video,
            Command::Convert(MediaConvertParams {
                video_codec: Some(VideoCodec::H264),
                quality: None,
                ..
            })
        ));
        assert!(matches!(
            read("convert 7 --extract-audio").unwrap().command,
            Command::Convert(MediaConvertParams {
                operation: MediaOperation::ExtractAudio,
                ..
            })
        ));
        assert!(matches!(
            read("convert 7 --split-chapters --name parts").unwrap().command,
            Command::Convert(MediaConvertParams {
                operation: MediaOperation::SplitChapters,
                ..
            })
        ));
        // What is refused before anything is sent: no operation, two of them, a quality the
        // operation does not take or beyond its scale, a container that is none, a name that
        // is a path.
        assert!(read("convert 7").unwrap_err().contains("one operation"));
        assert!(
            read("convert 7 --remux mkv --extract-audio")
                .unwrap_err()
                .contains("one operation")
        );
        assert!(
            read("convert 7 --remux avi")
                .unwrap_err()
                .contains("mp4, mkv or webm")
        );
        assert!(
            read("convert 7 --remux mkv --quality 3")
                .unwrap_err()
                .contains("quality")
        );
        assert!(
            read("convert 7 --audio flac --quality 128")
                .unwrap_err()
                .contains("flac")
        );
        assert!(
            read("convert 7 --video h264 --quality 52")
                .unwrap_err()
                .contains("51")
        );
        assert!(read("convert 7 --audio aac --name a/b.m4a").is_err());
        assert!(read("convert x --remux mkv").is_err());
        // A name is judged by the protocol's rules before anything is sent: a drive's
        // prefix, which would replace the folder on Windows, is refused here (the audit of
        // 9C, B1); the engine refuses what the file system reserves (`NUL.mkv`) itself.
        assert!(
            read("convert 7 --remux mkv --name C:film.mkv")
                .unwrap_err()
                .contains("colon")
        );
        assert!(read("convert 7 --remux mkv --name film.mkv.").is_err());
        assert!(read("convert 7 --remux mkv --name NUL.mkv").is_ok());
        assert!(
            read("convert 7 --remux mkv --bogus")
                .unwrap_err()
                .contains("bogus")
        );
        assert_eq!(read("jobs").unwrap().command, Command::Jobs);
        assert!(read("jobs 1").is_err());
        // The resource monitor (Phase 10, subphase 10A).
        assert_eq!(
            read("stats").unwrap().command,
            Command::Stats { follow_seconds: None }
        );
        assert_eq!(
            read("stats --follow 5").unwrap().command,
            Command::Stats {
                follow_seconds: Some(5)
            }
        );
        assert!(read("stats --follow 0").unwrap_err().contains("between 1 and 60"));
        assert!(
            read("stats --follow 61")
                .unwrap_err()
                .contains("between 1 and 60")
        );
        assert!(read("stats --follow soon").unwrap_err().contains("seconds"));
        assert!(read("stats --follow").is_err());
        assert!(read("stats now").unwrap_err().contains("now"));
        assert_eq!(read("job cancel 12").unwrap().command, Command::JobCancel(12));
        assert!(read("job cancel 1 2").unwrap_err().contains("one job"));
        assert!(read("job").is_err());
        assert!(read("job start 1").is_err());
    }
}
