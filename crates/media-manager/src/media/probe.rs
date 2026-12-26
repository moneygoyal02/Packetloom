//! The run of the tool that asks what an address is (docs/phase-8-plan.md, section 4.7): one
//! item as one JSON document, a playlist as its flat list rather than every item of it, the
//! selection of the best pair of streams else the best file (so that the tool reports the
//! pair it would merge, which it does by itself only where it finds FFmpeg; Phase 9, subphase
//! 9D), the runtime the tool solves a source's challenges with where one is found, the proxy
//! of the settings where it has no sign-in, and the address last after `--`. The outputs are
//! read under the limits of a probe ([`Limits::PROBE`]).

use std::path::{Path, PathBuf};

use ipc_protocol::{JsRuntime, Tool};

use crate::tools::{Argument, Limits, Run, RunError};

use super::reader::{ENTRIES_MOST, ReadError};

/// The run of a probe of `address` by the yt-dlp at `program`, in `tools_folder`, which the
/// environment of the tool points it into: with `runtime` where one is found, and `proxy`
/// where the settings name one the tool may be given (without a sign-in; Decision M).
pub fn probe_run(
    program: &Path,
    tools_folder: &Path,
    runtime: Option<(JsRuntime, PathBuf)>,
    proxy: Option<String>,
    address: &str,
) -> Run {
    let mut run = Run::new(
        Tool::YtDlp,
        program.to_path_buf(),
        tools_folder.to_path_buf(),
        tools_folder.to_path_buf(),
    )
    .with(Argument::DumpSingleJson)
    .with(Argument::NoPlaylist)
    .with(Argument::FlatPlaylist)
    .with(Argument::BestPair);
    if let Some((runtime, path)) = runtime {
        run = run.with(Argument::JsRuntime { runtime, path });
    }
    if let Some(proxy) = proxy {
        run = run.with(Argument::Proxy(proxy));
    }
    run.for_address(address).within(Limits::PROBE)
}

/// The run of an import of the playlist at `address` (subphase 8F; docs/phase-8-plan.md,
/// section 4.9): its entries as the source lists them, flat, the first [`ENTRIES_MOST`], as one
/// JSON document under the limits of an import ([`Limits::PLAYLIST`]), with the runtime and the
/// proxy as for a probe.
pub fn import_run(
    program: &Path,
    tools_folder: &Path,
    runtime: Option<(JsRuntime, PathBuf)>,
    proxy: Option<String>,
    address: &str,
) -> Run {
    let mut run = Run::new(
        Tool::YtDlp,
        program.to_path_buf(),
        tools_folder.to_path_buf(),
        tools_folder.to_path_buf(),
    )
    .with(Argument::DumpSingleJson)
    .with(Argument::FlatPlaylist)
    .with(Argument::PlaylistItems {
        last: u16::try_from(ENTRIES_MOST).unwrap_or(u16::MAX),
    });
    if let Some((runtime, path)) = runtime {
        run = run.with(Argument::JsRuntime { runtime, path });
    }
    if let Some(proxy) = proxy {
        run = run.with(Argument::Proxy(proxy));
    }
    run.for_address(address).within(Limits::PLAYLIST)
}

/// Why a probe came to no answer, for whoever serves `media.probe` to name.
#[derive(Debug)]
pub enum ProbeFailure {
    /// The run came to no outcome: the tool could not be started, or it passed a limit.
    Run(RunError),
    /// The tool ended with a code that is not 0; `last` is the last line of its standard error,
    /// addresses and paths left out, or nothing.
    Ended { code: i32, last: String },
    /// The tool was ended by the system, with no code.
    NoCode,
    /// The tool ended well, and what it printed is not an item and not a playlist.
    Read(ReadError),
}

impl std::fmt::Display for ProbeFailure {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Run(error) => write!(formatter, "{error}"),
            Self::Ended { code, last } if last.is_empty() => {
                write!(formatter, "the tool ended with code {code}")
            }
            Self::Ended { code, last } => {
                write!(formatter, "the tool ended with code {code}, saying {last:?}")
            }
            Self::NoCode => formatter.write_str("the tool was ended by the system, with no code"),
            Self::Read(error) => write!(formatter, "{error}"),
        }
    }
}

impl std::error::Error for ProbeFailure {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Run(error) => Some(error),
            Self::Read(error) => Some(error),
            Self::Ended { .. } | Self::NoCode => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(run: &Run) -> Vec<String> {
        run.render()
            .iter()
            .map(|argument| argument.to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn a_probe_asks_for_one_item_as_json_with_the_best_pair_the_runtime_and_the_proxy_and_the_address_last() {
        let program = std::env::current_dir().unwrap().join("tools").join("yt-dlp.exe");
        let tools = std::env::current_dir().unwrap().join("tools");
        let deno = tools.join("deno.exe");
        let run = probe_run(
            &program,
            &tools,
            Some((JsRuntime::Deno, deno.clone())),
            Some("http://proxy.example:3128".to_owned()),
            "https://media.example/watch?v=1",
        );
        let rendered = texts(&run);
        let rest = &rendered[crate::tools::FIXED_FLAGS.len()..];
        assert_eq!(
            rest,
            [
                "--dump-single-json",
                "--no-playlist",
                "--flat-playlist",
                "-f",
                "bestvideo+bestaudio/best",
                "--no-js-runtimes",
                "--js-runtimes",
                &format!("deno:{}", deno.display()),
                "--proxy",
                "http://proxy.example:3128",
                "--",
                "https://media.example/watch?v=1",
            ]
        );
        assert_eq!(run.limits, Limits::PROBE);
        assert_eq!(run.working_folder, tools);
        // Without a runtime and a proxy, neither is named.
        let bare = probe_run(&program, &tools, None, None, "https://media.example/watch?v=1");
        let rendered = texts(&bare);
        assert!(!rendered.iter().any(|argument| argument == "--proxy"));
        assert!(!rendered.iter().any(|argument| argument == "--js-runtimes"));
        assert_eq!(
            rendered.last().map(String::as_str),
            Some("https://media.example/watch?v=1")
        );
    }

    #[test]
    fn a_failure_says_the_code_and_the_last_line_where_there_is_one() {
        let bare = ProbeFailure::Ended {
            code: 1,
            last: String::new(),
        };
        assert_eq!(bare.to_string(), "the tool ended with code 1");
        let said = ProbeFailure::Ended {
            code: 1,
            last: "ERROR: Unsupported URL: <address>".to_owned(),
        };
        assert_eq!(
            said.to_string(),
            "the tool ended with code 1, saying \"ERROR: Unsupported URL: <address>\""
        );
    }
}
