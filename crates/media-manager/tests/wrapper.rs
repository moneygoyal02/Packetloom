//! The wrapper run against a real process (docs/phase-8-plan.md, section 4.5), through the
//! product's starter and `platform-services`: this test program copied under a tool's name is
//! the tool (`test_support::fake_tool`). Its `main` is its own, so that it can act as the tool
//! before any check runs.

// Test helpers outside `#[test]` functions may unwrap: a failure there should fail the check.
#![allow(clippy::unwrap_used)]

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use ipc_protocol::{AudioCodec, JsRuntime, Tool};
use media_manager::tools::{
    Argument, Inventory, Limits, Run, RunError, SystemStarter, ask_encoders, execute, make_folders,
};
use test_support::fake_tool;

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    if let Some(code) = fake_tool::act(&arguments) {
        std::process::exit(code);
    }
    test_support::checks::run(&[
        (
            "the_version_is_asked_through_the_wrapper_and_read",
            the_version_is_asked_through_the_wrapper_and_read,
        ),
        (
            "the_tool_runs_in_a_fresh_environment_in_the_working_folder",
            the_tool_runs_in_a_fresh_environment_in_the_working_folder,
        ),
        (
            "the_fixed_flags_come_first_and_the_address_last",
            the_fixed_flags_come_first_and_the_address_last,
        ),
        (
            "a_tool_that_goes_silent_is_ended_and_waited_for",
            a_tool_that_goes_silent_is_ended_and_waited_for,
        ),
        (
            "a_tool_that_prints_too_much_is_ended",
            a_tool_that_prints_too_much_is_ended,
        ),
        (
            "a_tool_that_outlasts_the_overall_limit_is_ended",
            a_tool_that_outlasts_the_overall_limit_is_ended,
        ),
        (
            "the_standard_errors_tail_names_neither_address_nor_file",
            the_standard_errors_tail_names_neither_address_nor_file,
        ),
        (
            "progress_lines_are_read_from_the_template",
            progress_lines_are_read_from_the_template,
        ),
        (
            "the_encoders_of_a_copy_of_ffmpeg_are_asked_once_and_read",
            the_encoders_of_a_copy_of_ffmpeg_are_asked_once_and_read,
        ),
    ]);
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("a runtime")
}

struct Stage {
    _scratch: test_support::TempDir,
    tools: PathBuf,
    work: PathBuf,
}

fn stage() -> Stage {
    let scratch = test_support::scratch_dir();
    let tools = scratch.path().join("tools");
    let work = scratch.path().join("work");
    std::fs::create_dir_all(&work).unwrap();
    make_folders(&tools).unwrap();
    Stage {
        _scratch: scratch,
        tools,
        work,
    }
}

fn a_run(stage: &Stage, tool: Tool, program: &Path) -> Run {
    Run::new(
        tool,
        program.to_path_buf(),
        stage.work.clone(),
        stage.tools.clone(),
    )
}

fn the_version_is_asked_through_the_wrapper_and_read() {
    let stage = stage();
    let yt_dlp = fake_tool::copy_as(&stage.tools.join("mine"), "yt-dlp");
    let node = fake_tool::copy_as(&stage.tools.join("mine"), "node");
    let ffprobe = fake_tool::copy_as(&stage.tools.join("mine"), "ffprobe");
    runtime().block_on(async {
        let outcome = execute(
            &SystemStarter,
            &a_run(&stage, Tool::YtDlp, &yt_dlp)
                .with(Argument::Version)
                .within(Limits::VERSION),
        )
        .await
        .unwrap();
        assert_eq!(outcome.code, Some(0));
        assert_eq!(
            media_manager::tools::version_in(Tool::YtDlp, None, &String::from_utf8_lossy(&outcome.stdout))
                .as_deref(),
            Some("2026.12.12")
        );
        let outcome = execute(
            &SystemStarter,
            &a_run(&stage, Tool::JsRuntime, &node)
                .with(Argument::Version)
                .within(Limits::VERSION),
        )
        .await
        .unwrap();
        assert_eq!(
            media_manager::tools::version_in(
                Tool::JsRuntime,
                Some(JsRuntime::Node),
                &String::from_utf8_lossy(&outcome.stdout)
            )
            .as_deref(),
            Some("22.12.0")
        );
        let outcome = execute(
            &SystemStarter,
            &a_run(&stage, Tool::Ffprobe, &ffprobe)
                .with(Argument::Version)
                .within(Limits::VERSION),
        )
        .await
        .unwrap();
        assert!(String::from_utf8_lossy(&outcome.stdout).starts_with("ffprobe version n9.1"));
        // A copy that says something else beside a file `says.txt`, with the code of `exit.txt`.
        std::fs::write(stage.tools.join("mine").join("says.txt"), "2025.06.01\n").unwrap();
        std::fs::write(stage.tools.join("mine").join("exit.txt"), "3\n").unwrap();
        let outcome = execute(
            &SystemStarter,
            &a_run(&stage, Tool::YtDlp, &yt_dlp)
                .with(Argument::Version)
                .within(Limits::VERSION),
        )
        .await
        .unwrap();
        assert_eq!(outcome.code, Some(3));
        assert_eq!(String::from_utf8_lossy(&outcome.stdout).trim(), "2025.06.01");
    });
}

fn the_tool_runs_in_a_fresh_environment_in_the_working_folder() {
    let stage = stage();
    let yt_dlp = fake_tool::copy_as(&stage.tools.join("yt_dlp").join("2026.12.12"), "yt-dlp");
    runtime().block_on(async {
        let outcome = execute(
            &SystemStarter,
            &a_run(&stage, Tool::YtDlp, &yt_dlp).for_address("fake:env"),
        )
        .await
        .unwrap();
        assert_eq!(outcome.code, Some(0));
        let printed = String::from_utf8_lossy(&outcome.stdout).into_owned();
        let value = |name: &str| -> Option<String> {
            printed
                .lines()
                .find_map(|line| line.strip_prefix(&format!("{name}=")).map(str::to_owned))
        };
        let own_folder = yt_dlp.parent().unwrap().display().to_string();
        let names = platform_services::processes::TOOL_ENVIRONMENT;
        assert_eq!(
            value(names.path).as_deref(),
            Some(own_folder.as_str()),
            "{printed}"
        );
        let same_folder = |a: &Path, b: &Path| a.canonicalize().ok() == b.canonicalize().ok();
        assert!(
            same_folder(&PathBuf::from(value("CWD").unwrap_or_default()), &stage.work),
            "{printed}"
        );
        for name in names.temporary {
            assert_eq!(
                value(name).map(PathBuf::from),
                Some(stage.tools.join("tmp")),
                "{name}"
            );
        }
        assert_eq!(
            value(names.home).map(PathBuf::from),
            Some(stage.tools.join("home"))
        );
        for name in names.system {
            assert!(value(name).is_some(), "{name}");
        }
        for (name, fixed) in names.fixed {
            assert_eq!(value(name).as_deref(), Some(*fixed), "{name}");
        }
        // Nothing of this process's own session: its profile, its temporary folder, its
        // path, its user's name. What the system's variables hold may stand in others of
        // ours (the drive of the system in `HOMEDRIVE`, say), and a value the wrapper fixes
        // may be this process's own as well (`LANG` on a runner): both are passed over.
        let system_values: Vec<String> = names
            .system
            .iter()
            .filter_map(|name| std::env::var(name).ok())
            .collect();
        let fixed_values: Vec<&str> = names.fixed.iter().map(|(_, value)| *value).collect();
        for (name, value_of_ours) in std::env::vars() {
            if names.system.contains(&name.as_str())
                || value_of_ours.is_empty()
                || system_values.contains(&value_of_ours)
                || fixed_values.contains(&value_of_ours.as_str())
            {
                continue;
            }
            assert!(
                !printed.contains(&format!("={value_of_ours}\n")),
                "{name} of this process reached the tool"
            );
        }
        for name in ["USERNAME", "USER", "LOGNAME", "PATHEXT", "PYTHONPATH"] {
            assert!(value(name).is_none(), "{name}");
        }
        // Fewer than a dozen variables in all: nothing inherited.
        assert!(printed.lines().count() < 12, "{printed}");
    });
}

fn the_fixed_flags_come_first_and_the_address_last() {
    let stage = stage();
    let yt_dlp = fake_tool::copy_as(&stage.tools.join("mine"), "yt-dlp");
    runtime().block_on(async {
        let run = a_run(&stage, Tool::YtDlp, &yt_dlp)
            .with(Argument::DumpSingleJson)
            .with(Argument::NoPlaylist)
            .with(Argument::JsRuntime {
                runtime: JsRuntime::Node,
                path: stage.tools.join("node.exe"),
            })
            .for_address("fake:args");
        let outcome = execute(&SystemStarter, &run).await.unwrap();
        let printed: Vec<&str> = std::str::from_utf8(&outcome.stdout).unwrap().lines().collect();
        assert_eq!(printed[0], "--ignore-config");
        assert_eq!(printed[1], "--no-plugin-dirs");
        assert_eq!(printed[2], "--no-remote-components");
        assert!(printed.contains(&"--dump-single-json"));
        assert_eq!(printed[printed.len() - 2], "--");
        assert_eq!(printed[printed.len() - 1], "fake:args");
        assert_eq!(printed.iter().filter(|word| **word == "--").count(), 1);
    });
}

fn a_tool_that_goes_silent_is_ended_and_waited_for() {
    let stage = stage();
    let yt_dlp = fake_tool::copy_as(&stage.tools.join("mine"), "yt-dlp");
    runtime().block_on(async {
        let limits = Limits {
            stall: Duration::from_millis(400),
            overall: Some(Duration::from_secs(30)),
            output: 1024,
        };
        let began = Instant::now();
        let ended = execute(
            &SystemStarter,
            &a_run(&stage, Tool::YtDlp, &yt_dlp)
                .within(limits)
                .for_address("fake:sleep:20000"),
        )
        .await;
        let took = began.elapsed();
        assert!(matches!(ended, Err(RunError::Stalled(_))), "{ended:?}");
        // Ended at the stall limit and not at the tool's own end, twenty seconds on.
        assert!(took < Duration::from_secs(10), "{took:?}");
        // The copy can be removed at once: the system has let go of the process.
        std::fs::remove_file(&yt_dlp).unwrap();
    });
}

fn a_tool_that_prints_too_much_is_ended() {
    let stage = stage();
    let yt_dlp = fake_tool::copy_as(&stage.tools.join("mine"), "yt-dlp");
    runtime().block_on(async {
        let limits = Limits {
            stall: Duration::from_secs(30),
            overall: Some(Duration::from_secs(30)),
            output: 64 * 1024,
        };
        let ended = execute(
            &SystemStarter,
            &a_run(&stage, Tool::YtDlp, &yt_dlp)
                .within(limits)
                .for_address("fake:spew:4000000"),
        )
        .await;
        assert!(
            matches!(ended, Err(RunError::OutputTooLarge { limit }) if limit == 64 * 1024),
            "{ended:?}"
        );
        // Within the cap, all of it is read.
        let outcome = execute(
            &SystemStarter,
            &a_run(&stage, Tool::YtDlp, &yt_dlp)
                .within(limits)
                .for_address("fake:spew:60000"),
        )
        .await
        .unwrap();
        assert_eq!(outcome.stdout.len(), 60_000);
        assert_eq!(outcome.code, Some(0));
    });
}

fn a_tool_that_outlasts_the_overall_limit_is_ended() {
    let stage = stage();
    let yt_dlp = fake_tool::copy_as(&stage.tools.join("mine"), "yt-dlp");
    runtime().block_on(async {
        let limits = Limits {
            stall: Duration::from_secs(30),
            overall: Some(Duration::from_millis(500)),
            output: 1024,
        };
        let began = Instant::now();
        let ended = execute(
            &SystemStarter,
            &a_run(&stage, Tool::YtDlp, &yt_dlp)
                .within(limits)
                .for_address("fake:sleep:20000"),
        )
        .await;
        assert!(matches!(ended, Err(RunError::TimedOut(_))), "{ended:?}");
        assert!(began.elapsed() < Duration::from_secs(10));
    });
}

fn the_standard_errors_tail_names_neither_address_nor_file() {
    let stage = stage();
    let yt_dlp = fake_tool::copy_as(&stage.tools.join("mine"), "yt-dlp");
    runtime().block_on(async {
        let outcome = execute(
            &SystemStarter,
            &a_run(&stage, Tool::YtDlp, &yt_dlp).for_address("fake:stderr"),
        )
        .await
        .unwrap();
        assert_eq!(outcome.code, Some(1));
        assert!(
            outcome
                .stderr_tail
                .contains("Unable to download <address>: HTTP Error 403"),
            "{}",
            outcome.stderr_tail
        );
        assert!(
            outcome.stderr_tail.contains("Destination: <path>"),
            "{}",
            outcome.stderr_tail
        );
        assert!(!outcome.stderr_tail.contains("secret-7f3a"));
        assert!(!outcome.stderr_tail.contains("holiday"));
    });
}

fn progress_lines_are_read_from_the_template() {
    let stage = stage();
    let yt_dlp = fake_tool::copy_as(&stage.tools.join("mine"), "yt-dlp");
    runtime().block_on(async {
        let outcome = execute(
            &SystemStarter,
            &a_run(&stage, Tool::YtDlp, &yt_dlp)
                .with(Argument::Progress)
                .for_address("fake:progress"),
        )
        .await
        .unwrap();
        let progress: Vec<media_manager::tools::Progress> = std::str::from_utf8(&outcome.stdout)
            .unwrap()
            .lines()
            .filter_map(media_manager::tools::Progress::parse)
            .collect();
        assert_eq!(progress.len(), 3);
        assert_eq!(progress[0].downloaded, Some(1_024));
        assert_eq!(progress[0].total, None);
        assert_eq!(progress[1].total, Some(1_048_576));
        assert_eq!(progress[1].speed, Some(2_160_446));
        assert_eq!(progress[2].eta, None);
    });
}

/// A copy of FFmpeg is asked for its encoders through the wrapper (Phase 9, subphase 9A): the
/// stand-in's usual list, read into the names the program knows; a list beside the program
/// instead, where there is one; and the inventory asking once and remembering.
fn the_encoders_of_a_copy_of_ffmpeg_are_asked_once_and_read() {
    let stage = stage();
    let ffmpeg = fake_tool::copy_as(&stage.tools.join("mine"), "ffmpeg");
    runtime().block_on(async {
        let encoders = ask_encoders(&SystemStarter, &stage.tools, &ffmpeg).await.unwrap();
        assert_eq!(
            encoders.audio_codecs(),
            [
                AudioCodec::Aac,
                AudioCodec::Opus,
                AudioCodec::Mp3,
                AudioCodec::Flac
            ]
        );
        assert_eq!(encoders.h264_encoders(), ["libopenh264"]);

        // The inventory: the version first (a copy that says none is not FFmpeg), then the
        // list, once; a copy whose list beside it names fewer is read as it says.
        let inventory = Inventory::new(stage.tools.clone(), std::sync::Arc::new(SystemStarter));
        let known = inventory.encoders_of(&ffmpeg).await.unwrap();
        assert_eq!(known, encoders);
        std::fs::write(
            stage.tools.join("mine").join("encoders.txt"),
            "Encoders:\n ------\n A....D aac                  AAC (Advanced Audio Coding)\n",
        )
        .unwrap();
        // Remembered: the file beside the program changes nothing until the program does.
        assert_eq!(inventory.encoders_of(&ffmpeg).await.unwrap(), encoders);
        let fresh = Inventory::new(stage.tools.clone(), std::sync::Arc::new(SystemStarter));
        let fewer = fresh.encoders_of(&ffmpeg).await.unwrap();
        assert_eq!(fewer.audio_codecs(), [AudioCodec::Aac]);
        assert!(fewer.h264_encoders().is_empty());
        // A program that is not FFmpeg has no encoders, whatever it would list.
        let yt_dlp = fake_tool::copy_as(&stage.tools.join("other"), "yt-dlp");
        assert!(fresh.encoders_of(&yt_dlp).await.is_none());
    });
}
