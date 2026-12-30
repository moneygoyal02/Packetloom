//! The wrapper run against a real process (docs/phase-8-plan.md, section 4.5), through the
//! product's starter and `platform-services`: this test program copied under a tool's name is
//! the tool (`test_support::fake_tool`). Its `main` is its own, so that it can act as the tool
//! before any check runs.

// Test helpers outside `#[test]` functions may unwrap: a failure there should fail the check.
#![allow(clippy::unwrap_used)]

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use ipc_protocol::{AudioCodec, JsRuntime, ResourceMode, Tool};
use media_manager::jobs::{
    MergeOrder, Share, StreamType, Watch, container_of_pair, merge_run, probe_file, probe_file_run, run_job,
    verify_merge,
};
use media_manager::media::TransferEnd;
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
            "addresses_and_names_that_look_like_options_reach_the_tool_as_values_and_never_as_options",
            addresses_and_names_that_look_like_options_reach_the_tool_as_values_and_never_as_options,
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
        (
            "a_merge_is_followed_through_its_progress_probed_and_verified",
            a_merge_is_followed_through_its_progress_probed_and_verified,
        ),
        (
            "a_job_that_goes_silent_is_ended_unless_it_writes_its_output_meanwhile",
            a_job_that_goes_silent_is_ended_unless_it_writes_its_output_meanwhile,
        ),
        (
            "under_the_economy_cap_a_busy_job_keeps_its_half_second_of_progress_far_from_the_stall_limit",
            under_the_economy_cap_a_busy_job_keeps_its_half_second_of_progress_far_from_the_stall_limit,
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
        // may be this process's own as well (`LANG` on a runner): both are passed over. So
        // is a variable the system itself puts into every process that loads its frameworks
        // (`__CF_USER_TEXT_ENCODING` on macOS, made from the user's id in the tool itself):
        // the tool shows it with the same value as this process, and inherited nothing.
        let system_values: Vec<String> = names
            .system
            .iter()
            .filter_map(|name| std::env::var(name).ok())
            .collect();
        let fixed_values: Vec<&str> = names.fixed.iter().map(|(_, value)| *value).collect();
        for (name, value_of_ours) in std::env::vars() {
            if names.system.contains(&name.as_str())
                || names.of_the_system_itself.contains(&name.as_str())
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
        // A variable of the system's own that the tool shows is the one the system makes
        // there, and not another of this process's under its name.
        for name in names.of_the_system_itself {
            if let (Some(shown), Ok(ours)) = (value(name), std::env::var(name)) {
                assert_eq!(shown, ours, "{name}: the system makes the same value in both");
            }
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

/// The options the pinned release lists in its `--help` (`tests/fixtures/yt-dlp-2026.12.12-
/// options.txt`), as the unit test of the wrapper reads them: each spelling that begins an
/// option line.
fn options_of_the_pinned_release() -> Vec<String> {
    let help = include_str!("fixtures/yt-dlp-2026.12.12-options.txt");
    let mut known = Vec::new();
    for line in help.lines() {
        let Some(rest) = line.strip_prefix("    ") else {
            continue;
        };
        if !rest.starts_with('-') {
            continue;
        }
        let spellings = rest.split("  ").next().unwrap_or(rest);
        for spelling in spellings.split(", ") {
            let flag = spelling.split(' ').next().unwrap_or(spelling).trim();
            if flag.starts_with('-') {
                known.push(flag.to_owned());
            }
        }
    }
    known
}

/// Row "Tools" of `security.md` §14 (Phase 11, subphase 11F): addresses and names that look
/// like options of the tool, through the whole run of a tool, a real process started by the
/// product's starter. Whatever the address is, it is the one argument after `--`; whatever the
/// name of the file is, it is a value of `-o`, an absolute path under the folder of the
/// download, with its `%` doubled; and no argument of the run is one of the flags the wrapper
/// refuses, or any flag the pinned release does not list. The same for a job of FFmpeg: the
/// inputs are values of `-i` and the output the last argument, every one an absolute path.
fn addresses_and_names_that_look_like_options_reach_the_tool_as_values_and_never_as_options() {
    let stage = stage();
    let yt_dlp = fake_tool::copy_as(&stage.tools.join("mine"), "yt-dlp");
    let ffmpeg = fake_tool::copy_as(&stage.tools.join("mine"), "ffmpeg");
    std::fs::write(stage.tools.join("mine").join("args.txt"), "").unwrap();
    let known = options_of_the_pinned_release();
    assert!(known.len() > 200, "{}", known.len());
    let refused = media_manager::tools::refused_flags();
    // The addresses the engine's rules let through name a host and a scheme, so none of them
    // begins with a dash; the wrapper holds all the same for a text that does, in case a rule
    // above it ever let one through.
    let addresses = [
        "https://media.example/watch?v=--exec",
        "https://media.example/--exec?x=1",
        "https://media.example/-o",
        "https://media.example/watch?v=--config-location%3D/etc/passwd",
        "https://media.example/watch?v=-a%20list.txt",
        "--exec",
        "--exec=calc",
        "-o",
        "-a",
        "--batch-file",
        "--config-location=/etc/passwd",
        "-",
        "--",
        " --exec",
    ];
    let names = [
        "--exec",
        "--exec=calc.mp4",
        "-o.mp4",
        "-a",
        "--batch-file.mp4",
        "--config-location=x.mp4",
        "-.mp4",
        "%(title)s.mp4",
        "%(exec)s-%%.mp4",
    ];
    runtime().block_on(async {
        for (address, name) in addresses.iter().zip(names.iter().cycle()) {
            let output = stage.work.join(name);
            let run = a_run(&stage, Tool::YtDlp, &yt_dlp)
                .with(Argument::Format("best".to_owned()))
                .with(Argument::Output(output.clone()))
                .with(Argument::NoContinue)
                .for_address(address);
            let outcome = execute(&SystemStarter, &run).await.unwrap();
            assert_eq!(outcome.code, Some(0), "{address}");
            let printed: Vec<String> = String::from_utf8_lossy(&outcome.stdout)
                .lines()
                .map(str::to_owned)
                .collect();
            // The address is the last argument, and the one after `--`.
            let at = printed
                .iter()
                .position(|word| word == "--")
                .unwrap_or_else(|| panic!("{address}: no `--` in {printed:?}"));
            assert_eq!(
                &printed[at + 1..],
                [address.to_string()],
                "{address}: {printed:?}"
            );
            // Before `--`: the fixed flags and the three options of this run, word for word;
            // the name is the value of `-o`, the absolute path under the folder with its `%`
            // doubled, and neither the name nor the address stands anywhere by itself.
            let before = &printed[..at];
            let expected_output = output.display().to_string().replace('%', "%%");
            let mut expected: Vec<String> = media_manager::tools::FIXED_FLAGS
                .iter()
                .map(|flag| (*flag).to_owned())
                .collect();
            expected.extend(
                ["-f", "best", "-o", expected_output.as_str(), "--no-continue"]
                    .iter()
                    .map(|word| (*word).to_owned()),
            );
            assert_eq!(before, expected.as_slice(), "{address} as {name}");
            assert!(
                std::path::Path::new(&before[before.len() - 2]).is_absolute(),
                "{name}"
            );
            // Every flag of the run is one the pinned release lists, and none is refused.
            let mut takes_a_value = false;
            for word in before {
                if takes_a_value {
                    takes_a_value = false;
                    continue;
                }
                assert!(known.contains(word), "{word} is no flag of the pinned release");
                assert!(!refused.contains(&word.as_str()), "{word}");
                takes_a_value = matches!(
                    word.as_str(),
                    "-f" | "-o" | "--color" | "--encoding" | "--socket-timeout" | "--retries"
                );
            }
        }

        // A job of FFmpeg on files whose names look like options: inputs after `-i`, the
        // output last, every one an absolute path.
        let input = stage.work.join("--exec.mp4");
        let second = stage.work.join("-i.m4a");
        let output = stage.work.join("-o.mp4.part");
        std::fs::write(&input, b"").unwrap();
        std::fs::write(&second, b"").unwrap();
        let run = a_run(&stage, Tool::Ffmpeg, &ffmpeg)
            .with(Argument::Ffmpeg(media_manager::tools::FfmpegArgument::Input(
                input.clone(),
            )))
            .with(Argument::Ffmpeg(media_manager::tools::FfmpegArgument::Input(
                second.clone(),
            )))
            .with(Argument::Ffmpeg(media_manager::tools::FfmpegArgument::CopyAll))
            .with(Argument::Ffmpeg(media_manager::tools::FfmpegArgument::Muxer(
                "mp4".to_owned(),
            )))
            .with(Argument::Ffmpeg(media_manager::tools::FfmpegArgument::Output(
                output.clone(),
            )));
        let outcome = execute(&SystemStarter, &run).await.unwrap();
        assert_eq!(outcome.code, Some(0));
        let printed: Vec<String> = String::from_utf8_lossy(&outcome.stdout)
            .lines()
            .map(str::to_owned)
            .collect();
        assert_eq!(printed.last(), Some(&output.display().to_string()), "{printed:?}");
        let inputs: Vec<&String> = printed
            .windows(2)
            .filter(|pair| pair[0] == "-i")
            .map(|pair| &pair[1])
            .collect();
        assert_eq!(
            inputs,
            [&input.display().to_string(), &second.display().to_string()],
            "{printed:?}"
        );
        for word in &printed {
            assert!(
                !matches!(word.as_str(), "--exec.mp4" | "-i.m4a" | "-o.mp4.part"),
                "a name by itself: {word} in {printed:?}"
            );
            if word.starts_with('-') && word.len() > 1 {
                assert!(
                    std::path::Path::new(word).is_absolute()
                        || media_manager::tools::FFMPEG_FIXED_FLAGS.contains(&word.as_str())
                        || matches!(word.as_str(), "-i" | "-c" | "-f"),
                    "{word} in {printed:?}"
                );
            }
        }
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

/// A merge through the wrapper with the stand-in as FFmpeg and FFprobe (Phase 9, subphase
/// 9B): the inputs probed, the job followed block by block, the output verified, and the
/// temporary file where the job wrote it; then a job that fails, with its last line.
fn a_merge_is_followed_through_its_progress_probed_and_verified() {
    let stage = stage();
    let ffmpeg = fake_tool::copy_as(&stage.tools.join("mine"), "ffmpeg");
    let ffprobe = fake_tool::copy_as(&stage.tools.join("mine"), "ffprobe");
    let video = stage.work.join("clip.mp4.video");
    let audio = stage.work.join("clip.mp4.audio");
    std::fs::write(&video, fake_tool::file_of(2_000_000)).unwrap();
    std::fs::write(&audio, fake_tool::file_of(1_500_000)).unwrap();
    let temp = stage.work.join("clip.mp4.part");
    runtime().block_on(async {
        // The inputs, as FFprobe says them: a video stream of twenty seconds, a sound of fifteen.
        let video_info = probe_file(&SystemStarter, &probe_file_run(&ffprobe, &stage.tools, &video))
            .await
            .unwrap();
        let audio_info = probe_file(&SystemStarter, &probe_file_run(&ffprobe, &stage.tools, &audio))
            .await
            .unwrap();
        assert_eq!(video_info.first(StreamType::Video).unwrap().codec, "h264");
        assert!(!video_info.has(StreamType::Audio));
        assert_eq!(audio_info.first(StreamType::Audio).unwrap().codec, "aac");
        assert_eq!(video_info.duration, Some(20.0));
        assert_eq!(audio_info.duration, Some(15.0));
        let container = container_of_pair("h264", "aac");
        assert_eq!(container.muxer, "mp4");

        // The merge, followed: blocks of progress, the last saying the end.
        let order = MergeOrder {
            video: video.clone(),
            audio: audio.clone(),
            temp: temp.clone(),
            container,
            share: Share::of(ResourceMode::Balanced, 4),
        };
        let run = merge_run(&ffmpeg, &stage.tools, &order);
        let mut seen = Vec::new();
        let ended = run_job(
            &SystemStarter,
            &run,
            |progress| seen.push(progress),
            || false,
            std::future::pending(),
        )
        .await
        .unwrap();
        assert!(
            matches!(ended, TransferEnd::Ended { code: Some(0), .. }),
            "{ended:?}"
        );
        assert!(seen.len() >= 4, "{seen:?}");
        assert!(seen.last().unwrap().ended);
        assert_eq!(seen.last().unwrap().out_time_us, Some(20_000_000));
        assert_eq!(seen.last().unwrap().percent_of(Some(20.0)), Some(100));
        assert!(seen[0].out_time_us.unwrap() < seen.last().unwrap().out_time_us.unwrap());
        // The output is where the job was told to write it, verified by FFprobe.
        assert!(temp.is_file());
        assert!(
            !stage.work.join("clip.mp4").exists(),
            "the rename is the service's"
        );
        let merged = probe_file(&SystemStarter, &probe_file_run(&ffprobe, &stage.tools, &temp))
            .await
            .unwrap();
        assert_eq!(verify_merge(&merged, Some(20.0)), Ok(()));
        let runs = std::fs::read_to_string(stage.work.join("clip.mp4.part.runs")).unwrap();
        assert!(runs.contains("-f mp4"), "{runs}");
        assert!(runs.contains("-movflags +faststart"), "{runs}");
        assert!(runs.contains("-threads 2"), "{runs}");

        // A job that fails half way: its code, and its last line on the standard error.
        std::fs::write(stage.tools.join("mine").join("job.txt"), "fail=1\n").unwrap();
        let ended = run_job(&SystemStarter, &run, |_| {}, || false, std::future::pending())
            .await
            .unwrap();
        match ended {
            TransferEnd::Ended { code, stderr_tail } => {
                assert_eq!(code, Some(1));
                assert!(stderr_tail.contains("Invalid data found"), "{stderr_tail}");
            }
            TransferEnd::Told => panic!("not told"),
        }
        // A job told to end: ended by force, and said so.
        std::fs::write(stage.tools.join("mine").join("job.txt"), "ms=400\nsteps=50\n").unwrap();
        let ended = run_job(
            &SystemStarter,
            &run,
            |_| {},
            || false,
            tokio::time::sleep(Duration::from_millis(900)),
        )
        .await
        .unwrap();
        assert_eq!(ended, TransferEnd::Told);
    });
}

/// A job whose standard output goes silent is ended at the stall limit, unless its output
/// file is being written meanwhile (the trailer of an `mp4`, docs/phase-9-plan.md, section
/// 4.12), which `Watch` sees.
fn a_job_that_goes_silent_is_ended_unless_it_writes_its_output_meanwhile() {
    let stage = stage();
    let ffmpeg = fake_tool::copy_as(&stage.tools.join("mine"), "ffmpeg");
    let video = stage.work.join("clip.mp4.video");
    let audio = stage.work.join("clip.mp4.audio");
    std::fs::write(&video, fake_tool::file_of(400_000)).unwrap();
    std::fs::write(&audio, fake_tool::file_of(400_000)).unwrap();
    let temp = stage.work.join("clip.mp4.part");
    let order = MergeOrder {
        video,
        audio,
        temp: temp.clone(),
        container: container_of_pair("vp9", "opus"),
        share: Share::of(ResourceMode::Economy, 4),
    };
    let short = Limits {
        stall: Duration::from_millis(700),
        ..media_manager::jobs::JOB_LIMITS
    };
    runtime().block_on(async {
        // Silent and writing nothing: a stall.
        std::fs::write(stage.tools.join("mine").join("job.txt"), "stall=1\n").unwrap();
        let run = merge_run(&ffmpeg, &stage.tools, &order).within(short);
        let began = Instant::now();
        let ended = run_job(&SystemStarter, &run, |_| {}, || false, std::future::pending()).await;
        assert!(matches!(ended, Err(RunError::Stalled(_))), "{ended:?}");
        assert!(began.elapsed() < Duration::from_secs(5));
        // Silent and writing its output for two seconds: at work all the same, and ended well.
        std::fs::write(stage.tools.join("mine").join("job.txt"), "silent_ms=2000\n").unwrap();
        let mut watch = Watch::of(&temp);
        let ended = run_job(
            &SystemStarter,
            &run,
            |_| {},
            || watch.still_working(),
            std::future::pending(),
        )
        .await
        .unwrap();
        assert!(
            matches!(ended, TransferEnd::Ended { code: Some(0), .. }),
            "{ended:?}"
        );
        assert_eq!(std::fs::metadata(&temp).unwrap().len(), 400_000);
        let runs = std::fs::read_to_string(stage.work.join("clip.mp4.part.runs")).unwrap();
        assert!(runs.contains("-f webm") && runs.contains("-threads 1"), "{runs}");
    });
}

/// Under Economy's share (one thread, a hard cap of a quarter of the machine on Windows; the
/// owner's detail 4, docs/phase-9-plan.md, section 4.12) a job that keeps a processor busy
/// between its steps still writes its progress every half second: the cap slows the work, not
/// the clock, so the longest gap between two lines stays far from the stall limit of 120 s.
/// The longest gap is printed, for the record of 9B.
fn under_the_economy_cap_a_busy_job_keeps_its_half_second_of_progress_far_from_the_stall_limit() {
    let stage = stage();
    let ffmpeg = fake_tool::copy_as(&stage.tools.join("mine"), "ffmpeg");
    let video = stage.work.join("clip.mp4.video");
    let audio = stage.work.join("clip.mp4.audio");
    std::fs::write(&video, fake_tool::file_of(200_000)).unwrap();
    std::fs::write(&audio, fake_tool::file_of(200_000)).unwrap();
    let temp = stage.work.join("clip.mp4.part");
    let order = MergeOrder {
        video,
        audio,
        temp: temp.clone(),
        container: container_of_pair("h264", "aac"),
        share: Share::of(
            ResourceMode::Economy,
            std::thread::available_parallelism().map_or(1, |n| n.get()),
        ),
    };
    // Twelve steps of half a second each, the processor busy in between.
    std::fs::write(
        stage.tools.join("mine").join("job.txt"),
        "steps=12\nms=500\nbusy=1\n",
    )
    .unwrap();
    runtime().block_on(async {
        let run = merge_run(&ffmpeg, &stage.tools, &order);
        let mut moments: Vec<Instant> = Vec::new();
        let began = Instant::now();
        let ended = run_job(
            &SystemStarter,
            &run,
            |_| moments.push(Instant::now()),
            || false,
            std::future::pending(),
        )
        .await
        .unwrap();
        assert!(matches!(ended, TransferEnd::Ended { code: Some(0), .. }), "{ended:?}");
        assert!(moments.len() >= 12, "{} lines of progress", moments.len());
        let mut longest = moments[0].duration_since(began);
        for pair in moments.windows(2) {
            longest = longest.max(pair[1].duration_since(pair[0]));
        }
        println!(
            "under the Economy cap: {} lines of progress in {} ms, the longest gap {} ms (the stall limit is {} s)",
            moments.len(),
            began.elapsed().as_millis(),
            longest.as_millis(),
            media_manager::jobs::JOB_LIMITS.stall.as_secs()
        );
        // Half a second of work at a quarter of the machine is two seconds at the very most
        // on one processor; the limit is sixty times that.
        assert!(longest < Duration::from_secs(10), "the longest gap was {} ms", longest.as_millis());
        assert_eq!(std::fs::metadata(&temp).unwrap().len(), 200_000);
    });
}
