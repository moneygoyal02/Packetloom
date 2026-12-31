//! The soak (Phase 11, subphase 11H; docs/phase-11-plan.md, sections 4.6 and 9): the engine
//! process, as the desktop program starts it, kept at work for hours on the service's load and
//! the faults of the test server, and judged at the end on three things: its memory, read every
//! minute by the resource monitor, is flat over the last three quarters of the run; every file
//! that completed is the server's, byte for byte; and every download came to rest within its
//! round's patience, its retries bounded by the progress they make.
//!
//! The run is in rounds, one every `--round-minutes`: a thousand small downloads (or
//! `--downloads`) are put on record at once, half of the rounds from a server that answers
//! whole and at full speed, the other half under faults in four parts, a quarter of the
//! round each: a link that keeps breaking (`/cut/<bytes>`, every answer cut after that many
//! bytes, so that the download goes on with ranges and retries), a server that holds one
//! connection at a time and resets every other (`--max-connections 1 --beyond reset`, so that
//! a download whose connection meets another's is reset, waits its backoff and comes again,
//! and finds the server free as often as not: the files are small and the server fast, so
//! that the retries stay few and bounded, as the plan asks), a slow one (`/slow`, a mebibyte
//! a second), and the plain server. The downloads
//! of a round are judged when every one is at rest, their files compared with the servers'
//! own digest, and removed with their files before the next round, so that the disk holds one
//! round at a time and the record is the engine's to keep. Between rounds the engine idles,
//! as it does between a user's downloads.
//!
//! Nothing here reaches another machine: the servers are the test server on the loopback
//! interface, in processes of their own. The folders of a run keep to `target/tmp/soak` and
//! are removed at the end, as the plan's section 8 asks; a run that fails keeps them, and says
//! where.
//!
//! ```text
//! cargo xtask soak [--minutes <n>] [--round-minutes <n>] [--downloads <n>] [--size <bytes>]
//!                  [--seed <n>] [--skip-build] [--results <file>]
//! ```

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::killloop::service::Service;
use crate::killloop::{Folders, Server, programs};

const USAGE: &str = "\
usage: cargo xtask soak [--minutes <n>] [--round-minutes <n>] [--downloads <n>] [--size <bytes>]
                        [--seed <n>] [--skip-build] [--results <file>]

--minutes <n>        how long the run lasts. 240 without it: the four hours of the plan
--round-minutes <n>  one round of downloads every so many minutes. 10 without it
--downloads <n>      the downloads of one round. 1000 without it
--size <bytes>       the size of the file every download fetches. 131072 without it
--seed <n>           the seed of the servers' files. 11 without it
--skip-build         use the programs as they were last built
--results <file>     write the samples of the monitor, one a minute, and the summary to this file";

const MIB: u64 = 1024 * 1024;

/// What the memory of the engine may move by, from the least to the most of the samples of the
/// last three quarters of the run, and still count as flat (docs/phase-11-plan.md, section 9:
/// "flat within 5 MB over the last three hours" of four).
const FLAT_WITHIN: u64 = 5 * MIB;

/// How long a round may take to come to rest, whatever its faults: the plan's bound on the
/// retries, which double their wait on every failure without progress up to a minute.
const ROUND_PATIENCE: Duration = Duration::from_secs(900);

/// How often the counts of the downloads are asked for while a round is at work.
const COUNTED_EVERY: Duration = Duration::from_secs(2);

/// How often the monitor is read.
const SAMPLED_EVERY: Duration = Duration::from_secs(60);

/// How many downloads one request puts on record or removes: the protocol's limit.
const BATCH: usize = 1000;

/// What the run was told.
struct Options {
    minutes: u64,
    round_minutes: u64,
    downloads: usize,
    size: u64,
    seed: u64,
    skip_build: bool,
    results: Option<PathBuf>,
}

fn options(arguments: &[String]) -> Result<Options, String> {
    let mut options = Options {
        minutes: 240,
        round_minutes: 10,
        downloads: 1000,
        size: 128 * 1024,
        seed: 11,
        skip_build: false,
        results: None,
    };
    let number = |name: &str, text: &str| -> Result<u64, String> {
        text.parse::<u64>()
            .ok()
            .filter(|number| *number > 0)
            .ok_or_else(|| format!("{name} needs a whole number above zero, not `{text}`"))
    };
    let mut words = arguments.iter();
    while let Some(word) = words.next() {
        let mut value = |name: &str| -> Result<&String, String> {
            words
                .next()
                .ok_or_else(|| format!("{name} needs a value\n\n{USAGE}"))
        };
        match word.as_str() {
            "--minutes" => options.minutes = number(word, value(word)?)?,
            "--round-minutes" => options.round_minutes = number(word, value(word)?)?,
            "--downloads" => {
                let count = number(word, value(word)?)?;
                options.downloads = usize::try_from(count.min(BATCH as u64)).unwrap_or(BATCH);
            }
            "--size" => options.size = number(word, value(word)?)?,
            "--seed" => options.seed = number(word, value(word)?)?,
            "--skip-build" => options.skip_build = true,
            "--results" => options.results = Some(PathBuf::from(value(word)?)),
            other => return Err(format!("unknown option `{other}`\n\n{USAGE}")),
        }
    }
    Ok(options)
}

/// One reading of the monitor.
#[derive(Debug, Clone, Copy)]
struct Sample {
    at: Duration,
    private: Option<u64>,
    private_peak: Option<u64>,
    processor_ms: Option<u64>,
    written: Option<u64>,
    tasks_alive: u64,
    downloads_active: u64,
    round: u64,
}

/// The kind of a round: whole and fast, or under the faults.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Plain,
    Faults,
}

/// What one round came to.
struct Round {
    number: u64,
    kind: Kind,
    downloads: usize,
    /// How long from the first put on record to the last at rest.
    took: Duration,
    /// The downloads that came to rest completed, and those that did not.
    completed: usize,
    not_completed: Vec<(u64, String)>,
    /// The files that were not the server's.
    wrong_files: Vec<String>,
}

/// The two servers of the run: the whole and fast one, and the one that holds fewer
/// connections than the engine has places and resets the rest.
struct Servers {
    plain: Server,
    faulty: Server,
}

/// Everything one run holds.
struct Soak<'a> {
    repository: &'a Path,
    scratch: PathBuf,
    /// The test server's program, whose `check` judges the files.
    server_program: PathBuf,
    folders: Folders,
    servers: Servers,
    options: &'a Options,
    samples: Vec<Sample>,
    rounds: Vec<Round>,
    report: String,
    began: Instant,
    last_sample: Option<Instant>,
}

pub fn run(repository: &Path, arguments: &[String]) -> Result<(), String> {
    let options = options(arguments)?;
    let programs = programs(repository, false, false, options.skip_build)?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    let scratch = repository
        .join("target")
        .join("tmp")
        .join("soak")
        .join(stamp.to_string());
    let folders = Folders::of_a_run(&scratch);
    folders.make()?;
    let size = options.size.to_string();
    let plain = Server::start_with(
        &programs.server,
        repository,
        vec![
            "serve".to_owned(),
            "--size".to_owned(),
            size.clone(),
            "--seed".to_owned(),
            options.seed.to_string(),
            "--validators".to_owned(),
            "strong".to_owned(),
            "--threads".to_owned(),
            "4".to_owned(),
        ],
    )?;
    let faulty = Server::start_with(
        &programs.server,
        repository,
        vec![
            "serve".to_owned(),
            "--size".to_owned(),
            size,
            "--seed".to_owned(),
            (options.seed + 1).to_string(),
            "--validators".to_owned(),
            "strong".to_owned(),
            "--max-connections".to_owned(),
            "1".to_owned(),
            "--beyond".to_owned(),
            "reset".to_owned(),
        ],
    )?;
    let mut soak = Soak {
        repository,
        scratch: scratch.clone(),
        server_program: programs.server.clone(),
        folders,
        servers: Servers { plain, faulty },
        options: &options,
        samples: Vec::new(),
        rounds: Vec::new(),
        report: String::new(),
        began: Instant::now(),
        last_sample: None,
    };
    soak.say(&format!(
        "soak: {} minutes, a round of {} downloads of {} bytes every {} minutes, in {}",
        options.minutes,
        options.downloads,
        options.size,
        options.round_minutes,
        scratch.display()
    ));
    let outcome = soak.run(&programs.plain);
    let judged = match &outcome {
        Ok(()) => soak.judge(),
        Err(error) => {
            soak.say(&format!("the run did not reach its end: {error}"));
            Err(error.clone())
        }
    };
    if let Some(results) = &options.results {
        let mut text = String::new();
        let _ = writeln!(
            text,
            "elapsed_s,round,private_bytes,private_peak_bytes,processor_ms,written_bytes,tasks_alive,downloads_active"
        );
        for sample in &soak.samples {
            let _ = writeln!(
                text,
                "{},{},{},{},{},{},{},{}",
                sample.at.as_secs(),
                sample.round,
                number_or_empty(sample.private),
                number_or_empty(sample.private_peak),
                number_or_empty(sample.processor_ms),
                number_or_empty(sample.written),
                sample.tasks_alive,
                sample.downloads_active
            );
        }
        let _ = writeln!(text);
        text.push_str(&soak.report);
        std::fs::write(results, text)
            .map_err(|error| format!("{} could not be written: {error}", results.display()))?;
    }
    match judged {
        Ok(()) => {
            std::fs::remove_dir_all(&scratch)
                .map_err(|error| format!("{} could not be removed: {error}", scratch.display()))?;
            Ok(())
        }
        Err(error) => {
            println!("the folders of the run are kept: {}", scratch.display());
            Err(error)
        }
    }
}

fn number_or_empty(number: Option<u64>) -> String {
    number.map(|number| number.to_string()).unwrap_or_default()
}

impl Soak<'_> {
    fn say(&mut self, line: &str) {
        println!("{line}");
        let _ = writeln!(self.report, "{line}");
    }

    /// The whole run: the engine started, the rounds, and the engine ended in order.
    fn run(&mut self, engine: &Path) -> Result<(), String> {
        let mut service = Service::start(engine, self.repository, &self.folders, true)?;
        service.ask(
            "settings.set",
            json!({ "engine": { "proxy": { "kind": "none" }, "snapshots": false } }),
        )?;
        let ends_at = self.began + Duration::from_secs(self.options.minutes * 60);
        let round_lasts = Duration::from_secs(self.options.round_minutes * 60);
        let mut round = 0_u64;
        self.sample(&mut service, round)?;
        while Instant::now() < ends_at {
            round += 1;
            let round_began = Instant::now();
            let kind = if round % 2 == 1 { Kind::Plain } else { Kind::Faults };
            self.round(&mut service, round, kind)?;
            // The rest of the round's slot: the engine idles, and the monitor is read.
            let rest_until = (round_began + round_lasts).min(ends_at);
            while Instant::now() < rest_until {
                self.sample_if_due(&mut service, round)?;
                std::thread::sleep(Duration::from_millis(500));
            }
        }
        self.sample(&mut service, round)?;
        service.end_in_order()?;
        service.wait_for_the_end()?;
        self.say(&format!(
            "the engine ended in order after {} rounds and {} samples",
            self.rounds.len(),
            self.samples.len()
        ));
        Ok(())
    }

    /// One round: the downloads put on record, waited for, judged and removed.
    fn round(&mut self, service: &mut Service, number: u64, kind: Kind) -> Result<(), String> {
        let began = Instant::now();
        let folder = self
            .folders
            .destination
            .to_str()
            .ok_or("the destination is not text")?
            .to_owned();
        let count = self.options.downloads;
        let mut ids: Vec<u64> = Vec::with_capacity(count);
        // The number of each download, the name of its file, and whether its file is the
        // faulty server's (whose seed is one more than the plain one's).
        let mut expected: Vec<(u64, String, bool)> = Vec::with_capacity(count);
        for index in 0..count {
            let (url, faulty) = self.source_of(kind, number, index);
            let name = format!("soak-{number}-{index}.bin");
            let added = service.ask(
                "downloads.add",
                json!({ "url": url, "options": { "folder": folder, "file_name": name, "conflict_policy": "overwrite" } }),
            )?;
            let id = added["id"]
                .as_u64()
                .ok_or_else(|| format!("a download was added without a number: {added}"))?;
            ids.push(id);
            expected.push((id, name, faulty));
        }
        // Every download comes to rest within the patience, the monitor read meanwhile.
        let at_rest = loop {
            let counts = service.ask("downloads.counts", Value::Null)?;
            let at_work = counts["connecting"].as_u64().unwrap_or(0)
                + counts["downloading"].as_u64().unwrap_or(0)
                + counts["waiting_retry"].as_u64().unwrap_or(0)
                + counts["verifying"].as_u64().unwrap_or(0)
                + counts["processing"].as_u64().unwrap_or(0)
                + counts["queued"].as_u64().unwrap_or(0);
            if at_work == 0 {
                break true;
            }
            if began.elapsed() > ROUND_PATIENCE {
                break false;
            }
            self.sample_if_due(service, number)?;
            std::thread::sleep(COUNTED_EVERY);
        };
        let took = began.elapsed();
        // What each came to, and whether its file is the server's.
        let mut states = std::collections::BTreeMap::new();
        let mut offset = 0;
        loop {
            let list = service.ask("downloads.list", json!({ "length": 500, "offset": offset }))?;
            let rows = list["rows"].as_array().cloned().unwrap_or_default();
            if rows.is_empty() {
                break;
            }
            for row in &rows {
                if let (Some(id), Some(state)) = (row["id"].as_u64(), row["state"].as_str()) {
                    states.insert(id, state.to_owned());
                }
            }
            offset += rows.len();
        }
        // The files of the downloads that completed, judged by the program that generated
        // their content: one list a server, handed to its `check`.
        let mut completed = 0;
        let mut not_completed = Vec::new();
        let mut of_the_plain: Vec<PathBuf> = Vec::new();
        let mut of_the_faulty: Vec<PathBuf> = Vec::new();
        for (id, name, faulty) in &expected {
            match states.get(id).map(String::as_str) {
                Some("completed") => {
                    completed += 1;
                    let path = self.folders.destination.join(name);
                    if *faulty {
                        of_the_faulty.push(path);
                    } else {
                        of_the_plain.push(path);
                    }
                }
                Some(other) => not_completed.push((*id, other.to_owned())),
                None => not_completed.push((*id, "not on record".to_owned())),
            }
        }
        let mut wrong_files = Vec::new();
        wrong_files.extend(self.files_judged(&of_the_plain, self.options.seed, number, "plain")?);
        wrong_files.extend(self.files_judged(&of_the_faulty, self.options.seed + 1, number, "faulty")?);
        // The round's downloads go, with their files.
        for batch in ids.chunks(BATCH) {
            service.ask("downloads.remove", json!({ "ids": batch, "delete_file": true }))?;
        }
        let kind_word = match kind {
            Kind::Plain => "plain",
            Kind::Faults => "faults",
        };
        let outcome = if at_rest {
            "at rest"
        } else {
            "NOT at rest within the patience"
        };
        self.say(&format!(
            "round {number} ({kind_word}): {count} downloads, {completed} completed, {} otherwise, {} files wrong, {outcome} after {:.1} s",
            not_completed.len(),
            wrong_files.len(),
            took.as_secs_f64()
        ));
        for (id, state) in not_completed.iter().take(10) {
            self.say(&format!("    download {id}: {state}"));
        }
        for wrong in wrong_files.iter().take(10) {
            self.say(&format!("    {wrong}"));
        }
        self.rounds.push(Round {
            number,
            kind,
            downloads: count,
            took,
            completed,
            not_completed,
            wrong_files,
        });
        self.sample_if_due(service, number)?;
        Ok(())
    }

    /// The address a download of a round fetches, and whether its file is the faulty server's:
    /// in a plain round the whole server's file at a path of the download's own; in a round of
    /// faults, a quarter of the round each in this order, the link that keeps breaking, the
    /// server that resets beyond its one connection, the slow path, and the plain one. The
    /// quarters are blocks and not turns, so that the downloads at work at one moment are all
    /// of one kind: three of them at the server that holds one is what makes it reset.
    fn source_of(&self, kind: Kind, round: u64, index: usize) -> (String, bool) {
        let plain = &self.servers.plain;
        let faulty = &self.servers.faulty;
        let cut_after = (self.options.size / 2).max(1);
        let quarter = index * 4 / self.options.downloads.max(1);
        // The query makes each address one of its own: the engine refuses an address that is
        // on record already, and the server reads the path without it.
        match (kind, quarter) {
            (Kind::Plain, _) | (Kind::Faults, 3..) => {
                (format!("{}/soak/{round}/{index}.bin", plain.url), false)
            }
            (Kind::Faults, 0) => (
                format!("{}/cut/{cut_after}?soak={round}-{index}", plain.url),
                false,
            ),
            (Kind::Faults, 1) => (format!("{}/soak/{round}/{index}.bin", faulty.url), true),
            (Kind::Faults, _) => (format!("{}/slow?soak={round}-{index}", plain.url), false),
        }
    }

    /// The files judged by the test server's own program (`check --files`), against the
    /// content of `seed`: the names of those that are not the server's.
    fn files_judged(
        &self,
        files: &[PathBuf],
        seed: u64,
        round: u64,
        which: &str,
    ) -> Result<Vec<String>, String> {
        if files.is_empty() {
            return Ok(Vec::new());
        }
        let list = self.scratch.join(format!("round-{round}-{which}.list"));
        let mut lines = String::new();
        for file in files {
            let _ = writeln!(lines, "{}", file.to_str().ok_or("a file's path is not text")?);
        }
        std::fs::write(&list, lines)
            .map_err(|error| format!("{} could not be written: {error}", list.display()))?;
        let server = self
            .server_program
            .to_str()
            .ok_or("the path of the test server is not text")?;
        let list_text = list.to_str().ok_or("the path of the list is not text")?;
        let size = self.options.size.to_string();
        let seed = seed.to_string();
        let said = crate::process::run(
            server,
            &["check", "--files", list_text, "--size", &size, "--seed", &seed],
            &[],
            self.repository,
        )?;
        let _ = std::fs::remove_file(&list);
        let line = said.stdout.lines().last().unwrap_or("").to_owned();
        let judged: Value = serde_json::from_str(&line).map_err(|error| {
            format!(
                "the test server's check said `{line}`: {error} ({})",
                said.stderr.trim()
            )
        })?;
        if judged["checked"].as_u64() != Some(files.len() as u64) {
            return Err(format!(
                "the test server's check judged {} files where {} were named",
                judged["checked"],
                files.len()
            ));
        }
        if judged["matches"] == true {
            return Ok(Vec::new());
        }
        let shown: Vec<String> = judged["first_wrong"]
            .as_array()
            .map(|wrong| {
                wrong
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        let count = judged["wrong"].as_u64().unwrap_or(1);
        let mut wrong = shown;
        while (wrong.len() as u64) < count {
            wrong.push("(another file, not shown)".to_owned());
        }
        Ok(wrong)
    }

    fn sample_if_due(&mut self, service: &mut Service, round: u64) -> Result<(), String> {
        if self
            .last_sample
            .is_none_or(|last| last.elapsed() >= SAMPLED_EVERY)
        {
            self.sample(service, round)?;
        }
        Ok(())
    }

    /// One reading of the monitor, kept.
    fn sample(&mut self, service: &mut Service, round: u64) -> Result<(), String> {
        let sample = service.ask("stats.get", Value::Null)?;
        let reading = Sample {
            at: self.began.elapsed(),
            private: sample["private_bytes"].as_u64(),
            private_peak: sample["private_peak_bytes"].as_u64(),
            processor_ms: sample["processor_ms"].as_u64(),
            written: sample["written_bytes"].as_u64(),
            tasks_alive: sample["tasks_alive"].as_u64().unwrap_or(0),
            downloads_active: sample["downloads_active"].as_u64().unwrap_or(0),
            round,
        };
        self.last_sample = Some(Instant::now());
        self.samples.push(reading);
        Ok(())
    }

    /// The three judgements of the plan, and the summary.
    fn judge(&mut self) -> Result<(), String> {
        let mut problems = Vec::new();
        let whole = Duration::from_secs(self.options.minutes * 60);
        let from = whole / 4;
        let private: Vec<u64> = self
            .samples
            .iter()
            .filter(|sample| sample.at >= from)
            .filter_map(|sample| sample.private)
            .collect();
        match (private.iter().min(), private.iter().max()) {
            (Some(least), Some(most)) => {
                let moved = most - least;
                self.say(&format!(
                    "memory over the last three quarters ({} samples): least {:.1} MiB, most {:.1} MiB, moved {:.2} MiB (flat within {:.0} MiB: {})",
                    private.len(),
                    *least as f64 / MIB as f64,
                    *most as f64 / MIB as f64,
                    moved as f64 / MIB as f64,
                    FLAT_WITHIN as f64 / MIB as f64,
                    if moved <= FLAT_WITHIN { "yes" } else { "NO" }
                ));
                if moved > FLAT_WITHIN {
                    problems.push(format!(
                        "the memory of the engine moved by {moved} bytes over the last three quarters, beyond {FLAT_WITHIN}"
                    ));
                }
            }
            _ => {
                let said = if self.samples.iter().any(|sample| sample.private.is_some()) {
                    "no sample of the last three quarters"
                } else {
                    "the monitor says nothing of the engine's memory on this system"
                };
                self.say(&format!("memory: {said}"));
                problems.push(format!("the memory could not be judged: {said}"));
            }
        }
        if let (Some(first), Some(last)) = (self.samples.first(), self.samples.last()) {
            self.say(&format!(
                "the engine's processor time over the run: {} ms; written: {} bytes; tasks alive at the end: {}",
                last.processor_ms.unwrap_or(0).saturating_sub(first.processor_ms.unwrap_or(0)),
                last.written.unwrap_or(0).saturating_sub(first.written.unwrap_or(0)),
                last.tasks_alive
            ));
        }
        let mut downloads = 0;
        let mut completed = 0;
        for round in &self.rounds {
            downloads += round.downloads;
            completed += round.completed;
            if !round.not_completed.is_empty() {
                problems.push(format!(
                    "round {} ({:?}): {} downloads did not complete within the patience ({:?})",
                    round.number,
                    round.kind,
                    round.not_completed.len(),
                    round.took
                ));
            }
            if !round.wrong_files.is_empty() {
                problems.push(format!(
                    "round {} ({:?}): {} files were not the server's",
                    round.number,
                    round.kind,
                    round.wrong_files.len()
                ));
            }
        }
        let longest = self
            .rounds
            .iter()
            .map(|round| round.took)
            .max()
            .unwrap_or_default();
        self.say(&format!(
            "{} rounds, {downloads} downloads, {completed} completed and whole, the longest round {:.1} s",
            self.rounds.len(),
            longest.as_secs_f64()
        ));
        if self.rounds.is_empty() {
            problems.push("no round was run".to_owned());
        }
        let plain_account = self.servers.plain.account()?;
        let faulty_account = self.servers.faulty.account()?;
        self.say(&format!(
            "the servers: the plain one served {} bytes with {} connections at the most and {} violations; the faulty one {} bytes, {} at the most, {} turned away (reset beyond its one), {} violations",
            plain_account.served,
            plain_account.peak_connections,
            plain_account.violations,
            faulty_account.served,
            faulty_account.peak_connections,
            faulty_account.turned_away,
            faulty_account.violations
        ));
        if plain_account.violations + faulty_account.violations > 0 {
            problems.push("a server was asked for something an engine must never ask".to_owned());
        }
        if self.rounds.iter().any(|round| round.kind == Kind::Faults) && faulty_account.turned_away == 0 {
            // Said and not held against the run: whether two connections meet at the server
            // is the engine's timing, and a run in which none did has still had its rounds.
            self.say("the faulty server turned nobody away in this run: no two connections met there");
        }
        if problems.is_empty() {
            self.say("soak: passed");
            Ok(())
        } else {
            for problem in &problems {
                self.say(&format!("soak: {problem}"));
            }
            Err(format!("the soak found {} problem(s)", problems.len()))
        }
    }
}
