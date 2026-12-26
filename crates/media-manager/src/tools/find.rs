//! Finding a tool (docs/phase-8-plan.md, Decision D, point 2, and section 4.4): in the
//! program's own tools folder, at the path the user named for their own copy, or on the user's
//! `PATH`, which is read here and walked folder by folder, so that a tool is only ever started
//! by an absolute path; and reading a tool's version from what `--version` printed.

use std::cmp::Ordering;
use std::path::{Path, PathBuf};

use ipc_protocol::{JsRuntime, Tool, ToolSource};

use super::pins::{home_of, is_release_tag, pin_of, runtime_floor};

/// A version as numbers: `2026.12.12`, `2.9.10`, `22.12.0`; `v` or `n` before the first
/// number is passed over, and whatever follows the numbers (`-7-gb19b76de55`) is not read.
/// Versions compare number by number, a missing number counting as zero: `2.9` is `2.9.0`.
#[derive(Debug, Clone)]
pub struct Version(Vec<u64>);

impl PartialEq for Version {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for Version {}

impl Version {
    /// The version `text` begins with, or `None` for a text that begins with no number.
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        let text = text
            .strip_prefix('v')
            .or_else(|| text.strip_prefix('n'))
            .unwrap_or(text);
        let numbers_end = text
            .find(|character: char| !character.is_ascii_digit() && character != '.')
            .unwrap_or(text.len());
        let mut numbers = Vec::new();
        for part in text[..numbers_end].split('.') {
            if part.is_empty() || part.len() > 9 {
                break;
            }
            numbers.push(part.parse().ok()?);
        }
        (!numbers.is_empty()).then_some(Self(numbers))
    }

    /// Whether this version is `floor` or above.
    pub fn at_least(&self, floor: &str) -> bool {
        Version::parse(floor).is_some_and(|floor| self.cmp(&floor) != Ordering::Less)
    }

    pub fn numbers(&self) -> &[u64] {
        &self.0
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> Ordering {
        let length = self.0.len().max(other.0.len());
        for index in 0..length {
            let mine = self.0.get(index).copied().unwrap_or(0);
            let theirs = other.0.get(index).copied().unwrap_or(0);
            match mine.cmp(&theirs) {
                Ordering::Equal => {}
                unequal => return unequal,
            }
        }
        Ordering::Equal
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// The name of a tool's program on this system: `yt-dlp.exe`, `deno.exe`, `node.exe`,
/// `qjs.exe`, `ffmpeg.exe`, `ffprobe.exe` on Windows, without the suffix elsewhere. For the
/// runtime, which one; `None` is Deno, the one the program fetches.
pub fn program_name(tool: Tool, runtime: Option<JsRuntime>) -> String {
    let stem = match tool {
        Tool::YtDlp => "yt-dlp",
        Tool::JsRuntime => match runtime.unwrap_or(JsRuntime::Deno) {
            JsRuntime::Deno => "deno",
            JsRuntime::Node => "node",
            JsRuntime::Quickjs => "qjs",
        },
        Tool::Ffmpeg => "ffmpeg",
        Tool::Ffprobe => "ffprobe",
    };
    format!("{stem}{}", std::env::consts::EXE_SUFFIX)
}

/// Which runtime a program of `name` is, by its name alone.
pub fn runtime_of_name(name: &str) -> Option<JsRuntime> {
    [JsRuntime::Deno, JsRuntime::Node, JsRuntime::Quickjs]
        .into_iter()
        .find(|runtime| program_name(Tool::JsRuntime, Some(*runtime)).eq_ignore_ascii_case(name))
}

/// The folder under the tools folder in which the program keeps what it fetched of a tool:
/// its own, or the one it shares with the tool whose asset holds both programs (FFprobe is
/// kept in `ffmpeg/`; docs/phase-9-plan.md, section 4.1).
pub fn tool_folder(tools_folder: &Path, tool: Tool) -> PathBuf {
    tools_folder.join(home_of(tool).as_str())
}

/// The lowest version of a found copy that is used.
pub fn floor_of(tool: Tool, runtime: Option<JsRuntime>) -> &'static str {
    match tool {
        Tool::JsRuntime => runtime_floor(runtime.unwrap_or(JsRuntime::Deno)),
        Tool::YtDlp | Tool::Ffmpeg | Tool::Ffprobe => pin_of(tool).floor,
    }
}

/// Whether a copy that says it is `version` is below the floor. A version that cannot be read
/// as numbers is not judged: it is used, and shown as it says it.
pub fn is_too_old(tool: Tool, runtime: Option<JsRuntime>, version: &str) -> bool {
    Version::parse(version).is_some_and(|parsed| !parsed.at_least(floor_of(tool, runtime)))
}

/// A copy of a tool that was found and answered `--version`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub tool: Tool,
    /// The program, by its absolute path.
    pub path: PathBuf,
    pub version: String,
    pub source: ToolSource,
    pub runtime: Option<JsRuntime>,
    pub too_old: bool,
}

/// A version the program fetched: its folder's name, and the program in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FetchedVersion {
    pub version: String,
    pub parsed: Option<Version>,
    pub program: PathBuf,
}

/// The versions of `tool` the program fetched into `tools_folder`, newest first: each a folder
/// named as a version, with the pinned program's name in it.
pub fn fetched_versions(tools_folder: &Path, tool: Tool) -> Vec<FetchedVersion> {
    let Ok(entries) = std::fs::read_dir(tool_folder(tools_folder, tool)) else {
        return Vec::new();
    };
    let program_name = pin_of(tool).program;
    let mut versions: Vec<FetchedVersion> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name().to_str()?.to_owned();
            if !is_version_text(&name) || !entry.path().is_dir() {
                return None;
            }
            let program = entry.path().join(program_name);
            program.is_file().then(|| FetchedVersion {
                parsed: Version::parse(&name),
                version: name,
                program,
            })
        })
        .collect();
    versions.sort_by(|a, b| b.parsed.cmp(&a.parsed).then_with(|| b.version.cmp(&a.version)));
    versions
}

/// The newest version of `tool` the program fetched.
pub fn newest_fetched(tools_folder: &Path, tool: Tool) -> Option<FetchedVersion> {
    fetched_versions(tools_folder, tool).into_iter().next()
}

/// A version as the protocol accepts one (`ipc_protocol::media`): 1 to 64 bytes of letters,
/// digits, dots, dashes and underscores; and not a name of a folder's own (`.`, `..`).
pub fn is_version_text(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 64
        && text != "."
        && text != ".."
        && text
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_'))
}

/// The first folder of `path_variable` (the user's `PATH`, as the system gives it) that holds
/// a file named `name`, as an absolute path. A folder that is not absolute is passed over,
/// and so is `working_folder`, the folder this process runs in: a tool is never found where
/// a file of the download's own could stand.
pub fn on_path(path_variable: &std::ffi::OsStr, working_folder: &Path, name: &str) -> Option<PathBuf> {
    for folder in std::env::split_paths(path_variable) {
        let folder = unquoted(&folder);
        if folder.as_os_str().is_empty() || !folder.is_absolute() {
            continue;
        }
        // Whether the file is there is asked first, and whether the folder is the working
        // folder only of a folder that holds it: the comparison opens both folders to read
        // their true names, which over a `PATH` of eighty entries cost a listing of the
        // tools most of its time (Phase 10, subphase 10B, M1).
        let candidate = folder.join(name);
        if candidate.is_file() && !same_folder(&folder, working_folder) {
            return Some(candidate);
        }
    }
    None
}

/// Windows lets a folder of `PATH` stand in quotes.
fn unquoted(folder: &Path) -> PathBuf {
    let text = folder.to_string_lossy();
    let trimmed = text.trim_matches('"');
    if trimmed.len() == text.len() {
        folder.to_path_buf()
    } else {
        PathBuf::from(trimmed)
    }
}

fn same_folder(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

/// The version a tool printed for `--version`, read in the form each tool prints it: yt-dlp
/// its release alone (`2026.12.12`); Deno `deno 2.9.10 (stable, release, ...)`; Node
/// `v22.12.0`; QuickJS-NG the version alone; FFmpeg and FFprobe `ffmpeg version n7.1-... `.
/// `None` for a text that is not one of these: the program is not the tool it was taken for.
pub fn version_in(tool: Tool, runtime: Option<JsRuntime>, output: &str) -> Option<String> {
    let first_line = output.lines().find(|line| !line.trim().is_empty())?.trim();
    if first_line.len() > 200 || first_line.chars().any(char::is_control) {
        return None;
    }
    match tool {
        Tool::YtDlp => is_release_tag(Tool::YtDlp, first_line).then(|| first_line.to_owned()),
        Tool::JsRuntime => match runtime.unwrap_or(JsRuntime::Deno) {
            JsRuntime::Deno => {
                let mut words = first_line.split_whitespace();
                if words.next()? != "deno" {
                    return None;
                }
                let version = words.next()?;
                Version::parse(version).map(|_| version.to_owned())
            }
            JsRuntime::Node => {
                let version = first_line.strip_prefix('v')?;
                plain_version(version)
            }
            JsRuntime::Quickjs => plain_version(first_line),
        },
        Tool::Ffmpeg | Tool::Ffprobe => {
            let mut words = first_line.split_whitespace();
            let name = words.next()?;
            if name != tool.as_str() || words.next()? != "version" {
                return None;
            }
            let version = words.next()?;
            (version.len() <= 64).then(|| version.to_owned())
        }
    }
}

/// A version written as numbers and dots, and nothing else.
fn plain_version(text: &str) -> Option<String> {
    let well_formed = !text.is_empty()
        && text.len() <= 32
        && text.bytes().all(|byte| byte.is_ascii_digit() || byte == b'.')
        && Version::parse(text).is_some();
    well_formed.then(|| text.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_are_read_as_numbers_and_compared_number_by_number() {
        assert_eq!(Version::parse("2026.12.12").unwrap().numbers(), [2026, 12, 12]);
        assert_eq!(Version::parse("v22.12.0").unwrap().numbers(), [22, 12, 0]);
        assert_eq!(
            Version::parse("n7.1-7-gb19b76de55-20241130").unwrap().numbers(),
            [7, 1]
        );
        assert_eq!(Version::parse("2.9").unwrap(), Version::parse("2.9.0").unwrap());
        assert!(Version::parse("2.9.10").unwrap() > Version::parse("2.9.8").unwrap());
        assert!(Version::parse("2.10.0").unwrap() > Version::parse("2.9.10").unwrap());
        assert!(Version::parse("2027.01.05").unwrap() > Version::parse("2026.12.12.1").unwrap());
        assert!(Version::parse("2026.12.12").unwrap().at_least("2025.12.00"));
        assert!(!Version::parse("2025.11.30").unwrap().at_least("2025.12.00"));
        assert_eq!(Version::parse("N-118000-g"), None);
        assert_eq!(Version::parse(""), None);
        assert_eq!(Version::parse("abc"), None);
        assert_eq!(Version::parse("1234567890.1"), None);
    }

    #[test]
    fn the_floor_is_judged_for_each_tool_and_an_unreadable_version_is_not_judged() {
        assert!(is_too_old(Tool::YtDlp, None, "2025.11.30"));
        assert!(!is_too_old(Tool::YtDlp, None, "2026.12.12"));
        assert!(is_too_old(Tool::JsRuntime, Some(JsRuntime::Deno), "2.9.7"));
        assert!(!is_too_old(Tool::JsRuntime, Some(JsRuntime::Deno), "2.9.8"));
        assert!(is_too_old(Tool::JsRuntime, Some(JsRuntime::Node), "20.19.0"));
        assert!(!is_too_old(Tool::JsRuntime, Some(JsRuntime::Node), "22.0.0"));
        assert!(is_too_old(Tool::JsRuntime, Some(JsRuntime::Quickjs), "0.11.0"));
        assert!(!is_too_old(Tool::JsRuntime, Some(JsRuntime::Quickjs), "0.12.0"));
        assert!(is_too_old(Tool::Ffmpeg, None, "n4.3.1-static"));
        assert!(!is_too_old(Tool::Ffmpeg, None, "n7.1-7-gb19b76de55-20241130"));
        assert!(!is_too_old(Tool::Ffmpeg, None, "N-118000-g1234"));
        // The two banners of this machine (Phase 9, subphase 9A; docs/phase-9-plan.md, section
        // 4.13): the fetched autobuild's, read as 9.1 and held to the floor of 4.4; the GPL
        // build's on the user's `PATH`, which begins with no number, parses as no version at
        // all, and is not held to the floor: used as found, reported as it says itself.
        assert_eq!(
            Version::parse("n9.1-7-gb19b76de55-20261130").unwrap().numbers(),
            [9, 1]
        );
        assert!(!is_too_old(Tool::Ffmpeg, None, "n9.1-7-gb19b76de55-20261130"));
        assert!(!is_too_old(Tool::Ffprobe, None, "n9.1-7-gb19b76de55-20261130"));
        assert_eq!(Version::parse("N-124716-g054dffd133-20260531"), None);
        assert!(!is_too_old(Tool::Ffmpeg, None, "N-124716-g054dffd133-20260531"));
        // Below the floor, in the autobuild's form and in a release's.
        assert!(is_too_old(Tool::Ffmpeg, None, "n4.3-2-gabcdef-20210101"));
        assert!(is_too_old(Tool::Ffmpeg, None, "4.3.9"));
        assert!(!is_too_old(Tool::Ffmpeg, None, "4.4"));
    }

    #[test]
    fn the_version_is_read_from_what_each_tool_prints_and_from_nothing_else() {
        assert_eq!(
            version_in(Tool::YtDlp, None, "2026.12.12\r\n").as_deref(),
            Some("2026.12.12")
        );
        assert_eq!(version_in(Tool::YtDlp, None, "yt-dlp 2026.12.12\n"), None);
        assert_eq!(version_in(Tool::YtDlp, None, ""), None);
        assert_eq!(
            version_in(
                Tool::JsRuntime,
                Some(JsRuntime::Deno),
                "deno 2.9.10 (stable, release, x86_64-pc-windows-msvc)\nv8 14.2.231.6\ntypescript 5.9.2\n"
            )
            .as_deref(),
            Some("2.9.10")
        );
        assert_eq!(
            version_in(Tool::JsRuntime, Some(JsRuntime::Deno), "v22.12.0\n"),
            None
        );
        assert_eq!(
            version_in(Tool::JsRuntime, Some(JsRuntime::Node), "v22.12.0\n").as_deref(),
            Some("22.12.0")
        );
        assert_eq!(
            version_in(Tool::JsRuntime, Some(JsRuntime::Node), "22.12.0\n"),
            None
        );
        assert_eq!(
            version_in(Tool::JsRuntime, Some(JsRuntime::Quickjs), "0.12.0\n").as_deref(),
            Some("0.12.0")
        );
        assert_eq!(
            version_in(
                Tool::JsRuntime,
                Some(JsRuntime::Quickjs),
                "QuickJS-ng version 0.12.0\n"
            ),
            None
        );
        assert_eq!(
            version_in(
                Tool::Ffmpeg,
                None,
                "ffmpeg version n7.1-7-gb19b76de55-20241130 Copyright (c) 2000-2024 the FFmpeg developers\nbuilt with gcc\n"
            )
            .as_deref(),
            Some("n7.1-7-gb19b76de55-20241130")
        );
        assert_eq!(
            version_in(Tool::Ffprobe, None, "ffmpeg version 7.1 Copyright"),
            None
        );
        assert_eq!(
            version_in(Tool::Ffprobe, None, "ffprobe version 7.1 Copyright").as_deref(),
            Some("7.1")
        );
        assert_eq!(version_in(Tool::YtDlp, None, "2026.12.12\u{7}"), None);
        // The banners of this machine (Phase 9, subphase 9A): the fetched LGPL build's, as
        // `tests/fixtures/ffmpeg` keeps it whole, and the GPL build's on the `PATH`; the third
        // word is the version, whatever its form.
        let fetched = include_str!("../../tests/fixtures/ffmpeg/version-lgpl-shared-9.1.txt");
        assert!(fetched.contains("--enable-version3") && !fetched.contains("--enable-gpl"));
        assert_eq!(
            version_in(Tool::Ffmpeg, None, fetched).as_deref(),
            Some("n9.1-7-gb19b76de55-20261130")
        );
        assert_eq!(version_in(Tool::Ffprobe, None, fetched), None);
        assert_eq!(
            version_in(
                Tool::Ffmpeg,
                None,
                "ffmpeg version N-124716-g054dffd133-20260531 Copyright (c) 2000-2026 the FFmpeg developers\nbuilt with gcc 15.1.0\n"
            )
            .as_deref(),
            Some("N-124716-g054dffd133-20260531")
        );
        // What is not FFmpeg's banner is no version of FFmpeg: another program's, a line
        // without the word, a version too long to be one.
        assert_eq!(version_in(Tool::Ffmpeg, None, "2026.12.12\n"), None);
        assert_eq!(version_in(Tool::Ffmpeg, None, "Python 3.12.1\n"), None);
        assert_eq!(version_in(Tool::Ffmpeg, None, "ffmpeg 7.1\n"), None);
        assert_eq!(version_in(Tool::Ffmpeg, None, "ffmpeg version\n"), None);
        assert_eq!(
            version_in(
                Tool::Ffmpeg,
                None,
                &format!("ffmpeg version {} Copyright", "n".repeat(65))
            ),
            None
        );
    }

    #[test]
    fn programs_are_named_for_this_system_and_a_runtime_is_known_by_its_name() {
        let suffix = std::env::consts::EXE_SUFFIX;
        assert_eq!(program_name(Tool::YtDlp, None), format!("yt-dlp{suffix}"));
        assert_eq!(program_name(Tool::JsRuntime, None), format!("deno{suffix}"));
        assert_eq!(
            program_name(Tool::JsRuntime, Some(JsRuntime::Node)),
            format!("node{suffix}")
        );
        assert_eq!(
            program_name(Tool::JsRuntime, Some(JsRuntime::Quickjs)),
            format!("qjs{suffix}")
        );
        assert_eq!(program_name(Tool::Ffprobe, None), format!("ffprobe{suffix}"));
        assert_eq!(runtime_of_name(&format!("node{suffix}")), Some(JsRuntime::Node));
        assert_eq!(
            runtime_of_name(&format!("DENO{}", suffix.to_ascii_uppercase())),
            Some(JsRuntime::Deno)
        );
        assert_eq!(runtime_of_name("bun.exe"), None);
        assert!(is_version_text("2026.12.12") && is_version_text("2.9.10"));
        assert!(!is_version_text("..") && !is_version_text("a/b") && !is_version_text(""));
    }

    #[test]
    fn the_fetched_versions_are_the_folders_named_as_versions_that_hold_the_program_newest_first() {
        let folder = test_support::scratch_dir();
        let tools = folder.path().join("tools");
        let program = pin_of(Tool::YtDlp).program;
        for version in ["2026.12.12", "2027.01.05", "2026.12.12.1"] {
            let here = tools.join("yt_dlp").join(version);
            std::fs::create_dir_all(&here).unwrap();
            std::fs::write(here.join(program), b"x").unwrap();
        }
        // A folder without the program, and a folder that is no version.
        std::fs::create_dir_all(tools.join("yt_dlp").join("2025.01.01")).unwrap();
        std::fs::create_dir_all(tools.join("yt_dlp").join("not a version!")).unwrap();
        std::fs::write(tools.join("yt_dlp").join("not a version!").join(program), b"x").unwrap();
        let found: Vec<String> = fetched_versions(&tools, Tool::YtDlp)
            .into_iter()
            .map(|version| version.version)
            .collect();
        assert_eq!(found, ["2027.01.05", "2026.12.12.1", "2026.12.12"]);
        assert_eq!(newest_fetched(&tools, Tool::YtDlp).unwrap().version, "2027.01.05");
        assert_eq!(newest_fetched(&tools, Tool::JsRuntime), None);
        assert!(fetched_versions(&folder.path().join("nowhere"), Tool::YtDlp).is_empty());
    }

    #[test]
    fn a_tool_on_the_path_is_found_in_an_absolute_folder_and_never_in_the_working_folder() {
        let folder = test_support::scratch_dir();
        let working = folder.path().join("work");
        let bin = folder.path().join("bin");
        std::fs::create_dir_all(&working).unwrap();
        std::fs::create_dir_all(&bin).unwrap();
        let name = program_name(Tool::YtDlp, None);
        std::fs::write(working.join(&name), b"x").unwrap();
        std::fs::write(bin.join(&name), b"x").unwrap();
        // An empty folder, a relative one, the working folder, `.`, and the right one in quotes,
        // as Windows lets a folder of `PATH` stand (the separator is the system's).
        let (working_text, quoted) = (working.display().to_string(), format!("\"{}\"", bin.display()));
        let path_variable =
            test_support::fake_tool::search_path(&["", "relative", &working_text, ".", &quoted]);
        assert_eq!(on_path(&path_variable, &working, &name), Some(bin.join(&name)));
        let only_working = test_support::fake_tool::search_path(&[&working_text]);
        assert_eq!(on_path(&only_working, &working, &name), None);
        assert_eq!(on_path(&path_variable, &working, "no-such-tool"), None);
    }
}
