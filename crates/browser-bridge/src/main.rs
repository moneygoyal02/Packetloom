//! `packetloom-bridge`: the native-messaging host the browser starts (Phase 7, subphase 7D;
//! docs/phase-7-plan.md, section 4.6; docs/api.md, section 2).
//!
//! It reads one message of the browser from its standard input, reaches the engine process at
//! the browser's door of the local endpoint with the role `browser`, writes the one answer to
//! its standard output and ends. It starts no engine, and reads nothing but its arguments, the
//! one message, and the file of a test run beside its own program, where there is one. What it
//! does is in `lib.rs`, so that the tests run it as the program runs.

use std::io::{self, Read, Write};
use std::path::Path;
use std::process::ExitCode;

use ipc_protocol::brand;
use platform_services::{AppIdentity, AppPaths};

fn main() -> ExitCode {
    let arguments = std::env::args_os()
        .skip(1)
        .map(|word| word.to_string_lossy().into_owned())
        .collect();
    let program_folder = std::env::current_exe()
        .ok()
        .and_then(|program| program.parent().map(Path::to_path_buf));
    let logs_folder = AppIdentity::new(brand::IDENTIFIER)
        .ok()
        .and_then(|identity| AppPaths::resolve(&identity).ok())
        .map(|paths| paths.logs_dir);
    let setup = browser_bridge::Setup {
        arguments,
        identifier: brand::IDENTIFIER.to_owned(),
        program_folder,
        logs_folder,
        patience: browser_bridge::ANSWER_PATIENCE,
    };
    let input = io::stdin();
    let output = io::stdout();
    let errors = io::stderr();
    let code = browser_bridge::run(
        &setup,
        &mut input.lock() as &mut dyn Read,
        &mut output.lock() as &mut dyn Write,
        &mut errors.lock() as &mut dyn Write,
    );
    ExitCode::from(code)
}
