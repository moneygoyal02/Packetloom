//! The sandbox's cost (Phase 11, subphase 11H; docs/phase-11-plan.md, section 9; docs/roadmap.md,
//! D171, point 3): what the floor of the tools' sandbox costs a job of the media manager, measured
//! as the plan asks, a remux and a transcode through the stand-in for FFmpeg, under the floor
//! against without it, three rounds in turns, the elapsed and the processor time of each. The
//! product has no way of starting a tool without the floor
//! (`platform_services::processes::start_tool` takes the floor of this system for every tool),
//! so "under the floor" is the product's own starter, called as the media manager calls it,
//! with the environment, the folders and the reach a job of FFmpeg is given, and "without it"
//! is a bare start of the same stand-in with the same arguments, environment and folder by this
//! tool's own starter (`process.rs`). The comparison holds the floor and the starter together,
//! which is what a job of the product pays beyond a bare run; on Linux that is the seccomp
//! filter and the Landlock ruleset, built in the starter and put on the tool in its own process
//! before the program replaces it, and the filter run on every call the tool makes after that.
//!
//! The stand-in (`test_support::fake_tool`, the test program `media` of `service-host` copied
//! under the name `ffmpeg`) writes its output to the length of its input in steps, with a block
//! of progress on its standard output after each, as the tool does; `job.txt` beside it says
//! how. The remux writes 64 MiB in 256 steps with no wait, a job of the disk and of the calls
//! that write; the transcode keeps a processor busy between forty steps over 16 MiB, a job of
//! the processor. One run of each, bare, warms the machine up first and is not counted; then
//! the rounds, the order of the two ways turning with each. The floor is judged on the least
//! elapsed of the runs each way, which carries the least of the machine's own noise, and the
//! means and the processor times are said beside. Nothing here reaches the network, and the
//! folders of a run keep to `target/tmp/sandbox-cost` and are removed at the end.
//!
//! ```text
//! cargo xtask sandbox-cost [--rounds <n>] [--skip-build] [--results <file>]
//! ```

use std::ffi::OsString;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use platform_services::processes::{Reach, Restraint, start_tool, tool_environment};
use platform_services::sandbox::floor_of_this_system;

use crate::killloop::programs;
use crate::process;

const USAGE: &str = "\
usage: cargo xtask sandbox-cost [--rounds <n>] [--skip-build] [--results <file>]

--rounds <n>      how many rounds, each a remux and a transcode under the floor and without it,
                  in turns. 3 without it
--skip-build      use the programs as they were last built
--results <file>  write every run's numbers and the summary to this file";

const MIB: u64 = 1024 * 1024;

/// What a job of the stand-in may take before it is given up on.
const PATIENCE: Duration = Duration::from_secs(300);

/// How often a running stand-in is looked at for its end.
const LOOK_EVERY: Duration = Duration::from_millis(1);

/// The share of a job's time the plan allows the floor: "no target but that the floor costs
/// less than 5 per cent of a job's time" (docs/phase-11-plan.md, section 9).
const ALLOWED_SHARE: f64 = 0.05;

/// The ticks a second of the times in `/proc/<pid>/stat`: the kernel's `USER_HZ`, a hundred on
/// every Linux.
const TICKS_A_SECOND: u64 = 100;

/// The flags fixed for every job of FFmpeg, as the media manager renders them
/// (`crates/media-manager/src/tools/run.rs`, `FFMPEG_FIXED_FLAGS`).
const FIXED_FLAGS: &[&str] = &["-hide_banner", "-nostdin", "-nostats", "-loglevel", "error", "-y"];

/// The two jobs of the measurement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Job {
    Remux,
    Transcode,
}

impl Job {
    const ALL: [Self; 2] = [Self::Remux, Self::Transcode];

    fn word(self) -> &'static str {
        match self {
            Self::Remux => "remux",
            Self::Transcode => "transcode",
        }
    }

    /// The length of the input, which is the length of the output the stand-in writes.
    fn input_bytes(self) -> u64 {
        match self {
            Self::Remux => 64 * MIB,
            Self::Transcode => 16 * MIB,
        }
    }

    /// What `job.txt` beside the stand-in says for this job.
    fn script(self) -> &'static str {
        match self {
            Self::Remux => "steps=256\nms=0\n",
            Self::Transcode => "steps=40\nms=25\nbusy=1\n",
        }
    }

    /// The arguments of the job after the fixed flags and before `-progress`: what a remux and
    /// a transcode of the media manager say, as far as it matters here (the stand-in reads
    /// `-i`, `-progress` and the output alone).
    fn own_arguments(self) -> &'static [&'static str] {
        match self {
            Self::Remux => &[
                "-map",
                "0:v?",
                "-map",
                "0:a?",
                "-c",
                "copy",
                "-movflags",
                "+faststart",
            ],
            Self::Transcode => &["-map", "0:a?", "-vn", "-c:a", "aac", "-b:a", "160k"],
        }
    }
}

/// How a run starts the stand-in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Way {
    /// The product's starter, with the floor of this system's sandbox.
    UnderTheFloor,
    /// This tool's own bare start of the same program.
    Bare,
}

impl Way {
    fn word(self) -> &'static str {
        match self {
            Self::UnderTheFloor => "under the floor",
            Self::Bare => "bare",
        }
    }
}

/// What one run of the stand-in cost.
#[derive(Debug, Clone, Copy)]
struct Cost {
    elapsed: Duration,
    /// The processor time of the tool's process, user and system, where the system says it
    /// (Linux: `/proc/<pid>/stat`, read when the process has ended and is not yet reaped).
    processor: Option<Duration>,
}

/// What `/proc/<pid>/stat` says of a process.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Look {
    Running,
    /// Ended and not yet reaped: its times are whole.
    Ended(Duration),
    /// No `/proc` on this system, or the process is gone.
    Unreadable,
}

/// One look at the process `id`: the state and the times of `/proc/<pid>/stat` (`proc(5)`),
/// whose fields after the name in parentheses begin with the state; `utime` and `stime` are the
/// fourteenth and the fifteenth of the file, in ticks of `USER_HZ`.
fn look_at(id: u32) -> Look {
    match std::fs::read_to_string(format!("/proc/{id}/stat")) {
        Ok(stat) => parse_stat(&stat),
        Err(_) => Look::Unreadable,
    }
}

/// What one line of `/proc/<pid>/stat` says.
fn parse_stat(stat: &str) -> Look {
    let Some(after_the_name) = stat.rfind(')').map(|at| &stat[at + 1..]) else {
        return Look::Unreadable;
    };
    let fields: Vec<&str> = after_the_name.split_whitespace().collect();
    match fields.first() {
        Some(&"Z" | &"X") => {
            let ticks = |index: usize| -> u64 {
                fields
                    .get(index)
                    .and_then(|field| field.parse().ok())
                    .unwrap_or(0)
            };
            let total = ticks(11) + ticks(12);
            Look::Ended(Duration::from_millis(total * 1000 / TICKS_A_SECOND))
        }
        Some(_) => Look::Running,
        None => Look::Unreadable,
    }
}

/// What the run was told.
struct Options {
    rounds: u64,
    skip_build: bool,
    results: Option<PathBuf>,
}

fn options(arguments: &[String]) -> Result<Options, String> {
    let mut options = Options {
        rounds: 3,
        skip_build: false,
        results: None,
    };
    let mut words = arguments.iter();
    while let Some(word) = words.next() {
        match word.as_str() {
            "--rounds" => {
                let text = words
                    .next()
                    .ok_or_else(|| format!("--rounds needs a value\n\n{USAGE}"))?;
                options.rounds = text
                    .parse::<u64>()
                    .ok()
                    .filter(|rounds| *rounds > 0)
                    .ok_or_else(|| format!("--rounds needs a whole number above zero, not `{text}`"))?;
            }
            "--skip-build" => options.skip_build = true,
            "--results" => {
                let text = words
                    .next()
                    .ok_or_else(|| format!("--results needs a value\n\n{USAGE}"))?;
                options.results = Some(PathBuf::from(text));
            }
            other => return Err(format!("unknown option `{other}`\n\n{USAGE}")),
        }
    }
    Ok(options)
}

/// The folders of a run: the stand-in under the tool's name with its script beside it, and the
/// working folder of the jobs with the inputs and the outputs.
struct Folders {
    root: PathBuf,
    tools: PathBuf,
    work: PathBuf,
    program: PathBuf,
}

impl Folders {
    fn make(repository: &Path, stand_in: &Path) -> Result<Self, String> {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| since.as_secs());
        let root = repository
            .join("target")
            .join("tmp")
            .join("sandbox-cost")
            .join(stamp.to_string());
        let tools = root.join("tools");
        let work = root.join("work");
        for folder in [&tools, &work, &tools.join("tmp"), &tools.join("home")] {
            std::fs::create_dir_all(folder)
                .map_err(|error| format!("{} could not be made: {error}", folder.display()))?;
        }
        let program = tools.join(format!("ffmpeg{}", std::env::consts::EXE_SUFFIX));
        std::fs::copy(stand_in, &program).map_err(|error| {
            format!(
                "{} could not be copied to {}: {error}",
                stand_in.display(),
                program.display()
            )
        })?;
        let folders = Self {
            root,
            tools,
            work,
            program,
        };
        for job in Job::ALL {
            // The stand-in reads the length of its input and nothing else of it.
            let input = folders.input_of(job);
            let file = std::fs::File::create(&input)
                .map_err(|error| format!("{} could not be made: {error}", input.display()))?;
            file.set_len(job.input_bytes())
                .map_err(|error| format!("{} could not be given its length: {error}", input.display()))?;
        }
        Ok(folders)
    }

    fn input_of(&self, job: Job) -> PathBuf {
        self.work.join(format!("{}-input.bin", job.word()))
    }

    fn output_of(&self, job: Job, way: Way, round: u64) -> PathBuf {
        let way = match way {
            Way::UnderTheFloor => "floor",
            Way::Bare => "bare",
        };
        self.work.join(format!("{}-{way}-{round}.mp4.part", job.word()))
    }

    /// Where the tool may reach, as the media manager gives a job of FFmpeg: its working
    /// folder, and the temporary folder and the profile of the tools; no network
    /// (`crates/media-manager/src/tools/run.rs`, `Run::reach`).
    fn reach(&self) -> Reach {
        Reach {
            writes: vec![self.work.clone(), self.tools.join("tmp"), self.tools.join("home")],
            network: false,
        }
    }
}

pub fn run(repository: &Path, arguments: &[String]) -> Result<(), String> {
    let options = options(arguments)?;
    let programs = programs(repository, false, true, options.skip_build)?;
    let stand_in = programs
        .stand_in
        .as_deref()
        .ok_or("the stand-in has not been built")?;
    let folders = Folders::make(repository, stand_in)?;
    let mut report = String::new();
    let mut say = |line: &str| {
        println!("{line}");
        let _ = writeln!(report, "{line}");
    };
    say(&format!(
        "the sandbox's cost: {} rounds of a remux and a transcode through the stand-in, under the floor and bare, in turns; the floor of this system: {}",
        options.rounds,
        floor_of_this_system()
    ));
    let environment = tool_environment(&folders.program, &folders.tools);
    let mut costs: Vec<(Job, Way, Cost)> = Vec::new();
    let mut problems: Vec<String> = Vec::new();
    // One run of each job first, bare and not counted: the first start of a program on a
    // machine finds its pages cold, and the first run of the measurement would carry that
    // whichever way went first.
    for job in Job::ALL {
        let warmed = std::fs::write(folders.tools.join("job.txt"), job.script())
            .map_err(|error| format!("the job's script could not be written: {error}"))
            .and_then(|()| one_run(&folders, &environment, job, Way::Bare, 0));
        match warmed {
            Ok(cost) => say(&format!(
                "warming up, {} bare: {:.1} ms elapsed (not counted)",
                job.word(),
                cost.elapsed.as_secs_f64() * 1000.0
            )),
            Err(error) => {
                say(&format!("warming up, {} bare: {error}", job.word()));
                problems.push(error);
            }
        }
    }
    'rounds: for round in 1..=options.rounds {
        if !problems.is_empty() {
            break;
        }
        // The order turns with the round, so that neither way is always the one that finds the
        // cache cold or the disk busy with the other's output.
        let ways = if round % 2 == 1 {
            [Way::UnderTheFloor, Way::Bare]
        } else {
            [Way::Bare, Way::UnderTheFloor]
        };
        for job in Job::ALL {
            if let Err(error) = std::fs::write(folders.tools.join("job.txt"), job.script()) {
                problems.push(format!("the job's script could not be written: {error}"));
                break 'rounds;
            }
            for way in ways {
                match one_run(&folders, &environment, job, way, round) {
                    Ok(cost) => {
                        say(&format!(
                            "round {round}, {} {}: {:.1} ms elapsed, processor {}",
                            job.word(),
                            way.word(),
                            cost.elapsed.as_secs_f64() * 1000.0,
                            cost.processor.map_or_else(
                                || "not read on this system".to_owned(),
                                |time| format!("{} ms", time.as_millis())
                            )
                        ));
                        costs.push((job, way, cost));
                    }
                    Err(error) => {
                        say(&format!("round {round}, {} {}: {error}", job.word(), way.word()));
                        problems.push(error);
                        break 'rounds;
                    }
                }
            }
        }
    }
    for job in Job::ALL {
        let of = |way: Way| -> Vec<Cost> {
            costs
                .iter()
                .filter(|(cost_job, cost_way, _)| *cost_job == job && *cost_way == way)
                .map(|(_, _, cost)| *cost)
                .collect()
        };
        let floor = of(Way::UnderTheFloor);
        let bare = of(Way::Bare);
        if floor.is_empty() || bare.is_empty() {
            continue;
        }
        // The least of the runs each way is what the job costs with the least of the machine's
        // own noise in it (the disk, the other work of the moment), and the floor is judged on
        // it; the means are said beside.
        let least = |costs: &[Cost]| -> f64 {
            costs
                .iter()
                .map(|cost| cost.elapsed.as_secs_f64())
                .fold(f64::INFINITY, f64::min)
        };
        let (floor_least, bare_least) = (least(&floor), least(&bare));
        let (floor_mean, bare_mean) = (
            mean(floor.iter().map(|cost| cost.elapsed.as_secs_f64())),
            mean(bare.iter().map(|cost| cost.elapsed.as_secs_f64())),
        );
        let share = (floor_least - bare_least) / bare_least;
        let processor = match (
            mean_of_some(floor.iter().map(|cost| cost.processor)),
            mean_of_some(bare.iter().map(|cost| cost.processor)),
        ) {
            (Some(under), Some(without)) if without > 0.0 => format!(
                "processor {:.0} ms against {:.0} ms on the mean ({:+.1} %)",
                under * 1000.0,
                without * 1000.0,
                (under - without) / without * 100.0
            ),
            _ => "processor time not read on this system".to_owned(),
        };
        say(&format!(
            "{}: the least elapsed {:.1} ms under the floor against {:.1} ms bare, the floor {:+.1} % of the bare job (within {:.0} %: {}); the mean {:.1} ms against {:.1} ms; {processor}; {} runs each way",
            job.word(),
            floor_least * 1000.0,
            bare_least * 1000.0,
            share * 100.0,
            ALLOWED_SHARE * 100.0,
            if share <= ALLOWED_SHARE { "yes" } else { "NO" },
            floor_mean * 1000.0,
            bare_mean * 1000.0,
            floor.len()
        ));
    }
    if let Some(results) = &options.results {
        std::fs::write(results, &report)
            .map_err(|error| format!("{} could not be written: {error}", results.display()))?;
    }
    if problems.is_empty() {
        std::fs::remove_dir_all(&folders.root)
            .map_err(|error| format!("{} could not be removed: {error}", folders.root.display()))?;
        println!("sandbox-cost: measured");
        Ok(())
    } else {
        println!("the folders of the run are kept: {}", folders.root.display());
        Err(format!("the measurement found {} problem(s)", problems.len()))
    }
}

fn mean(values: impl Iterator<Item = f64>) -> f64 {
    let (sum, count) = values.fold((0.0, 0_u32), |(sum, count), value| (sum + value, count + 1));
    if count == 0 { 0.0 } else { sum / f64::from(count) }
}

/// The mean of the readings, in seconds; `None` where any is missing.
fn mean_of_some(values: impl Iterator<Item = Option<Duration>>) -> Option<f64> {
    let values: Option<Vec<Duration>> = values.collect();
    let values = values?;
    (!values.is_empty()).then(|| mean(values.iter().map(Duration::as_secs_f64)))
}

/// The command line of a job, as the media manager renders it as far as it matters here.
fn arguments_of(folders: &Folders, job: Job, output: &Path) -> Vec<OsString> {
    let mut arguments: Vec<OsString> = FIXED_FLAGS.iter().map(OsString::from).collect();
    arguments.push("-i".into());
    arguments.push(folders.input_of(job).into_os_string());
    arguments.extend(job.own_arguments().iter().map(OsString::from));
    arguments.push("-progress".into());
    arguments.push("pipe:1".into());
    arguments.push("-stats_period".into());
    arguments.push("0.5".into());
    arguments.push("-f".into());
    arguments.push("mp4".into());
    arguments.push(output.as_os_str().to_owned());
    arguments
}

/// One run of the stand-in, one way, and what it cost; the output is judged to be whole and
/// removed, with the stand-in's own note of the run.
fn one_run(
    folders: &Folders,
    environment: &[(OsString, OsString)],
    job: Job,
    way: Way,
    round: u64,
) -> Result<Cost, String> {
    let output = folders.output_of(job, way, round);
    let arguments = arguments_of(folders, job, &output);
    let cost = match way {
        Way::UnderTheFloor => under_the_floor(folders, &arguments, environment)?,
        Way::Bare => bare(folders, &arguments, environment)?,
    };
    let length = std::fs::metadata(&output)
        .map(|metadata| metadata.len())
        .map_err(|error| format!("{} was not written: {error}", output.display()))?;
    if length != job.input_bytes() {
        return Err(format!(
            "{} holds {length} bytes where the job writes {}",
            output.display(),
            job.input_bytes()
        ));
    }
    let _ = std::fs::remove_file(&output);
    let mut runs = output.into_os_string();
    runs.push(".runs");
    let _ = std::fs::remove_file(runs);
    Ok(cost)
}

/// The product's starter: the floor of this system's sandbox on the tool, no cap (so that the
/// niceness a capped mode gives a tool's group does not enter the comparison), and the reach
/// of a job. The process is looked at in `/proc` until it has ended and is not yet reaped, so
/// that its times are read whole; where there is no `/proc`, the wait alone gives the elapsed.
fn under_the_floor(
    folders: &Folders,
    arguments: &[OsString],
    environment: &[(OsString, OsString)],
) -> Result<Cost, String> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| format!("the runtime could not be started: {error}"))?;
    let reach = folders.reach();
    runtime.block_on(async {
        let began = Instant::now();
        let mut tool = start_tool(
            &folders.program,
            arguments,
            environment,
            &folders.work,
            Restraint::NONE,
            &reach,
        )
        .map_err(|error| format!("the product's starter could not start the stand-in: {error}"))?;
        let id = tool.id();
        // What the tool prints is read to its end, as the media manager reads it, so that a
        // full pipe never holds it.
        let stdout = tool.take_stdout();
        let stderr = tool.take_stderr();
        let printed = tokio::spawn(async move {
            use tokio::io::AsyncReadExt as _;
            let mut bytes = Vec::new();
            if let Some(mut stdout) = stdout {
                let _ = stdout.read_to_end(&mut bytes).await;
            }
            bytes
        });
        let errors = tokio::spawn(async move {
            use tokio::io::AsyncReadExt as _;
            let mut bytes = Vec::new();
            if let Some(mut stderr) = stderr {
                let _ = stderr.read_to_end(&mut bytes).await;
            }
            bytes
        });
        let mut processor = None;
        let elapsed = loop {
            match id.map_or(Look::Unreadable, look_at) {
                Look::Ended(time) => {
                    processor = Some(time);
                    break began.elapsed();
                }
                Look::Running => {
                    if began.elapsed() > PATIENCE {
                        tool.end().await;
                        return Err("the stand-in did not end within the patience under the floor".to_owned());
                    }
                    tokio::time::sleep(LOOK_EVERY).await;
                }
                Look::Unreadable => {
                    let _ = tokio::time::timeout(PATIENCE, tool.wait()).await;
                    break began.elapsed();
                }
            }
        };
        let code = tool
            .wait()
            .await
            .map_err(|error| format!("the stand-in could not be waited for: {error}"))?;
        let _ = printed.await;
        let errors = errors.await.unwrap_or_default();
        if code != Some(0) {
            return Err(format!(
                "the stand-in ended with {code:?} under the floor: {}",
                String::from_utf8_lossy(&errors).trim()
            ));
        }
        Ok(Cost { elapsed, processor })
    })
}

/// This tool's own bare start of the stand-in: the same arguments, environment and folder, and
/// nothing of the floor.
fn bare(
    folders: &Folders,
    arguments: &[OsString],
    environment: &[(OsString, OsString)],
) -> Result<Cost, String> {
    let began = Instant::now();
    let mut running =
        process::start_in_a_fresh_environment(&folders.program, arguments, environment, &folders.work)?;
    let id = running.id();
    let mut processor = None;
    let elapsed = loop {
        match look_at(id) {
            Look::Ended(time) => {
                processor = Some(time);
                break began.elapsed();
            }
            Look::Running => {
                if began.elapsed() > PATIENCE {
                    let _ = running.end_by_force();
                    return Err("the stand-in did not end within the patience bare".to_owned());
                }
                std::thread::sleep(LOOK_EVERY);
            }
            Look::Unreadable => {
                running.wait(PATIENCE)?;
                break began.elapsed();
            }
        }
    };
    let code = running.wait(PATIENCE)?;
    if code != Some(0) {
        return Err(format!(
            "the stand-in ended with {code:?} bare: {}",
            running.errors().join(" ")
        ));
    }
    Ok(Cost { elapsed, processor })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The fields of `/proc/<pid>/stat` are read after the name, which may hold spaces and
    /// parentheses: a process that has ended gives its times, one that runs none.
    #[test]
    fn the_times_of_a_process_are_read_once_it_has_ended() {
        assert_eq!(
            parse_stat("1 (a b) Z 0 0 0 0 0 0 0 0 0 0 150 50 0 0"),
            Look::Ended(Duration::from_secs(2))
        );
        assert_eq!(
            parse_stat("1 (a) S 0 0 0 0 0 0 0 0 0 0 150 50 0 0"),
            Look::Running
        );
        assert_eq!(parse_stat("nothing"), Look::Unreadable);
        // This process itself runs, and says so.
        assert_eq!(
            look_at(std::process::id()),
            if std::path::Path::new("/proc/self/stat").is_file() {
                Look::Running
            } else {
                Look::Unreadable
            }
        );
    }
}
