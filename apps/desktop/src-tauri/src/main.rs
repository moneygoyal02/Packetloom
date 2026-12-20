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
    let launch = arguments::Launch::parse(std::env::args().skip(1), diagnostics_allowed);
    shell::run(launch, clock)
}
