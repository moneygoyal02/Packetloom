//! `packetloom-cli`: the command-line client of the download engine (Phase 7, subphase 7C;
//! docs/phase-7-plan.md, section 4.5; docs/roadmap.md, D52).
//!
//! It reaches the engine process at the local endpoint, as the desktop program does, with the
//! role `cli`; it starts no engine, and reads nothing but its arguments and, for `add -`, its
//! standard input. What it does is in `lib.rs`, so that the tests run it as the program runs.

use std::io::{self, BufRead, Write};
use std::process::ExitCode;

fn main() -> ExitCode {
    let words = std::env::args_os()
        .skip(1)
        .map(|word| word.to_string_lossy().into_owned());
    let input = io::stdin();
    let output = io::stdout();
    let errors = io::stderr();
    let code = dlm_cli::run(
        words,
        &mut input.lock() as &mut dyn BufRead,
        &mut output.lock() as &mut dyn Write,
        &mut errors.lock() as &mut dyn Write,
    );
    ExitCode::from(code)
}
