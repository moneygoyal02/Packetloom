//! A runner of checks for a test program whose `main` is its own (`harness = false`): one
//! that must look at its arguments before any test runs, as the stand-in for the tools does
//! (`fake_tool`). It prints what the standard harness prints, line for line where it matters:
//! `running N tests`, one line per check, a `failures:` section with what each failed check
//! said, and `test result: ...`, which the summary of a run on CI reads. The process ends with
//! code 101 when a check failed, as the standard harness does.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Mutex;

/// What the last panic said, with where it was: the hook writes it, the runner reads it.
static LAST_PANIC: Mutex<Option<String>> = Mutex::new(None);

/// One check: its name and what it does. A check fails by panicking, as a test does.
pub type Check = (&'static str, fn());

/// Runs `checks` in order and ends the process as the standard harness would. A filter given
/// on the command line, as `cargo test <name>` gives one, keeps the checks whose names hold it.
pub fn run(checks: &[Check]) -> ! {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let filters: Vec<&str> = arguments
        .iter()
        .filter(|argument| !argument.starts_with('-'))
        .map(String::as_str)
        .collect();
    let chosen: Vec<&Check> = checks
        .iter()
        .filter(|(name, _)| filters.is_empty() || filters.iter().any(|filter| name.contains(filter)))
        .collect();
    if arguments.iter().any(|argument| argument == "--list") {
        for (name, _) in &chosen {
            println!("{name}: test");
        }
        println!();
        println!("{} tests, 0 benchmarks", chosen.len());
        std::process::exit(0);
    }
    println!();
    println!("running {} tests", chosen.len());
    // A panic is written down with where it was, as the standard harness shows it, instead of
    // being printed as it happens.
    std::panic::set_hook(Box::new(|info| {
        let message = info
            .payload()
            .downcast_ref::<String>()
            .cloned()
            .or_else(|| {
                info.payload()
                    .downcast_ref::<&str>()
                    .map(|text| (*text).to_owned())
            })
            .unwrap_or_else(|| "a check panicked without a message".to_owned());
        let location = info
            .location()
            .map(|location| format!("{}:{}:{}", location.file(), location.line(), location.column()))
            .unwrap_or_default();
        let said = format!("panicked at {location}:\n{message}");
        *LAST_PANIC
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(said);
    }));
    let began = std::time::Instant::now();
    let mut failed: Vec<(&str, String)> = Vec::new();
    for (name, check) in &chosen {
        *LAST_PANIC
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = None;
        let outcome = catch_unwind(AssertUnwindSafe(check));
        match outcome {
            Ok(()) => println!("test {name} ... ok"),
            Err(_) => {
                let said = LAST_PANIC
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .take()
                    .unwrap_or_else(|| "a check panicked without a message".to_owned());
                println!("test {name} ... FAILED");
                failed.push((name, said));
            }
        }
    }
    let _ = std::panic::take_hook();
    if !failed.is_empty() {
        println!();
        println!("failures:");
        for (name, said) in &failed {
            println!();
            println!("---- {name} stdout ----");
            println!("{said}");
        }
        println!();
        println!("failures:");
        for (name, _) in &failed {
            println!("    {name}");
        }
    }
    println!();
    println!(
        "test result: {}. {} passed; {} failed; 0 ignored; 0 measured; {} filtered out; finished in {:.2}s",
        if failed.is_empty() { "ok" } else { "FAILED" },
        chosen.len() - failed.len(),
        failed.len(),
        checks.len() - chosen.len(),
        began.elapsed().as_secs_f64()
    );
    println!();
    std::process::exit(if failed.is_empty() { 0 } else { 101 });
}
