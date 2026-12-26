//! The command-line client against an engine of the tests' own, served at the doors the
//! client names for a run that keeps to the test's folder: every command, and the exit codes
//! (docs/phase-7-plan.md, sections 4.5 and 7).

// Test helpers outside `#[test]` functions may unwrap: a failure there should fail the test.
#![allow(clippy::unwrap_used)]

use std::path::Path;
use std::sync::mpsc;
use std::thread::JoinHandle;
use std::time::Duration;

use ipc_protocol::brand;
use platform_services::endpoint::{EndpointNames, endpoint_names, run_suffix};
use serde_json::Value;
use service_host::endpoint::{self, Doors, Ended, Policy};
use service_host::{HostConfig, ServiceHost};
use tokio::sync::oneshot;

/// An engine served at the doors of a run that keeps to a folder, on a thread of its own, as the
/// engine process serves its doors.
struct Served {
    folder: test_support::TempDir,
    signal: Option<oneshot::Sender<()>>,
    serving: Option<JoinHandle<Result<Ended, endpoint::ServeError>>>,
}

impl Served {
    fn start() -> Self {
        let folder = test_support::scratch_dir();
        let own = platform_services::paths::layout_below(folder.path());
        let mut config = HostConfig::new(own);
        config.cloud_sync_roots.clear();
        config.worker_threads = 2;
        let host = ServiceHost::start(config).unwrap();
        let names = names_of(folder.path());
        let (send_signal, signal) = oneshot::channel::<()>();
        let (bound, is_bound) = mpsc::channel();
        let serving = std::thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            let policy = Policy {
                grace: Duration::from_secs(60),
                ends_when_idle: false,
                ..Policy::default()
            };
            let how = runtime.block_on(async {
                let doors = Doors::bind(&names).unwrap();
                bound.send(()).unwrap();
                endpoint::serve(&host, doors, policy, async move {
                    let _ = signal.await;
                })
                .await
            });
            drop(runtime);
            host.shutdown();
            how
        });
        is_bound.recv_timeout(Duration::from_secs(10)).unwrap();
        Self {
            folder,
            signal: Some(send_signal),
            serving: Some(serving),
        }
    }

    /// Runs the client as the program runs it, against this engine, with nothing on its input.
    fn cli(&self, line: &str) -> Outcome {
        self.cli_with_input(line, "")
    }

    /// Runs the client with `input` as its standard input.
    fn cli_with_input(&self, line: &str, input: &str) -> Outcome {
        run_cli(line, Some(self.folder.path()), input)
    }

    /// Ends the engine as a signal of the session ends the engine process, and says how it ended.
    fn end(&mut self) -> Ended {
        if let Some(signal) = self.signal.take() {
            let _ = signal.send(());
        }
        self.finished()
    }

    /// Waits for the engine to end by itself or as it was asked to, and says how it ended.
    fn finished(&mut self) -> Ended {
        self.serving.take().unwrap().join().unwrap().unwrap()
    }

    /// A folder below the test's own for the files of its downloads, made for it.
    fn files(&self) -> String {
        let files = self.folder.path().join("files");
        std::fs::create_dir_all(&files).unwrap();
        files.to_string_lossy().into_owned()
    }
}

impl Drop for Served {
    fn drop(&mut self) {
        if self.serving.is_some() {
            self.end();
        }
    }
}

/// The names the client computes for a run that keeps to `folder`: the test serves them.
fn names_of(folder: &Path) -> EndpointNames {
    endpoint_names(brand::IDENTIFIER, Some(&run_suffix(folder))).unwrap()
}

/// What one run of the client came to.
struct Outcome {
    code: u8,
    out: String,
    err: String,
}

impl Outcome {
    fn json(&self) -> Value {
        serde_json::from_str(self.out.trim()).unwrap_or_else(|error| panic!("{error}: {}", self.out))
    }
}

fn run_cli(line: &str, folder: Option<&Path>, input: &str) -> Outcome {
    let mut words: Vec<String> = line.split_whitespace().map(str::to_owned).collect();
    if let Some(folder) = folder {
        words.push("--folders".to_owned());
        words.push(folder.to_string_lossy().into_owned());
    }
    let mut input = input.as_bytes();
    let mut out = Vec::new();
    let mut err = Vec::new();
    let code = dlm_cli::run(words.into_iter(), &mut input, &mut out, &mut err);
    Outcome {
        code,
        out: String::from_utf8(out).unwrap(),
        err: String::from_utf8(err).unwrap(),
    }
}

#[test]
fn status_says_the_engine_its_protocol_and_its_folders_as_text_and_as_json() {
    let served = Served::start();
    let status = served.cli("status");
    assert_eq!(status.code, dlm_cli::EXIT_OK, "{}", status.err);
    assert!(
        status.out.starts_with("Engine: version 0.1.0, protocol 1; mode "),
        "{}",
        status.out
    );
    assert!(
        status.out.contains("\nCapabilities: settings, downloads"),
        "{}",
        status.out
    );
    assert!(status.out.contains("\nData folder: "), "{}", status.out);
    assert!(status.out.contains("\nDatabase: "), "{}", status.out);
    assert!(status.err.is_empty(), "{}", status.err);

    let json = served.cli("status --json");
    assert_eq!(json.code, dlm_cli::EXIT_OK, "{}", json.err);
    assert_eq!(json.out.lines().count(), 1, "{}", json.out);
    let answer = json.json();
    assert_eq!(answer["hello"]["protocol"], 1);
    assert_eq!(answer["hello"]["role"], "cli");
    assert_eq!(answer["info"]["protocol"], 1);
    assert!(answer["info"]["paths"]["data_dir"].is_string(), "{answer}");
}

#[test]
fn downloads_are_added_one_or_many_listed_and_commanded_and_the_exit_code_says_what_became_of_them() {
    let served = Served::start();
    let files = served.files();
    // One address is one request; paused, so that nothing is fetched.
    let one = served.cli(&format!(
        "add http://127.0.0.1:1/one.bin --paused --folder {files}"
    ));
    assert_eq!(one.code, dlm_cli::EXIT_OK, "{}", one.err);
    assert_eq!(one.out, "added  1  paused  one.bin\n");

    // Several, from the standard input, one a line, with lines of nothing passed over: a batch,
    // answered address by address. The one that is on record already is refused by itself.
    let many = served.cli_with_input(
        &format!("add - --paused --folder {files}"),
        "http://127.0.0.1:1/two.bin\n\n  http://127.0.0.1:1/one.bin  \nhttp://127.0.0.1:1/three.bin\n",
    );
    assert_eq!(many.code, dlm_cli::EXIT_OK, "{}", many.err);
    let lines: Vec<&str> = many.out.lines().collect();
    assert_eq!(lines.len(), 3, "{}", many.out);
    assert_eq!(lines[0], "added    2  paused  two.bin");
    assert!(
        lines[1].starts_with("refused  http://127.0.0.1:1/one.bin: "),
        "{}",
        lines[1]
    );
    assert!(lines[1].ends_with("(conflict)"), "{}", lines[1]);
    assert_eq!(lines[2], "added    3  paused  three.bin");

    // A batch in which every address is refused is a refusal; so is one address that is.
    let again = served.cli_with_input(
        &format!("add - --folder {files}"),
        "http://127.0.0.1:1/one.bin\nhttp://127.0.0.1:1/two.bin\n",
    );
    assert_eq!(again.code, dlm_cli::EXIT_REFUSED, "{}", again.out);
    assert_eq!(again.out.lines().count(), 2);
    let once_more = served.cli(&format!("add http://127.0.0.1:1/one.bin --folder {files}"));
    assert_eq!(once_more.code, dlm_cli::EXIT_REFUSED);
    assert!(once_more.out.is_empty(), "{}", once_more.out);
    assert!(once_more.err.starts_with("packetloom-cli: "), "{}", once_more.err);
    assert!(
        once_more.err.trim_end().ends_with("(conflict)"),
        "{}",
        once_more.err
    );
    let as_json = served.cli(&format!("add http://127.0.0.1:1/one.bin --json --folder {files}"));
    assert_eq!(as_json.code, dlm_cli::EXIT_REFUSED);
    assert_eq!(as_json.json()["error"]["code"], "conflict");
    assert!(as_json.err.is_empty());

    // The list, as a table and as JSON, with its filters.
    let listed = served.cli("list");
    assert_eq!(listed.code, dlm_cli::EXIT_OK, "{}", listed.err);
    let lines: Vec<&str> = listed.out.lines().collect();
    // The column `from` says where a download came from: `-` for one the user added, the
    // browser for a capture, `+session` where it goes with the browser's session (Phase 8).
    assert_eq!(lines[0], "id  state   done  size  from  name", "{}", listed.out);
    assert_eq!(
        lines[1], " 1  paused   0 B     -  -     one.bin",
        "{}",
        listed.out
    );
    assert_eq!(
        lines[3], " 3  paused   0 B     -  -     three.bin",
        "{}",
        listed.out
    );
    assert_eq!(lines[4], "3 of 3 matching", "{}", listed.out);
    let paused = served.cli("list --state paused --json");
    assert_eq!(paused.json()["matching"], 3, "{}", paused.out);
    assert_eq!(paused.json()["rows"].as_array().unwrap().len(), 3);
    let queued = served.cli("list --state queued --text two");
    assert_eq!(queued.out, "0 of 0 matching\n");
    let windowed = served.cli("list --offset 1 --length 1 --json");
    assert_eq!(windowed.json()["rows"][0]["id"], 2, "{}", windowed.out);
    assert_eq!(windowed.json()["matching"], 3);

    // A command for many says what became of each; one refused for every download named is a
    // refusal, by the exit code.
    let stopped = served.cli("stop 1 999");
    assert_eq!(stopped.code, dlm_cli::EXIT_OK, "{}", stopped.err);
    let lines: Vec<&str> = stopped.out.lines().collect();
    assert_eq!(lines[0], "accepted 1 download: 1", "{}", stopped.out);
    assert!(lines[1].starts_with("refused download 999: "), "{}", stopped.out);
    assert!(lines[1].ends_with("(not_found)"), "{}", stopped.out);
    let nobody = served.cli("pause 999");
    assert_eq!(nobody.code, dlm_cli::EXIT_REFUSED, "{}", nobody.out);
    assert!(nobody.out.starts_with("refused download 999: "), "{}", nobody.out);
    let nobody_json = served.cli("pause 999 --json");
    assert_eq!(nobody_json.code, dlm_cli::EXIT_REFUSED);
    assert_eq!(nobody_json.json()["refused"][0]["id"], 999);
    assert_eq!(served.cli("list --state stopped --json").json()["matching"], 1);

    // Removal, with the file left where it is.
    let removed = served.cli("remove 2 3");
    assert_eq!(removed.code, dlm_cli::EXIT_OK, "{}", removed.err);
    assert_eq!(removed.out, "accepted 2 downloads: 2, 3\n");
    assert_eq!(served.cli("list --json").json()["matching"], 1);
}

#[test]
fn the_settings_are_read_and_changed_and_the_queues_are_listed_stopped_and_started() {
    let served = Served::start();
    let settings = served.cli("settings get");
    assert_eq!(settings.code, dlm_cli::EXIT_OK, "{}", settings.err);
    let read: Value = serde_json::from_str(&settings.out).unwrap();
    assert_eq!(read["engine"]["background"], false, "{}", settings.out);
    assert!(settings.out.ends_with("}\n"), "{}", settings.out);

    let changed = served.cli(r#"settings set {"engine":{"background":true}}"#);
    assert_eq!(changed.code, dlm_cli::EXIT_OK, "{}", changed.err);
    let read: Value = serde_json::from_str(&changed.out).unwrap();
    assert_eq!(read["engine"]["background"], true, "{}", changed.out);
    assert_eq!(
        served.cli("settings get --json").json()["engine"]["background"],
        true
    );
    let refused = served.cli(r#"settings set {"engine":{"mode":"frantic"}}"#);
    assert_eq!(refused.code, dlm_cli::EXIT_REFUSED, "{}", refused.out);
    assert!(refused.err.contains("(bad_request)"), "{}", refused.err);

    let queues = served.cli("queues list");
    assert_eq!(queues.code, dlm_cli::EXIT_OK, "{}", queues.err);
    let lines: Vec<&str> = queues.out.lines().collect();
    assert_eq!(lines.len(), 2, "{}", queues.out);
    let heads: Vec<&str> = lines[0].split_whitespace().collect();
    assert_eq!(
        heads,
        [
            "id", "name", "state", "enabled", "at", "once", "waiting", "active", "all"
        ],
        "{}",
        queues.out
    );
    // The default queue, "Downloads", running and enabled, with nothing in it.
    let cells: Vec<&str> = lines[1].split_whitespace().collect();
    assert_eq!(
        cells,
        ["1", "Downloads", "running", "yes", "5", "0", "0", "0"],
        "{}",
        queues.out
    );
    assert!(lines[1].starts_with(" 1  Downloads  "), "{}", queues.out);

    let stopped = served.cli("queues stop 1");
    assert_eq!(stopped.code, dlm_cli::EXIT_OK, "{}", stopped.err);
    assert_eq!(stopped.out, "accepted 1 queue: 1\n");
    assert!(
        served
            .cli("queues list")
            .out
            .lines()
            .nth(1)
            .unwrap()
            .contains("  idle  ")
    );
    assert_eq!(
        served.cli("queues list --json").json()["queues"][0]["running"],
        false
    );
    let started = served.cli("queues start 1 7");
    assert_eq!(started.code, dlm_cli::EXIT_OK, "{}", started.err);
    assert!(
        started.out.starts_with("accepted 1 queue: 1\nrefused queue 7: "),
        "{}",
        started.out
    );
    assert_eq!(
        served.cli("queues list --json").json()["queues"][0]["running"],
        true
    );
    // The jobs of FFmpeg (Phase 9, subphase 9C): none on record; a cancel of one that is not
    // is the engine's refusal; a conversion of a download that is not on record too.
    let jobs = served.cli("jobs");
    assert_eq!(jobs.code, dlm_cli::EXIT_OK, "{}", jobs.err);
    assert_eq!(jobs.out, "no job is queued or running, and none has ended yet\n");
    assert_eq!(served.cli("jobs --json").json()["jobs"], serde_json::json!([]));
    let cancelled = served.cli("job cancel 12");
    assert_eq!(cancelled.code, dlm_cli::EXIT_REFUSED, "{}", cancelled.out);
    assert!(cancelled.err.contains("(not_found)"), "{}", cancelled.err);
    let converted = served.cli("convert 999 --remux mkv");
    assert_eq!(converted.code, dlm_cli::EXIT_REFUSED, "{}", converted.out);
    assert!(converted.err.contains("(not_found)"), "{}", converted.err);
    let mistaken = served.cli("convert 999 --remux avi");
    assert_eq!(mistaken.code, dlm_cli::EXIT_REFUSED, "{}", mistaken.out);
    assert!(mistaken.err.contains("mp4, mkv or webm"), "{}", mistaken.err);
    // The resource monitor (Phase 10, subphase 10A): one sample of the moment, with no rate,
    // and two samples followed through the topic over two seconds.
    let sample = served.cli("stats");
    assert_eq!(sample.code, dlm_cli::EXIT_OK, "{}", sample.err);
    assert!(sample.out.starts_with("processor - %"), "{}", sample.out);
    assert!(sample.out.contains("gpu unavailable"), "{}", sample.out);
    let as_json = served.cli("stats --json").json();
    assert_eq!(as_json["gpu"], "unavailable");
    assert!(as_json.get("interval_ms").is_none(), "{as_json}");
    assert!(as_json["pool_blocks_capacity"].as_u64().unwrap() > 0);
    let followed = served.cli("stats --follow 2 --json");
    assert_eq!(followed.code, dlm_cli::EXIT_OK, "{}", followed.err);
    let samples = followed.json();
    let samples = samples.as_array().unwrap();
    assert!(
        (1..=3).contains(&samples.len()),
        "{} samples in two seconds",
        samples.len()
    );
    assert!(
        samples
            .iter()
            .all(|sample| sample["interval_ms"].as_u64().is_some_and(|ms| ms >= 900)),
        "{samples:?}"
    );
}

#[test]
fn any_request_of_the_protocol_passes_through_and_a_refusal_is_the_engines_own() {
    let served = Served::start();
    let info = served.cli("request engine.info");
    assert_eq!(info.code, dlm_cli::EXIT_OK, "{}", info.err);
    let read: Value = serde_json::from_str(&info.out).unwrap();
    assert_eq!(read["protocol"], 1, "{}", info.out);
    assert!(info.out.contains("\n  \"protocol\": 1,\n"), "{}", info.out);

    let counted = served.cli(r#"request downloads.list {"length":0}"#);
    assert_eq!(counted.code, dlm_cli::EXIT_OK, "{}", counted.err);
    let read: Value = serde_json::from_str(&counted.out).unwrap();
    assert_eq!(read["matching"], 0);

    let unknown = served.cli("request nothing.here");
    assert_eq!(unknown.code, dlm_cli::EXIT_REFUSED, "{}", unknown.out);
    assert!(unknown.out.is_empty());
    assert!(unknown.err.contains("(unknown_method)"), "{}", unknown.err);
    let unknown_json = served.cli("request nothing.here --json");
    assert_eq!(unknown_json.code, dlm_cli::EXIT_REFUSED);
    assert_eq!(unknown_json.json()["error"]["code"], "unknown_method");
    assert!(unknown_json.err.is_empty());
}

#[test]
fn without_an_engine_the_client_says_so_and_exits_with_two() {
    // A folder of this test's own, whose doors nothing serves.
    let folder = test_support::scratch_dir();
    let status = run_cli("status", Some(folder.path()), "");
    assert_eq!(status.code, dlm_cli::EXIT_NO_ENGINE, "{}", status.err);
    assert_eq!(status.err, "packetloom-cli: no engine is running\n");
    assert!(status.out.is_empty());
    let as_json = run_cli("list --json", Some(folder.path()), "");
    assert_eq!(as_json.code, dlm_cli::EXIT_NO_ENGINE);
    assert_eq!(as_json.json()["error"]["code"], "engine_unavailable");
    assert!(as_json.err.is_empty());
    // Nothing was started: the doors are not served now either.
    let again = run_cli("status", Some(folder.path()), "");
    assert_eq!(again.code, dlm_cli::EXIT_NO_ENGINE);
}

#[test]
fn shutdown_ends_the_engine_in_order() {
    let mut served = Served::start();
    let shut = served.cli("shutdown");
    assert_eq!(shut.code, dlm_cli::EXIT_OK, "{}", shut.err);
    assert_eq!(
        shut.out,
        "the engine ends in order now: what is at work is queued again for its next start\n"
    );
    assert_eq!(served.finished(), Ended::ShutDown);
    let gone = served.cli("status");
    assert_eq!(gone.code, dlm_cli::EXIT_NO_ENGINE, "{}", gone.err);
}

#[test]
fn a_mistake_in_the_command_line_is_refused_before_anything_is_asked_and_help_and_version_answer_alone() {
    // No engine is needed for any of these, and none is reached for.
    let folder = test_support::scratch_dir();
    let mistaken = run_cli("list --length x", Some(folder.path()), "");
    assert_eq!(mistaken.code, dlm_cli::EXIT_REFUSED);
    assert!(
        mistaken
            .err
            .starts_with("packetloom-cli: --length needs a number"),
        "{}",
        mistaken.err
    );
    assert!(mistaken.err.contains("\nUsage:\n"), "{}", mistaken.err);
    assert!(mistaken.out.is_empty());
    let nothing = run_cli("", Some(folder.path()), "");
    assert_eq!(nothing.code, dlm_cli::EXIT_REFUSED);
    assert!(nothing.err.contains("a command is needed"), "{}", nothing.err);
    let no_input = run_cli("add -", Some(folder.path()), "\n\n");
    assert_eq!(no_input.code, dlm_cli::EXIT_REFUSED);
    assert!(no_input.err.contains("held no address"), "{}", no_input.err);

    let help = run_cli("--help", None, "");
    assert_eq!(help.code, dlm_cli::EXIT_OK);
    assert_eq!(help.out, dlm_cli::USAGE);
    let version = run_cli("--version", None, "");
    assert_eq!(version.code, dlm_cli::EXIT_OK);
    assert_eq!(
        version.out,
        format!("packetloom-cli {}\n", env!("CARGO_PKG_VERSION"))
    );
}
