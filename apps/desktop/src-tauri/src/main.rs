//! The desktop shell: one window, a tray icon, and the bridge that carries the interface's requests
//! to the engine. It holds no download logic.
//!
//! In Phases 3 to 6 the engine ran inside this program. Since Phase 7 it runs in a process of its
//! own, `packetloom-engine run`, which this program starts beside itself and reaches at the local
//! endpoint (`engine`); this program is one of its clients, and `bridge` carries the
//! interface's requests over that way.

// A release build is a windowed program, so that no console window opens beside it.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod arguments;
mod bridge;
mod commands;
mod diagnostics;
mod engine;
mod environment;
mod folders;
mod picker;
mod platform;
mod shell;
mod tray;
mod window;

use std::process::ExitCode;

fn main() -> ExitCode {
    // Taken first, so that the start-up timings cover everything this program does.
    let clock = diagnostics::Clock::start();
    let diagnostics_allowed =
        std::env::var_os(arguments::DIAGNOSTICS_SWITCH).is_some_and(|value| value == "1");
    let mut launch = arguments::Launch::parse(std::env::args().skip(1), diagnostics_allowed);
    // A WebDriver that drives this launch says so in the environment (`tauri-driver` sets the
    // word through the system's driver), and is read with the diagnostics switch alone.
    let automation = std::env::var(arguments::AUTOMATION_SWITCH).ok();
    launch.driven_where(automation.as_deref(), diagnostics_allowed);
    // The environment is judged before anything starts: a variable the WebView would read, which
    // this launch did not name, refuses the launch (`environment`). The names alone are kept, for
    // the log; no value is read.
    let names: Vec<String> = std::env::vars_os()
        .filter_map(|(name, _)| name.into_string().ok())
        .collect();
    let environment = launch.judge_environment(names.iter().map(String::as_str));
    shell::run(launch, environment, clock)
}
