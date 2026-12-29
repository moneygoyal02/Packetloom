//! What each command asks the engine, and how the answer is written.

use std::io::BufRead;

use ipc_protocol::{
    AddBatchParams, AddBatchResult, AddParams, BatchItem, BrowserName, DownloadOrigin, DownloadSummary,
    EngineInfo, IdParams, IdsParams, IdsResult, ListResult, MediaJob, MediaJobsResult, QueuesResult,
    RemoveParams, ShutdownParams, ShutdownResult, StatsSample, Topic, TopicsParams, event, limits, method,
};
use serde_json::{Value, json};

use crate::arguments::{Addresses, Command, DownloadsAction, QueuesAction};
use crate::session::Session;
use crate::text::{Table, count, size};
use crate::{Answer, EXIT_OK, EXIT_REFUSED, Failure};

/// Reads what the command needs of the standard input: the addresses of `add -`, one a line,
/// lines of nothing passed over. Every other command reads nothing.
pub(crate) fn read_input(command: Command, input: &mut dyn BufRead) -> Result<Command, Failure> {
    let Command::Add {
        addresses: Addresses::FromInput,
        options,
    } = command
    else {
        return Ok(command);
    };
    let mut addresses = Vec::new();
    for line in input.lines() {
        let line =
            line.map_err(|error| Failure::Mistake(format!("the standard input could not be read: {error}")))?;
        let address = line.trim();
        if address.is_empty() {
            continue;
        }
        if addresses.len() == limits::MANY {
            return Err(Failure::Mistake(format!(
                "add takes at most {} addresses at once",
                count(limits::MANY as u64)
            )));
        }
        addresses.push(address.to_owned());
    }
    if addresses.is_empty() {
        return Err(Failure::Mistake("the standard input held no address".to_owned()));
    }
    Ok(Command::Add {
        addresses: Addresses::Given(addresses),
        options,
    })
}

/// Carries one command out over a session whose handshake went through.
pub(crate) async fn carry_out(session: &mut Session, command: Command) -> Result<Answer, Failure> {
    match command {
        Command::Help | Command::Version => Err(Failure::Mistake("nothing to ask".to_owned())),
        Command::Status => status(session).await,
        Command::List(params) => {
            let params = encode(&params)?;
            let result = session.ask(method::DOWNLOADS_LIST, params).await?;
            let list: ListResult = decode(&result)?;
            Ok(Answer::plain(list_text(&list), result))
        }
        Command::Add { addresses, options } => add(session, addresses, options).await,
        Command::Downloads { action, ids } => {
            let method_name = match action {
                DownloadsAction::Start => method::DOWNLOADS_START,
                DownloadsAction::Pause => method::DOWNLOADS_PAUSE,
                DownloadsAction::Resume => method::DOWNLOADS_RESUME,
                DownloadsAction::Stop => method::DOWNLOADS_STOP,
            };
            let result = session.ask(method_name, encode(&IdsParams { ids })?).await?;
            ids_answer(result, "download")
        }
        Command::Remove { ids, delete_file } => {
            let params = encode(&RemoveParams { ids, delete_file })?;
            let result = session.ask(method::DOWNLOADS_REMOVE, params).await?;
            ids_answer(result, "download")
        }
        Command::SettingsGet => {
            let result = session.ask(method::SETTINGS_GET, Value::Null).await?;
            Ok(Answer::plain(pretty(&result), result))
        }
        Command::SettingsSet(patch) => {
            let result = session.ask(method::SETTINGS_SET, patch).await?;
            Ok(Answer::plain(pretty(&result), result))
        }
        Command::QueuesList => {
            let result = session.ask(method::QUEUES_LIST, Value::Null).await?;
            let queues: QueuesResult = decode(&result)?;
            Ok(Answer::plain(queues_text(&queues), result))
        }
        Command::Queues { action, ids } => {
            let method_name = match action {
                QueuesAction::Start => method::QUEUES_START,
                QueuesAction::Stop => method::QUEUES_STOP,
            };
            let result = session.ask(method_name, encode(&IdsParams { ids })?).await?;
            ids_answer(result, "queue")
        }
        Command::Shutdown(mode) => {
            let result = session
                .ask(method::ENGINE_SHUTDOWN, encode(&ShutdownParams { mode })?)
                .await?;
            let taken: ShutdownResult = decode(&result)?;
            let text = match taken.mode {
                ipc_protocol::ShutdownMode::PauseAll => {
                    "the engine ends in order now: what is at work is queued again for its next start\n"
                }
                ipc_protocol::ShutdownMode::WhenIdle => "the engine ends in order once nothing is at work\n",
            };
            Ok(Answer::plain(text.to_owned(), result))
        }
        // The jobs of FFmpeg (Phase 9, subphase 9C; docs/phase-9-plan.md, section 4.8).
        Command::Convert(params) => {
            let result = session.ask(method::MEDIA_CONVERT, encode(&params)?).await?;
            let job: MediaJob = decode(&result)?;
            Ok(Answer::plain(
                format!("queued as job {}: {}\n", job.id, job_text(&job)),
                result,
            ))
        }
        Command::Jobs => {
            let result = session.ask(method::MEDIA_JOBS_LIST, Value::Null).await?;
            let jobs: MediaJobsResult = decode(&result)?;
            Ok(Answer::plain(jobs_text(&jobs), result))
        }
        Command::JobCancel(id) => {
            let result = session
                .ask(method::MEDIA_JOB_CANCEL, encode(&IdParams { id })?)
                .await?;
            let job: MediaJob = decode(&result)?;
            Ok(Answer::plain(
                format!("job {}: {}\n", job.id, job_text(&job)),
                result,
            ))
        }
        // The resource monitor (Phase 10, subphase 10A; docs/phase-10-plan.md, section 4.1):
        // one sample of the moment, or, followed, one a second through the topic `stats`,
        // which the session leaves again at the end.
        Command::Stats { follow_seconds } => match follow_seconds {
            None => {
                let result = session.ask(method::STATS_GET, Value::Null).await?;
                let sample: StatsSample = decode(&result)?;
                Ok(Answer::plain(stats_text(&sample), result))
            }
            Some(seconds) => {
                let topics = encode(&TopicsParams {
                    topics: vec![Topic::Stats],
                })?;
                let _ = session.ask(method::EVENTS_SUBSCRIBE, topics.clone()).await?;
                let samples = session
                    .follow(event::ENGINE_STATS, std::time::Duration::from_secs(seconds))
                    .await;
                let _ = session.ask(method::EVENTS_UNSUBSCRIBE, topics).await;
                let samples = samples?;
                let mut text = String::new();
                let mut rows = Vec::with_capacity(samples.len());
                for value in samples {
                    let sample: StatsSample = decode(&value)?;
                    text.push_str(&stats_text(&sample));
                    rows.push(value);
                }
                if rows.is_empty() {
                    text.push_str(
                        "no sample came: the engine sends one a second to whoever follows the monitor\n",
                    );
                }
                Ok(Answer::plain(text, Value::Array(rows)))
            }
        },
        Command::Request { method, params } => {
            let result = session.ask(&method, params).await?;
            Ok(Answer::plain(pretty(&result), result))
        }
    }
}

/// One sample on a line: the processor share where the sample has one, the private memory,
/// what arrives over the downloads, the pool, the connections, the downloads at work and
/// waiting, the jobs, and the threads and tasks of the runtime.
fn stats_text(sample: &StatsSample) -> String {
    let processor = match sample.processor_tenths {
        Some(tenths) => format!("{}.{} %", tenths / 10, tenths % 10),
        None => "- %".to_owned(),
    };
    let memory = match sample.private_bytes {
        Some(bytes) => size(bytes),
        None => "-".to_owned(),
    };
    format!(
        "processor {processor}  memory {memory}  network {}/s  pool {}/{} blocks  connections {}  downloads {} at work, {} waiting  jobs {}  threads {}  tasks {}  gpu {}\n",
        size(sample.network_bytes_per_second),
        sample.pool_blocks_in_use,
        sample.pool_blocks_capacity,
        sample.connections,
        sample.downloads_active,
        sample.downloads_waiting,
        sample.jobs_active,
        sample.worker_threads,
        sample.tasks_alive,
        match sample.gpu {
            ipc_protocol::GpuUse::Unavailable => "unavailable",
        },
    )
}

/// One job on a line: its kind and its state, its download, its percentage where it has one,
/// its output once it is there, and why it failed.
fn job_text(job: &MediaJob) -> String {
    let mut text = format!("{} {}", job.kind, job.state);
    if let Some(download) = job.download {
        text.push_str(&format!(", download {download}"));
    }
    if let Some(percent) = job.percent {
        text.push_str(&format!(", {percent} %"));
    }
    if let Some(output) = &job.output {
        text.push_str(&format!(" -> {output}"));
    }
    if let Some(error) = &job.error {
        text.push_str(&format!(" ({}: {})", error.code, error.message));
    }
    text
}

/// `jobs`: the queued and the running ones, then those that ended, one a line.
fn jobs_text(jobs: &MediaJobsResult) -> String {
    if jobs.jobs.is_empty() {
        return "no job is queued or running, and none has ended yet\n".to_owned();
    }
    let mut text = String::new();
    for job in &jobs.jobs {
        text.push_str(&format!("{:>6}  {}\n", job.id, job_text(job)));
    }
    text
}

impl Answer {
    fn plain(text: String, json: Value) -> Self {
        Self {
            text,
            json,
            exit: EXIT_OK,
        }
    }
}

fn encode<T: serde::Serialize>(params: &T) -> Result<Value, Failure> {
    serde_json::to_value(params)
        .map_err(|error| Failure::Mistake(format!("the request could not be encoded: {error}")))
}

fn decode<T: serde::de::DeserializeOwned>(result: &Value) -> Result<T, Failure> {
    serde_json::from_value(result.clone()).map_err(|error| {
        Failure::Refused(ipc_protocol::ErrorBody::new(
            ipc_protocol::ErrorCode::Internal,
            format!("the engine's answer could not be read: {error}"),
        ))
    })
}

/// A JSON value for a person: indented, with a line break at its end.
fn pretty(value: &Value) -> String {
    let mut text = serde_json::to_string_pretty(value).unwrap_or_default();
    text.push('\n');
    text
}

/// `status`: what the handshake answered, and `engine.info`.
async fn status(session: &mut Session) -> Result<Answer, Failure> {
    let result = session.ask(method::ENGINE_INFO, Value::Null).await?;
    let info: EngineInfo = decode(&result)?;
    let hello = session
        .hello()
        .cloned()
        .ok_or_else(|| Failure::Mistake("the handshake was not made".to_owned()))?;
    let mode = info.mode.map_or_else(
        || "none (this engine runs no downloads)".to_owned(),
        |mode| mode.to_string(),
    );
    let limit = info
        .speed_limit
        .map_or_else(|| "none".to_owned(), |limit| format!("{} a second", size(limit)));
    let capabilities: Vec<String> = hello
        .capabilities
        .iter()
        .map(|capability| {
            serde_json::to_value(capability)
                .ok()
                .and_then(|value| value.as_str().map(str::to_owned))
                .unwrap_or_default()
        })
        .collect();
    let mut text = format!(
        "Engine: version {}, protocol {}; mode {mode}; limit {limit}\n",
        hello.engine_version, hello.protocol
    );
    text.push_str(&format!("Capabilities: {}\n", capabilities.join(", ")));
    text.push_str(&format!("Data folder: {}\n", info.paths.data_dir));
    text.push_str(&format!("Database: {}\n", info.paths.database_file));
    text.push_str(&format!("Logs: {}\n", info.paths.logs_dir));
    if let Some(moved) = &info.database_moved_aside {
        text.push_str(&format!(
            "The database of the run before was moved aside: {moved}\n"
        ));
    }
    if let Some(restored) = &info.database_restored {
        match (&restored.problem, &restored.replaced) {
            (Some(problem), _) => text.push_str(&format!(
                "The snapshot {} was not put in the database's place: {problem}\n",
                restored.snapshot
            )),
            (None, Some(replaced)) => text.push_str(&format!(
                "The snapshot {} was put in the database's place; the database of before is at {replaced}\n",
                restored.snapshot
            )),
            (None, None) => text.push_str(&format!(
                "The snapshot {} was put in the database's place; there was no database to move aside\n",
                restored.snapshot
            )),
        }
    }
    Ok(Answer::plain(
        text,
        json!({ "hello": encode(&hello)?, "info": result }),
    ))
}

/// `add`: one address is one request, several are a batch. The batch is answered address by
/// address; the exit code is a refusal only when every address was refused.
async fn add(
    session: &mut Session,
    addresses: Addresses,
    options: ipc_protocol::AddOptions,
) -> Result<Answer, Failure> {
    let Addresses::Given(urls) = addresses else {
        return Err(Failure::Mistake("the addresses were not read".to_owned()));
    };
    let options = Some(options);
    if urls.len() == 1 {
        let url = urls.into_iter().next().unwrap_or_default();
        let params = encode(&AddParams { url, options })?;
        let result = session.ask(method::DOWNLOADS_ADD, params).await?;
        let added: DownloadSummary = decode(&result)?;
        return Ok(Answer::plain(
            format!("added  {}\n", summary_line(&added)),
            result,
        ));
    }
    let params = encode(&AddBatchParams {
        urls: urls.clone(),
        options,
        check_only: None,
    })?;
    let result = session.ask(method::DOWNLOADS_ADD_BATCH, params).await?;
    let batch: AddBatchResult = decode(&result)?;
    let mut text = String::new();
    let mut added = 0;
    for (item, url) in batch.items.iter().zip(&urls) {
        match item {
            BatchItem::Added { download } => {
                added += 1;
                text.push_str(&format!("added    {}\n", summary_line(download)));
            }
            BatchItem::Accepted => text.push_str(&format!("accepted {url}\n")),
            BatchItem::Refused { error } => {
                text.push_str(&format!("refused  {url}: {} ({})\n", error.message, error.code));
            }
        }
    }
    let exit = if added == 0 && !batch.items.is_empty() {
        EXIT_REFUSED
    } else {
        EXIT_OK
    };
    Ok(Answer {
        text,
        json: result,
        exit,
    })
}

/// One download as a line: its number, its state and its name.
fn summary_line(download: &DownloadSummary) -> String {
    format!(
        "{}  {}  {}",
        download.id,
        download.state,
        download.file_name.as_deref().unwrap_or(&download.url)
    )
}

/// The answer to a command for many: what was accepted and what was refused, each by its
/// number. A refusal of every one is a refusal.
fn ids_answer(result: Value, noun: &str) -> Result<Answer, Failure> {
    let outcome: IdsResult = decode(&result)?;
    let mut text = String::new();
    if !outcome.accepted.is_empty() {
        let numbers: Vec<String> = outcome.accepted.iter().map(u64::to_string).collect();
        let plural = if outcome.accepted.len() == 1 { "" } else { "s" };
        text.push_str(&format!(
            "accepted {} {noun}{plural}: {}\n",
            outcome.accepted.len(),
            numbers.join(", ")
        ));
    }
    for refused in &outcome.refused {
        text.push_str(&format!(
            "refused {noun} {}: {} ({})\n",
            refused.id, refused.error.message, refused.error.code
        ));
    }
    let exit = if outcome.accepted.is_empty() && !outcome.refused.is_empty() {
        EXIT_REFUSED
    } else {
        EXIT_OK
    };
    Ok(Answer {
        text,
        json: result,
        exit,
    })
}

/// Where a download came from, for the table: `-` for one the user added; the browser that
/// handed it over, with `+session` where it goes with the browser's session (Phase 8,
/// subphase 8B). That it does is all that is said of the session.
fn origin_text(origin: Option<&DownloadOrigin>) -> String {
    match origin {
        None => "-".to_owned(),
        Some(DownloadOrigin::Browser { browser, session }) => {
            let browser = browser.map_or("browser", BrowserName::as_str);
            if *session == Some(true) {
                format!("{browser}+session")
            } else {
                browser.to_owned()
            }
        }
    }
}

fn list_text(list: &ListResult) -> String {
    let mut table = Table::new(vec![
        ("id", true),
        ("state", false),
        ("done", true),
        ("size", true),
        ("from", false),
        ("name", false),
    ]);
    for row in &list.rows {
        table.row(vec![
            row.id.to_string(),
            row.state.to_string(),
            size(row.downloaded_size),
            row.total_size.map_or_else(|| "-".to_owned(), size),
            origin_text(row.origin.as_ref()),
            row.file_name.clone().unwrap_or_else(|| row.url.clone()),
        ]);
    }
    let mut text = if list.rows.is_empty() {
        String::new()
    } else {
        table.render()
    };
    text.push_str(&format!(
        "{} of {} matching\n",
        count(list.rows.len() as u64),
        count(list.matching)
    ));
    text
}

fn queues_text(queues: &QueuesResult) -> String {
    let mut table = Table::new(vec![
        ("id", true),
        ("name", false),
        ("state", false),
        ("enabled", false),
        ("at once", true),
        ("waiting", true),
        ("active", true),
        ("all", true),
    ]);
    for queue in &queues.queues {
        table.row(vec![
            queue.id.to_string(),
            queue.name.clone(),
            if queue.running { "running" } else { "idle" }.to_owned(),
            if queue.enabled { "yes" } else { "no" }.to_owned(),
            queue.max_active.to_string(),
            count(queue.counts.waiting),
            count(queue.counts.active),
            count(queue.counts.all),
        ]);
    }
    table.render()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn where_a_download_came_from_is_one_word_and_says_nothing_of_the_session_but_that_it_is_there() {
        assert_eq!(origin_text(None), "-");
        assert_eq!(
            origin_text(Some(&DownloadOrigin::Browser {
                browser: Some(BrowserName::Edge),
                session: None,
            })),
            "edge"
        );
        assert_eq!(
            origin_text(Some(&DownloadOrigin::Browser {
                browser: Some(BrowserName::Firefox),
                session: Some(true),
            })),
            "firefox+session"
        );
        assert_eq!(
            origin_text(Some(&DownloadOrigin::Browser {
                browser: None,
                session: Some(false),
            })),
            "browser"
        );
    }
}
