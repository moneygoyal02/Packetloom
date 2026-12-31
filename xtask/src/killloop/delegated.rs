//! Round J of the kill loop: a delegated transfer (Phase 8, subphase 8E; docs/phase-8-plan.md,
//! sections 4.8 and 7). The engine process, `packetloom-engine serve` on a data folder, is given
//! one media item through the words of the media manager, and the transfer is the tool's: a
//! stand-in for yt-dlp on the engine's `PATH`, which writes a file of bytes it makes up step by
//! step, a line of progress for each, and takes up its part file with `--continue`
//! (`test_support::fake_tool`). The engine is ended by force at a moment a seeded generator
//! picks, mid-transfer. The tool, a child whose standard output the engine held, ends by
//! itself as soon as its next line cannot be written, and its part file stays as it was. The
//! next engine is started on the same folder and told nothing but the handshake.
//!
//! What is held against each kill:
//!
//! - **The download is queued again at the next start,** never failed, stopped or paused, and
//!   the next run takes it up with `--continue`: the tool is started once more, from where the
//!   part file is, and no byte of the file is written twice. A kill that found the part file
//!   whole may find the download completed on record at the next start, the end recorded in
//!   the moment before the engine was ended: nothing is left to take up then, and the file is
//!   judged as it stands. A transfer that is complete when the kill is due is not killed.
//! - **The record never says more than the disk holds:** what the service checkpointed of the
//!   tool's progress is at most the part file's length, and no record holds less than it held
//!   at the start before.
//! - **No tool runs on without its engine:** the part file does not grow after the kill.
//! - **The file is whole in the end,** byte for byte as the stand-in makes it, under its name,
//!   with the record complete, no part file left, and nothing in the data folder that is not
//!   the service's own.
//!
//! Then the line of a playlist (subphase 8F; section 4.9): a playlist of a few items is
//! imported through the same stand-in, its line asked for, and the engine ended by force while
//! the line is under way, mid-probe or mid-transfer. What is held against each kill: no item is
//! failed by the kill, the next start goes on with the line, and in the end every item is
//! completed and every file whole, with nothing left beside.
//!
//! Through the real tool against the fault server the round is run once by hand, under
//! Decision K (section 2.11), and not by this program.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::service::Service;
use super::{Folders, Kill, Loop, MIB, Met, Part, Sample, sent_within};

/// What the stand-in writes a step: the pace of the transfer is this every `PACE`.
const STEP: u64 = 64 * 1024;

/// The wait of the stand-in between two steps.
const PACE: Duration = Duration::from_millis(20);

/// How often the record of the transfer is read while a run goes on.
const LISTED_EVERY: Duration = Duration::from_millis(200);

/// How often the service writes the bytes of a delegated transfer to its record
/// (`crates/service-host/src/downloads/delegated.rs`, `CHECKPOINT_EVERY`).
const CHECKPOINT: Duration = Duration::from_secs(2);

/// How long the next run has to take the transfer up again.
const TAKEN_UP_PATIENCE: Duration = Duration::from_secs(30);

/// How long a run that is not ended has to finish its file, beyond what the file takes at the
/// stand-in's pace.
const FINISH_PATIENCE: Duration = Duration::from_secs(60);

/// What the probe of the stand-in answers: an item of a source the engine does not fetch from
/// itself, so that its transfer is the tool's (`crates/media-manager/tests/fixtures/probe`).
const PROBE: &str = include_str!("../../../crates/media-manager/tests/fixtures/probe/video.json");

/// How many items the playlist of the line has.
const LINE_ITEMS: u64 = 4;

/// How many kills the line of a playlist is given, beyond those of the files.
const LINE_KILLS: usize = 2;

/// The size of an item of the line, in MiB: a few seconds each at the stand-in's pace.
const LINE_ITEM_MEGABYTES: (u64, u64) = (4, 8);

/// When the line is ended by force, in seconds since the start: mostly in the middle of the
/// line, now and then while the first item is probed.
const LINE_KILL_AFTER: (f64, f64) = (0.3, 4.0);

/// What the probe of the stand-in answers for each item of the line: an item named after the
/// address asked, of the same source, with one file (the stand-in writes `__ID__` and
/// `__ADDRESS__` in).
const ITEM: &str = r#"{"id": "__ID__", "title": "Item __ID__", "uploader": "Town Archive", "duration": 61,
 "webpage_url": "__ADDRESS__", "extractor": "youtube", "_type": "video",
 "formats": [{"format_id": "18", "ext": "mp4", "protocol": "https", "vcodec": "avc1.42001E", "acodec": "mp4a.40.2",
   "width": 640, "height": 360, "tbr": 575.5, "url": "https://r1---sn.example/videoplayback?id=18"}]}"#;

/// The address of the playlist of the line.
const LINE_ADDRESS: &str = "https://media.example/playlist?list=PL-kill-loop";

/// The byte at `offset` of every file the stand-in writes, as `test_support::fake_tool` makes
/// it: made up, and the same for every run.
pub(super) fn byte_at(offset: u64) -> u8 {
    u8::try_from((offset.wrapping_mul(7).wrapping_add(3)) % 251).unwrap_or(0)
}

/// Whether `file` holds the first `bytes` bytes as the stand-in writes them, and no more.
pub(super) fn is_the_stand_ins_file(file: &Path, bytes: u64) -> Result<bool, String> {
    let content =
        std::fs::read(file).map_err(|error| format!("{} could not be read: {error}", file.display()))?;
    if u64::try_from(content.len()).unwrap_or(u64::MAX) != bytes {
        return Ok(false);
    }
    Ok(content
        .iter()
        .enumerate()
        .all(|(offset, byte)| *byte == byte_at(u64::try_from(offset).unwrap_or(u64::MAX))))
}

/// The stand-in under the tool's name, with the probe's answer beside it, in a folder of its
/// own that is the engine's whole `PATH`.
fn stand_in(looping: &Loop<'_>, root: &Path) -> Result<PathBuf, String> {
    stand_in_answering(looping, root, PROBE, None)
}

/// The stand-in under the tool's name in a folder of its own, answering `probe` for a probe
/// and `playlist` for an import, where there is one.
fn stand_in_answering(
    looping: &Loop<'_>,
    root: &Path,
    probe: &str,
    playlist: Option<&str>,
) -> Result<PathBuf, String> {
    let Some(program) = &looping.programs.stand_in else {
        return Err("the stand-in for yt-dlp has not been built".to_owned());
    };
    let folder = root.join("tools-on-path");
    std::fs::create_dir_all(&folder)
        .map_err(|error| format!("{} could not be made: {error}", folder.display()))?;
    let copy = folder.join(format!("yt-dlp{}", std::env::consts::EXE_SUFFIX));
    std::fs::copy(program, &copy).map_err(|error| {
        format!(
            "{} could not be copied to {}: {error}",
            program.display(),
            copy.display()
        )
    })?;
    std::fs::write(folder.join("probe.json"), probe)
        .map_err(|error| format!("the probe's answer could not be written beside the stand-in: {error}"))?;
    if let Some(playlist) = playlist {
        std::fs::write(folder.join("playlist.json"), playlist).map_err(|error| {
            format!("the playlist's listing could not be written beside the stand-in: {error}")
        })?;
    }
    Ok(folder)
}

/// A flat listing of the items of the line, as the tool prints one for an import.
fn listing_of(items: &[Item]) -> String {
    let entries: Vec<String> = items
        .iter()
        .map(|item| {
            format!(
                r#"{{"_type": "url", "id": "{}", "url": "{}", "title": "Item {}", "duration": 61}}"#,
                item.id, item.address, item.id
            )
        })
        .collect();
    format!(
        r#"{{"id": "PL-kill-loop", "title": "The kill loop", "uploader": "Town Archive", "webpage_url": "{LINE_ADDRESS}", "extractor": "youtube:tab", "_type": "playlist", "playlist_count": {}, "entries": [{}]}}"#,
        items.len(),
        entries.join(", ")
    )
}

/// The length of `path`, or 0 where there is no file.
pub(super) fn length_of(path: &Path) -> u64 {
    std::fs::metadata(path)
        .map(|metadata| metadata.len())
        .unwrap_or(0)
}

/// How often the stand-in was started for `output`, and whether each start took the part file
/// up: one line a start, as the stand-in writes them beside the file.
fn starts_of(output: &Path) -> Vec<bool> {
    let mut runs = output.as_os_str().to_os_string();
    runs.push(".runs");
    std::fs::read_to_string(runs)
        .unwrap_or_default()
        .lines()
        .map(|line| line.contains("--continue"))
        .collect()
}

/// One file of the round, through every kill until it is whole.
struct Transfer {
    number: u64,
    size: u64,
    folders: Folders,
    tools: PathBuf,
    address: String,
    name: String,
    output: PathBuf,
    part: PathBuf,
    id: u64,
    run: u32,
    /// What the record said the download held at the last start.
    held_at_the_last_start: u64,
    /// How many starts of the stand-in the loop has accounted for.
    starts_seen: usize,
    /// The last kill found the part file whole: the tool had written its last byte, and the
    /// engine may have put the end on record before it was ended.
    whole_at_the_last_kill: bool,
}

impl Transfer {
    fn row(&self, service: &mut Service) -> Result<Value, String> {
        let got = service.ask("downloads.get", json!({ "id": self.id }))?;
        Ok(got["download"].clone())
    }

    /// The first run: the engine is told the item and asked to queue it.
    fn begin(&mut self, service: &mut Service) -> Result<(), String> {
        service.ask("settings.set", json!({ "media": { "acknowledged": true } }))?;
        let probed = service.ask("media.probe", json!({ "url": self.address }))?;
        if probed["kind"] != "single" {
            return Err(format!("the probe did not answer an item: {probed}"));
        }
        let queued = service.ask(
            "media.enqueue",
            json!({
                "url": self.address,
                "folder": self.folders.destination.to_string_lossy(),
                "file_name": self.name,
            }),
        )?;
        self.id = queued["id"]
            .as_u64()
            .ok_or_else(|| format!("the download was queued without a number: {queued}"))?;
        if queued["media"]["delegated"] != true {
            return Err(format!("the transfer is not the tool's: {queued}"));
        }
        Ok(())
    }

    /// One run: the engine started, the transfer followed, and the run ended by force after
    /// `kill_after`, or left to finish the file. Returns whether it was ended by force.
    fn run_once(&mut self, looping: &mut Loop<'_>, kill_after: Option<Duration>) -> Result<bool, String> {
        self.run += 1;
        let path = self.tools.as_os_str().to_os_string();
        let mut service = Service::start_with_environment(
            &looping.programs.plain,
            looping.repository,
            &self.folders,
            &[("PATH", &path)],
        )?;
        let started = Instant::now();
        if self.run == 1 {
            self.begin(&mut service)?;
        } else {
            looping.runs_after_a_kill += 1;
            // The download is on record as queued, or taken up already; its record says no
            // more than the disk holds, and no less than it did at the start before. After a
            // kill that found the part file whole, the record may say that the download is
            // completed: the tool had ended with its last byte, and the engine put the end on
            // record in the moment before it was ended (the first run of `stress` on a Windows
            // runner, the tenth dispatch); there is then nothing left to take up, and the file
            // is judged as it stands.
            let row = self.row(&mut service)?;
            let state = row["state"].as_str().unwrap_or("").to_owned();
            if state == "completed" {
                let held = row["downloaded_size"].as_u64().unwrap_or(0);
                if !self.whole_at_the_last_kill || held != self.size || !self.output.is_file() {
                    return Err(format!(
                        "after a kill the download is `completed`, and the kill {} the file whole: {row}",
                        if self.whole_at_the_last_kill {
                            "found"
                        } else {
                            "did not find"
                        }
                    ));
                }
                looping.say(&format!(
                    "  file {}: completed on record before the kill that found it whole; nothing is left to take up",
                    self.number
                ));
                service.end_in_order()?;
                service.wait_for_the_end()?;
                return Ok(false);
            }
            if !matches!(state.as_str(), "queued" | "connecting" | "downloading") {
                return Err(format!(
                    "after a kill the download is `{state}`, and not queued or at work: {row}"
                ));
            }
            let held = row["downloaded_size"].as_u64().unwrap_or(0);
            let on_disk = length_of(&self.part).max(length_of(&self.output));
            if held > on_disk {
                return Err(format!(
                    "the record holds {held} bytes and the disk {on_disk}: the record says more than the tool wrote"
                ));
            }
            if held < self.held_at_the_last_start {
                return Err(format!(
                    "the record holds {held} bytes, less than the {} it held at the start before",
                    self.held_at_the_last_start
                ));
            }
            self.held_at_the_last_start = held;
            // The next start of the stand-in takes the part file up.
            let until = Instant::now() + TAKEN_UP_PATIENCE;
            loop {
                let starts = starts_of(&self.output);
                if starts.len() > self.starts_seen {
                    let taken_up = starts[self.starts_seen..].iter().all(|resumed| *resumed);
                    if !taken_up {
                        return Err("the stand-in was started again without `--continue`".to_owned());
                    }
                    self.starts_seen = starts.len();
                    break;
                }
                if Instant::now() >= until {
                    return Err(format!(
                        "the next run did not take the transfer up within {} s",
                        TAKEN_UP_PATIENCE.as_secs()
                    ));
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        }
        if self.run == 1 {
            // The first start of the stand-in begins anew.
            let until = Instant::now() + TAKEN_UP_PATIENCE;
            while starts_of(&self.output).is_empty() {
                if Instant::now() >= until {
                    return Err("the transfer was not begun by the stand-in".to_owned());
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            self.starts_seen = starts_of(&self.output).len();
        }

        // The run goes on: the part file grows at the stand-in's pace, and the record follows.
        let mut samples: Vec<Sample> = Vec::new();
        let whole_takes = Duration::from_millis(self.size / STEP * 20) + FINISH_PATIENCE;
        loop {
            let at = started.elapsed();
            let written = length_of(&self.part).max(length_of(&self.output));
            samples.push(Sample {
                at,
                served: written,
                open: 1,
            });
            if let Some(kill_after) = kill_after
                && at >= kill_after
            {
                // A transfer that came to its end in the moment before the kill was due is not
                // ended by force: a kill of a completed download would show nothing of the
                // transfer. The run ends in order, the file is judged, and the round goes on
                // with another file.
                let row = self.row(&mut service)?;
                if row["state"] == "completed" {
                    looping.say(&format!(
                        "  file {}: completed before the kill was due, at {:.1} s; the run ends in order",
                        self.number,
                        at.as_secs_f64()
                    ));
                    service.end_in_order()?;
                    service.wait_for_the_end()?;
                    return Ok(false);
                }
                let before = written;
                service.end_by_force()?;
                // The tool is a child of a dead parent: it ends by itself when its next line
                // cannot be written, within one step, and the part file stops growing.
                std::thread::sleep(Duration::from_millis(1_000));
                let after = length_of(&self.part).max(length_of(&self.output));
                std::thread::sleep(Duration::from_millis(500));
                let later = length_of(&self.part).max(length_of(&self.output));
                if later != after {
                    return Err(format!(
                        "the tool ran on after the engine was ended: the part file grew from {after} to {later} bytes"
                    ));
                }
                let fetched = before.saturating_sub(samples.first().map_or(0, |sample| sample.served));
                self.whole_at_the_last_kill = after >= self.size;
                looping.kills.push(Kill {
                    part: "J",
                    file: self.number,
                    run: self.run,
                    after: at,
                    connections: 1,
                    in_place: false,
                    copying: false,
                    fetched,
                    met: if after >= self.size {
                        Met::Whole
                    } else {
                        Met::Fetching
                    },
                    // Nothing is asked for a second time: the next start takes up the part
                    // file where it is, whatever the record says.
                    cost: 0,
                    interval: CHECKPOINT,
                    one_interval: sent_within(&samples, CHECKPOINT),
                    promised: sent_within(&samples, CHECKPOINT),
                    samples: Vec::new(),
                    lost_time: Duration::ZERO,
                });
                return Ok(true);
            }
            let row = self.row(&mut service)?;
            match row["state"].as_str().unwrap_or("") {
                "completed" => {
                    service.end_in_order()?;
                    service.wait_for_the_end()?;
                    return Ok(false);
                }
                "failed" | "stopped" | "paused" | "needs_attention" => {
                    return Err(format!("the transfer came to rest as it should not: {row}"));
                }
                _ => {}
            }
            if at > whole_takes {
                return Err(format!(
                    "the transfer did not finish within {} s: {row}",
                    whole_takes.as_secs()
                ));
            }
            std::thread::sleep(LISTED_EVERY);
        }
    }

    /// The file is whole: as the stand-in makes it, under its name, with no part file, and the
    /// data folder holding nothing that is not the service's own.
    fn judge(&self, looping: &mut Loop<'_>) -> Result<(), String> {
        if !is_the_stand_ins_file(&self.output, self.size)? {
            return Err(format!(
                "{} is not the file the stand-in writes, or not whole",
                self.output.display()
            ));
        }
        if self.part.exists() {
            return Err(format!("{} was left beside the file", self.part.display()));
        }
        let strangers = super::service::strangers_in(&self.folders)?;
        if !strangers.is_empty() {
            return Err(format!(
                "the folders hold what is not the service's own: {strangers:?}"
            ));
        }
        looping.found_the_database_open += super::service::found_open(&self.folders);
        let starts = starts_of(&self.output);
        let resumed = starts.iter().filter(|resumed| **resumed).count();
        looping.say(&format!(
            "  file {}: {} MiB whole after {} runs; the stand-in was started {} times, {} of them with --continue",
            self.number,
            self.size / MIB,
            self.run,
            starts.len(),
            resumed
        ));
        Ok(())
    }
}

/// One item of the line: its address, which tells the stand-in its size, and the file the
/// line gives it.
struct Item {
    id: String,
    address: String,
    size: u64,
    output: PathBuf,
    part: PathBuf,
}

/// The line of a playlist through the kills (subphase 8F): imported, asked for, ended by
/// force while under way, and continued at each next start until every item is completed.
struct Line {
    number: u64,
    folders: Folders,
    tools: PathBuf,
    items: Vec<Item>,
    playlist: u64,
    run: u32,
    /// How many items were completed at the last start.
    completed_at_the_last_start: u64,
}

impl Line {
    /// The playlist as the engine lists it: its counts.
    fn playlist(&self, service: &mut Service) -> Result<Value, String> {
        let listed = service.ask("media.playlist.list", Value::Null)?;
        listed["playlists"]
            .as_array()
            .and_then(|playlists| {
                playlists
                    .iter()
                    .find(|playlist| playlist["id"] == self.playlist)
                    .cloned()
            })
            .ok_or_else(|| format!("the playlist is not listed any more: {listed}"))
    }

    /// What of the items is on the disk, part files and whole files together.
    fn written(&self) -> u64 {
        self.items
            .iter()
            .map(|item| length_of(&item.part).max(length_of(&item.output)))
            .sum()
    }

    /// The first run: the playlist is imported and its line asked for, one download at a time
    /// in the default queue, so that the line is one item ahead of the transfers.
    fn begin(&mut self, service: &mut Service) -> Result<(), String> {
        service.ask(
            "settings.set",
            json!({
                "media": { "acknowledged": true },
                "engine": { "download_folder": self.folders.destination.to_string_lossy() }
            }),
        )?;
        service.ask("queues.update", json!({ "id": 1, "max_active": 1 }))?;
        let imported = service.ask("media.playlist.import", json!({ "url": LINE_ADDRESS }))?;
        self.playlist = imported["id"]
            .as_u64()
            .ok_or_else(|| format!("the playlist was imported without a number: {imported}"))?;
        if imported["count"] != LINE_ITEMS {
            return Err(format!("the playlist was imported with other items: {imported}"));
        }
        service.ask("media.playlist.enqueue", json!({ "id": self.playlist }))?;
        Ok(())
    }

    /// One run: the engine started, the line followed, and the run ended by force after
    /// `kill_after`, or left to complete every item. Returns whether it was ended by force.
    fn run_once(&mut self, looping: &mut Loop<'_>, kill_after: Option<Duration>) -> Result<bool, String> {
        self.run += 1;
        let path = self.tools.as_os_str().to_os_string();
        let mut service = Service::start_with_environment(
            &looping.programs.plain,
            looping.repository,
            &self.folders,
            &[("PATH", &path)],
        )?;
        let mut started = Instant::now();
        if self.run == 1 {
            self.begin(&mut service)?;
            // The kill is timed from the moment the line was asked for: the import before it
            // is a start of the stand-in, which the system looks at for a while the first
            // time a copy runs.
            started = Instant::now();
        } else {
            looping.runs_after_a_kill += 1;
            // No item was failed by the kill, and none was lost: the completed stay completed.
            let playlist = self.playlist(&mut service)?;
            let completed = playlist["completed"].as_u64().unwrap_or(0);
            if playlist["failed"] != 0 {
                return Err(format!(
                    "after a kill an item of the playlist is failed: {playlist}"
                ));
            }
            if completed < self.completed_at_the_last_start {
                return Err(format!(
                    "after a kill the playlist has {completed} items completed, fewer than the {} at the start before",
                    self.completed_at_the_last_start
                ));
            }
            self.completed_at_the_last_start = completed;
        }
        let whole_takes =
            Duration::from_millis(self.items.iter().map(|item| item.size).sum::<u64>() / STEP * 20)
                + FINISH_PATIENCE;
        let mut samples: Vec<Sample> = Vec::new();
        loop {
            let at = started.elapsed();
            let written = self.written();
            samples.push(Sample {
                at,
                served: written,
                open: 1,
            });
            let playlist = self.playlist(&mut service)?;
            if playlist["failed"] != 0 {
                return Err(format!("an item of the playlist failed: {playlist}"));
            }
            let completed = playlist["completed"].as_u64().unwrap_or(0);
            let queued = playlist["queued"].as_u64().unwrap_or(0);
            if completed == LINE_ITEMS && queued == 0 {
                service.end_in_order()?;
                service.wait_for_the_end()?;
                return Ok(false);
            }
            if let Some(kill_after) = kill_after
                && at >= kill_after
            {
                service.end_by_force()?;
                // No tool runs on without its engine: nothing on the disk grows.
                std::thread::sleep(Duration::from_millis(1_000));
                let after = self.written();
                std::thread::sleep(Duration::from_millis(500));
                let later = self.written();
                if later != after {
                    return Err(format!(
                        "a tool ran on after the engine was ended: the files grew from {after} to {later} bytes"
                    ));
                }
                let fetched = written.saturating_sub(samples.first().map_or(0, |sample| sample.served));
                looping.kills.push(Kill {
                    part: "J",
                    // The line, as against the files of the round.
                    file: 0,
                    run: self.run,
                    after: at,
                    connections: 1,
                    in_place: false,
                    copying: false,
                    fetched,
                    met: if fetched == 0 {
                        Met::BeforeItBegan
                    } else {
                        Met::Fetching
                    },
                    cost: 0,
                    interval: CHECKPOINT,
                    one_interval: sent_within(&samples, CHECKPOINT),
                    promised: sent_within(&samples, CHECKPOINT),
                    samples: Vec::new(),
                    lost_time: Duration::ZERO,
                });
                return Ok(true);
            }
            if at > whole_takes {
                return Err(format!(
                    "the line did not complete its items within {} s: {playlist}",
                    whole_takes.as_secs()
                ));
            }
            std::thread::sleep(LISTED_EVERY);
        }
    }

    /// Every file is whole, as the stand-in makes it, under the item's name, with no part file,
    /// and the folders hold nothing that is not the service's own.
    fn judge(&self, looping: &mut Loop<'_>) -> Result<(), String> {
        for item in &self.items {
            if !is_the_stand_ins_file(&item.output, item.size)? {
                return Err(format!(
                    "{} is not the file the stand-in writes, or not whole",
                    item.output.display()
                ));
            }
            if item.part.exists() {
                return Err(format!("{} was left beside the file", item.part.display()));
            }
        }
        let strangers = super::service::strangers_in(&self.folders)?;
        if !strangers.is_empty() {
            return Err(format!(
                "the folders hold what is not the service's own: {strangers:?}"
            ));
        }
        looping.found_the_database_open += super::service::found_open(&self.folders);
        let starts: usize = self.items.iter().map(|item| starts_of(&item.output).len()).sum();
        looping.say(&format!(
            "  line {}: {} items, {} MiB whole after {} runs; the stand-in was started {} times for their transfers",
            self.number,
            self.items.len(),
            self.items.iter().map(|item| item.size).sum::<u64>() / MIB,
            self.run,
            starts
        ));
        Ok(())
    }
}

/// The line of a playlist, ended by force [`LINE_KILLS`] times: a new playlist where one
/// completes before it could be ended again.
fn line_round(looping: &mut Loop<'_>, part: &Part) -> Result<(), String> {
    looping.say(&format!(
        "  the line of a playlist of {LINE_ITEMS} items ({LINE_KILLS} kills, {}-{} s into a run)",
        LINE_KILL_AFTER.0, LINE_KILL_AFTER.1
    ));
    let mut made = 0;
    let mut number = 0;
    let most_lines = LINE_KILLS as u64 + 1;
    while made < LINE_KILLS {
        number += 1;
        if number > most_lines {
            return Err(format!(
                "part {}: {made} kills of the line in {most_lines} playlists; the lines end before they can be ended",
                part.name
            ));
        }
        let root = looping.scratch.join(format!("{}-line-{number}", part.name));
        let folders = Folders {
            data: root.join("data"),
            destination: root.join("destination"),
            roots: vec![root.clone()],
        };
        folders.make()?;
        let items: Vec<Item> = (1..=LINE_ITEMS)
            .map(|index| {
                let megabytes = looping
                    .generator
                    .between(LINE_ITEM_MEGABYTES.0, LINE_ITEM_MEGABYTES.1);
                let size = megabytes * MIB + looping.generator.between(1, 65_535);
                let id = format!("line-{number}-{index}");
                let output = folders.destination.join(format!("Item {id}.mp4"));
                let mut part_name = output
                    .file_name()
                    .map(|name| name.to_os_string())
                    .unwrap_or_default();
                part_name.push(".part");
                Item {
                    address: format!(
                        "https://media.example/watch?v={id}&bytes={size}&step={STEP}&ms={}",
                        PACE.as_millis()
                    ),
                    id,
                    size,
                    part: output.with_file_name(part_name),
                    output,
                }
            })
            .collect();
        let tools = stand_in_answering(looping, &root, ITEM, Some(&listing_of(&items)))?;
        let mut line = Line {
            number,
            folders,
            tools,
            items,
            playlist: 0,
            run: 0,
            completed_at_the_last_start: 0,
        };
        loop {
            let kill_after =
                (made < LINE_KILLS).then(|| looping.generator.seconds(LINE_KILL_AFTER.0, LINE_KILL_AFTER.1));
            if line.run_once(looping, kill_after)? {
                made += 1;
            } else {
                break;
            }
        }
        line.judge(looping)?;
        looping.remove(&line.folders)?;
    }
    Ok(())
}

/// The round: one file after another, each ended by force until the kills are made, and the
/// last one left to arrive; then the line of a playlist.
pub(super) fn round(looping: &mut Loop<'_>, part: &Part, kills: usize) -> Result<(), String> {
    looping.say(&format!(
        "part {}: {} ({kills} kills; the stand-in writes {} KiB every {} ms; the service checkpoints every {} ms)",
        part.name,
        part.what,
        STEP / 1024,
        PACE.as_millis(),
        CHECKPOINT.as_millis()
    ));
    let mut made = 0;
    let mut number = 0;
    let most_files = kills as u64 + 2;
    while made < kills {
        number += 1;
        if number > most_files {
            return Err(format!(
                "part {}: {made} kills in {most_files} files; the runs end before they can be ended",
                part.name
            ));
        }
        let root = looping.scratch.join(format!("{}-{number}", part.name));
        let folders = Folders {
            data: root.join("data"),
            destination: root.join("destination"),
            roots: vec![root.clone()],
        };
        folders.make()?;
        let tools = stand_in(looping, &root)?;
        let megabytes = looping.generator.between(part.megabytes.0, part.megabytes.1);
        // Not a whole number of steps.
        let size = megabytes * MIB + looping.generator.between(1, 65_535);
        let name = format!("j-{number}.mp4");
        let output = folders.destination.join(&name);
        let mut part_name = output
            .file_name()
            .map(|name| name.to_os_string())
            .unwrap_or_default();
        part_name.push(".part");
        let mut transfer = Transfer {
            number,
            size,
            address: format!(
                "https://media.example/watch?v=kill-loop-{number}&bytes={size}&step={STEP}&ms={}",
                PACE.as_millis()
            ),
            part: output.with_file_name(part_name),
            output,
            name,
            tools,
            folders,
            id: 0,
            run: 0,
            held_at_the_last_start: 0,
            starts_seen: 0,
            whole_at_the_last_kill: false,
        };
        loop {
            let kill_after = (made < kills).then(|| looping.generator.seconds(part.after.0, part.after.1));
            if transfer.run_once(looping, kill_after)? {
                made += 1;
            } else {
                break;
            }
        }
        transfer.judge(looping)?;
        looping.remove(&transfer.folders)?;
    }
    line_round(looping, part)
}
