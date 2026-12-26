//! Round K of the kill loop: a job of FFmpeg (Phase 9, subphase 9D; docs/phase-9-plan.md,
//! sections 4.9 and 9, M5). The engine process, `packetloom-engine serve` on a data folder, is
//! given the stand-in of Phase 8 three times over on its `PATH`, as yt-dlp, as FFmpeg and as
//! FFprobe (`test_support::fake_tool` acts by the name it is started under), and is ended by
//! force at a moment a seeded generator picks while a job of the line runs: the merge of a
//! pair (the two streams fetched by the stand-in for yt-dlp, the merge a run of the stand-in
//! for FFmpeg that writes its output step by step), and a remux of a completed download. The
//! next engine is started on the same folder and told nothing but the handshake.
//!
//! What is held against each kill:
//!
//! - **The job the run before left running is marked failed at the next start,** with the
//!   sweep's own words, and never left running or completed.
//! - **Its temporary file is gone:** `<output>.part`, which the record named, is removed by
//!   the sweep, and nothing else of the job is left beside the file.
//! - **The inputs are intact:** the two streams of a pair, and the source of a remux, byte for
//!   byte as the stand-in wrote them.
//! - **The download goes on:** a pair whose merge was ended is taken up by the next start and
//!   merged by a new job, without a word from anybody, and the merged file is whole; a
//!   completed download whose remux was ended is still completed, and a new remux runs to its
//!   end.
//!
//! Through the real tools the round is run once by hand in the live run of 9D
//! (`scripts/engine-live-jobs.ps1`), and not by this program.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::delegated::{byte_at, is_the_stand_ins_file, length_of};
use super::service::Service;
use super::{Folders, Kill, Loop, Met, Part};

/// What the stand-in for yt-dlp writes a step, and its wait between two steps: the streams and
/// the source arrive in a second or two, so that the kills land in the job and not before.
const STEP: u64 = 64 * 1024;
const PACE: Duration = Duration::from_millis(5);

/// What the stand-in for FFmpeg is told for the job that is ended by force: forty steps a
/// quarter second apart, a job of some ten seconds with a line of progress at each step.
const SLOW_JOB: &str = "steps=40\nms=250\n";

/// What it is told once the kill was made: the job that runs after it is quick.
const QUICK_JOB: &str = "steps=4\nms=20\n";

/// The first bytes of every output of the stand-in for FFmpeg (`test_support::fake_tool`).
const MERGED_MARK: &[u8] = b"FAKE-MERGE\n";

/// How often the record is read while a run goes on.
const LISTED_EVERY: Duration = Duration::from_millis(100);

/// How long a job has to begin, a download to arrive, and the next start to sweep.
const PATIENCE: Duration = Duration::from_secs(60);

/// The reason the sweep gives a job the run before left
/// (`crates/service-host/src/downloads/jobs.rs`, `LEFT_BY_THE_RUN_BEFORE`).
const SWEPT: &str = "the engine ended while the job ran";

/// What the probe of the stand-in answers: an item with a pair and a single file
/// (`crates/media-manager/tests/fixtures/probe/video.json`).
const PROBE: &str = include_str!("../../../crates/media-manager/tests/fixtures/probe/video.json");

/// The pair of the fixture, as the reader names it: the video stream 137 and the audio stream
/// 140.
const PAIR: &str = "137+140";

/// The single file of the fixture.
const SINGLE: &str = "18";

/// The two kinds of job the round ends by force.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Job {
    Merge,
    Remux,
}

impl Job {
    fn word(self) -> &'static str {
        match self {
            Self::Merge => "merge",
            Self::Remux => "remux",
        }
    }
}

/// The three stand-ins in a folder of their own that is the engine's whole `PATH`, with the
/// probe's answer and the job's script beside them.
fn stand_ins(looping: &Loop<'_>, root: &Path, job: &str) -> Result<PathBuf, String> {
    let Some(program) = &looping.programs.stand_in else {
        return Err("the stand-in has not been built".to_owned());
    };
    let folder = root.join("tools-on-path");
    std::fs::create_dir_all(&folder)
        .map_err(|error| format!("{} could not be made: {error}", folder.display()))?;
    for name in ["yt-dlp", "ffmpeg", "ffprobe"] {
        let copy = folder.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
        std::fs::copy(program, &copy).map_err(|error| {
            format!(
                "{} could not be copied to {}: {error}",
                program.display(),
                copy.display()
            )
        })?;
    }
    std::fs::write(folder.join("probe.json"), PROBE)
        .map_err(|error| format!("the probe's answer could not be written beside the stand-in: {error}"))?;
    tell_the_job(&folder, job)?;
    Ok(folder)
}

/// What the stand-in for FFmpeg is to do at its next start.
fn tell_the_job(tools: &Path, job: &str) -> Result<(), String> {
    std::fs::write(tools.join("job.txt"), job)
        .map_err(|error| format!("the job's script could not be written beside the stand-in: {error}"))
}

/// Whether `file` is an output of the stand-in for FFmpeg for inputs of `source_bytes` at
/// most: as long as the longest input, the mark first, then the byte of each offset as the
/// stand-in makes it, and no more.
fn is_the_stand_ins_output(file: &Path, source_bytes: u64) -> Result<bool, String> {
    let content =
        std::fs::read(file).map_err(|error| format!("{} could not be read: {error}", file.display()))?;
    if u64::try_from(content.len()).unwrap_or(u64::MAX) != source_bytes || !content.starts_with(MERGED_MARK) {
        return Ok(false);
    }
    Ok(content
        .iter()
        .enumerate()
        .skip(MERGED_MARK.len())
        .all(|(offset, byte)| *byte == byte_at(u64::try_from(offset).unwrap_or(u64::MAX))))
}

/// The job of `id` as `media.jobs.list` says it, where it lists it.
fn job_listed(service: &mut Service, id: u64) -> Result<Option<Value>, String> {
    let listed = service.ask("media.jobs.list", Value::Null)?;
    Ok(listed["jobs"]
        .as_array()
        .and_then(|jobs| jobs.iter().find(|job| job["id"] == id).cloned()))
}

/// One file of the round: a pair to be merged, or a single file to be remuxed, through the kill
/// and the start after it.
struct Case {
    job: Job,
    number: u64,
    size: u64,
    folders: Folders,
    tools: PathBuf,
    address: String,
    /// The download's file: the merged file of a pair, the source of a remux.
    file: PathBuf,
    /// The job's output: the merged file of a pair (the download's own), the remuxed file.
    output: PathBuf,
    /// The job's temporary file, which the record names.
    temp: PathBuf,
    /// The inputs of the job, each with its length.
    inputs: Vec<(PathBuf, u64)>,
    download: u64,
    ended_job: u64,
    run: u32,
}

impl Case {
    fn row(&self, service: &mut Service) -> Result<Value, String> {
        let got = service.ask("downloads.get", json!({ "id": self.download }))?;
        Ok(got["download"].clone())
    }

    /// Waits until `wanted` holds of the row, within the patience.
    fn row_until(
        &self,
        service: &mut Service,
        what: &str,
        wanted: impl Fn(&Value) -> bool,
    ) -> Result<Value, String> {
        let until = Instant::now() + PATIENCE;
        loop {
            let row = self.row(service)?;
            if wanted(&row) {
                return Ok(row);
            }
            if Instant::now() >= until {
                return Err(format!(
                    "{what} did not happen within {} s: {row}",
                    PATIENCE.as_secs()
                ));
            }
            std::thread::sleep(LISTED_EVERY);
        }
    }

    /// The first run: the engine is told the item, the download is queued, and the job is
    /// brought to its start. Returns the number of the job that runs.
    fn begin(&mut self, service: &mut Service) -> Result<u64, String> {
        service.ask("settings.set", json!({ "media": { "acknowledged": true } }))?;
        let probed = service.ask("media.probe", json!({ "url": self.address }))?;
        if probed["kind"] != "single" {
            return Err(format!("the probe did not answer an item: {probed}"));
        }
        let format = match self.job {
            Job::Merge => PAIR,
            Job::Remux => SINGLE,
        };
        let name = self
            .file
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let queued = service.ask(
            "media.enqueue",
            json!({
                "url": self.address,
                "folder": self.folders.destination.to_string_lossy(),
                "format": format,
                "file_name": name,
            }),
        )?;
        self.download = queued["id"]
            .as_u64()
            .ok_or_else(|| format!("the download was queued without a number: {queued}"))?;
        match self.job {
            Job::Merge => {
                // The streams arrive, and the merge begins: the download is `processing` with
                // its job running.
                let row = self.row_until(service, "the merge", |row| {
                    row["state"] == "processing" && row["media"]["job"]["state"] == "running"
                })?;
                row["media"]["job"]["id"]
                    .as_u64()
                    .ok_or_else(|| format!("the merge has no number: {row}"))
            }
            Job::Remux => {
                self.row_until(service, "the transfer", |row| row["state"] == "completed")?;
                let queued = service.ask(
                    "media.convert",
                    json!({ "download": self.download, "operation": "remux", "container": "mkv" }),
                )?;
                let id = queued["id"]
                    .as_u64()
                    .ok_or_else(|| format!("the remux was queued without a number: {queued}"))?;
                self.row_until(service, "the remux", |row| {
                    row["media"]["job"]["id"] == id && row["media"]["job"]["state"] == "running"
                })?;
                Ok(id)
            }
        }
    }

    /// The first run: the job brought to its start and the engine ended by force `kill_after`
    /// later, if the job is still running then. Returns whether the kill was made.
    fn run_and_kill(&mut self, looping: &mut Loop<'_>, kill_after: Duration) -> Result<bool, String> {
        self.run += 1;
        let path = self.tools.as_os_str().to_os_string();
        let mut service = Service::start_with_environment(
            &looping.programs.plain,
            looping.repository,
            &self.folders,
            &[("PATH", &path)],
        )?;
        let started = Instant::now();
        let job = self.begin(&mut service)?;
        let job_began = Instant::now();
        while job_began.elapsed() < kill_after {
            std::thread::sleep(LISTED_EVERY.min(kill_after.saturating_sub(job_began.elapsed())));
        }
        let row = self.row(&mut service)?;
        if row["media"]["job"]["state"] != "running" {
            // The job ended before the moment came: this file is let go of, whole, and the
            // next one is given an earlier moment.
            looping.say(&format!(
                "  {} {}: the job had ended before the moment ({:.1} s); let go of",
                self.job.word(),
                self.number,
                kill_after.as_secs_f64()
            ));
            service.end_in_order()?;
            service.wait_for_the_end()?;
            return Ok(false);
        }
        let written = length_of(&self.temp);
        service.end_by_force()?;
        // The tool is in the job object of the engine: it is gone with the engine, and the
        // temporary file stops growing.
        std::thread::sleep(Duration::from_millis(600));
        let after = length_of(&self.temp);
        std::thread::sleep(Duration::from_millis(400));
        let later = length_of(&self.temp);
        if later != after {
            return Err(format!(
                "the tool ran on after the engine was ended: the temporary file grew from {after} to {later} bytes"
            ));
        }
        self.ended_job = job;
        looping.kills.push(Kill {
            part: "K",
            file: self.number,
            run: self.run,
            after: started.elapsed(),
            connections: 0,
            in_place: false,
            copying: false,
            fetched: written,
            met: Met::Fetching,
            cost: 0,
            interval: Duration::from_millis(500),
            one_interval: written,
            promised: written,
            samples: Vec::new(),
            lost_time: Duration::ZERO,
        });
        Ok(true)
    }

    /// The run after the kill: the job of the run before is swept, its temporary file gone,
    /// the inputs intact; then the download goes on to its end, and the output is whole.
    fn run_after(&mut self, looping: &mut Loop<'_>) -> Result<(), String> {
        self.run += 1;
        looping.runs_after_a_kill += 1;
        tell_the_job(&self.tools, QUICK_JOB)?;
        let path = self.tools.as_os_str().to_os_string();
        let mut service = Service::start_with_environment(
            &looping.programs.plain,
            looping.repository,
            &self.folders,
            &[("PATH", &path)],
        )?;
        // The sweep runs as the line starts, beside the handshake: a moment is allowed.
        let until = Instant::now() + PATIENCE;
        loop {
            let swept = job_listed(&mut service, self.ended_job)?;
            if let Some(job) = &swept
                && job["state"] == "failed"
            {
                if job["error"]["code"] != "internal" || job["error"]["message"] != SWEPT {
                    return Err(format!(
                        "the job the run before left was failed with other words than the sweep's: {job}"
                    ));
                }
                break;
            }
            if let Some(job) = &swept
                && matches!(job["state"].as_str(), Some("completed") | Some("cancelled"))
            {
                return Err(format!(
                    "the job the run before left was not marked failed by the sweep: {job}"
                ));
            }
            if Instant::now() >= until {
                return Err(format!(
                    "the next start did not sweep the job the run before left: {swept:?}"
                ));
            }
            std::thread::sleep(LISTED_EVERY);
        }
        if self.temp.exists() {
            return Err(format!("{} was left by the sweep", self.temp.display()));
        }
        for (input, bytes) in &self.inputs {
            if !is_the_stand_ins_file(input, *bytes)? {
                return Err(format!(
                    "{} is not as the stand-in wrote it after the kill",
                    input.display()
                ));
            }
        }
        match self.job {
            Job::Merge => {
                // The pair is taken up by the start: a new merge, and the download completed.
                self.row_until(&mut service, "the merge after the kill", |row| {
                    row["state"] == "completed"
                })?;
            }
            Job::Remux => {
                let row = self.row(&mut service)?;
                if row["state"] != "completed" {
                    return Err(format!(
                        "the download is no longer completed after the kill: {row}"
                    ));
                }
                let queued = service.ask(
                    "media.convert",
                    json!({ "download": self.download, "operation": "remux", "container": "mkv" }),
                )?;
                let id = queued["id"]
                    .as_u64()
                    .ok_or_else(|| format!("the remux was not queued again: {queued}"))?;
                let until = Instant::now() + PATIENCE;
                loop {
                    let job = job_listed(&mut service, id)?;
                    match job.as_ref().and_then(|job| job["state"].as_str()) {
                        Some("completed") => break,
                        Some("failed") | Some("cancelled") => {
                            return Err(format!("the remux after the kill did not complete: {job:?}"));
                        }
                        _ => {}
                    }
                    if Instant::now() >= until {
                        return Err("the remux after the kill did not end in time".to_owned());
                    }
                    std::thread::sleep(LISTED_EVERY);
                }
            }
        }
        service.end_in_order()?;
        service.wait_for_the_end()?;
        Ok(())
    }

    /// The output is whole, nothing of the job is left beside it, and the data folder holds
    /// nothing that is not the service's own.
    fn judge(&self, looping: &mut Loop<'_>) -> Result<(), String> {
        if !is_the_stand_ins_output(&self.output, self.size)? {
            return Err(format!(
                "{} is not the output the stand-in writes, or not whole",
                self.output.display()
            ));
        }
        if self.temp.exists() {
            return Err(format!("{} was left beside the output", self.temp.display()));
        }
        match self.job {
            Job::Merge => {
                // The streams go once the merge is whole (section 4.9).
                for (input, _) in &self.inputs {
                    if input.exists() {
                        return Err(format!("{} was left after the merge", input.display()));
                    }
                }
            }
            Job::Remux => {
                // The source is never touched.
                for (input, bytes) in &self.inputs {
                    if !is_the_stand_ins_file(input, *bytes)? {
                        return Err(format!("{} was changed by the remux", input.display()));
                    }
                }
            }
        }
        let strangers = super::service::strangers_in(&self.folders)?;
        if !strangers.is_empty() {
            return Err(format!(
                "the folders hold what is not the service's own: {strangers:?}"
            ));
        }
        looping.found_the_database_open += super::service::found_open(&self.folders);
        looping.say(&format!(
            "  {} {}: {} KiB whole after {} runs",
            self.job.word(),
            self.number,
            self.size / 1024,
            self.run
        ));
        Ok(())
    }
}

/// One case of `job`, numbered, in folders of its own below the scratch folder.
fn case(looping: &mut Loop<'_>, part: &Part, job: Job, number: u64) -> Result<Case, String> {
    let root = looping
        .scratch
        .join(format!("{}-{}-{number}", part.name, job.word()));
    let folders = Folders {
        data: root.join("data"),
        destination: root.join("destination"),
        roots: vec![root.clone()],
    };
    folders.make()?;
    let tools = stand_ins(looping, &root, SLOW_JOB)?;
    let kilobytes = looping.generator.between(part.megabytes.0, part.megabytes.1);
    // Not a whole number of steps.
    let size = kilobytes * 1024 + looping.generator.between(1, 1_023);
    let name = format!("k-{}-{number}.mp4", job.word());
    let file = folders.destination.join(&name);
    let with = |suffix: &str| -> PathBuf {
        let mut full = file
            .file_name()
            .map(|name| name.to_os_string())
            .unwrap_or_default();
        full.push(suffix);
        file.with_file_name(full)
    };
    let (address, output, inputs) = match job {
        Job::Merge => {
            // The two streams: the video stream of the file's size, the audio stream of a
            // quarter of it; the merge is as long as the longer.
            let audio = size / 4;
            (
                format!(
                    "https://media.example/watch?v=kill-loop-{number}&bytes_137={size}&bytes_140={audio}&step={STEP}&ms={}",
                    PACE.as_millis()
                ),
                file.clone(),
                vec![(with(".video"), size), (with(".audio"), audio)],
            )
        }
        Job::Remux => (
            format!(
                "https://media.example/watch?v=kill-loop-{number}&bytes={size}&step={STEP}&ms={}",
                PACE.as_millis()
            ),
            file.with_extension("mkv"),
            vec![(file.clone(), size)],
        ),
    };
    let mut temp_name = output
        .file_name()
        .map(|name| name.to_os_string())
        .unwrap_or_default();
    temp_name.push(".part");
    let temp = output.with_file_name(temp_name);
    Ok(Case {
        job,
        number,
        size,
        folders,
        tools,
        address,
        file,
        output,
        temp,
        inputs,
        download: 0,
        ended_job: 0,
        run: 0,
    })
}

/// The round: half the kills in a merge, the rest in a remux, each case ended by force once
/// and brought to its end by the start after.
pub(super) fn round(looping: &mut Loop<'_>, part: &Part, kills: usize) -> Result<(), String> {
    looping.say(&format!(
        "part {}: {} ({kills} kills; the job takes forty steps a quarter second apart; the kill {}-{} s into the job)",
        part.name, part.what, part.after.0, part.after.1
    ));
    let merges = kills.div_ceil(2);
    for (job, wanted) in [(Job::Merge, merges), (Job::Remux, kills - merges)] {
        let mut made = 0;
        let mut number = 0;
        let most = wanted as u64 + 2;
        while made < wanted {
            number += 1;
            if number > most {
                return Err(format!(
                    "part {}: {made} kills in {most} cases of a {}; the jobs end before they can be ended",
                    part.name,
                    job.word()
                ));
            }
            let mut one = case(looping, part, job, number)?;
            let kill_after = looping.generator.seconds(part.after.0, part.after.1);
            if one.run_and_kill(looping, kill_after)? {
                made += 1;
                one.run_after(looping)?;
            }
            one.judge(looping)?;
            looping.remove(&one.folders)?;
        }
    }
    Ok(())
}
