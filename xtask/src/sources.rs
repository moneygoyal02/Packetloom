//! Rules checked in the source text (docs/architecture.md, section 4, rules 6, 7, 9 and 10, and
//! section 18.3, layer 1), and the list of temporary names (docs/roadmap.md, section 2.2).
//!
//! The compiler and the linters enforce most of these already. The checks here hold the lists of
//! exceptions in one reviewed place and fail when an exception appears that is not on them.

use std::collections::BTreeMap;

use crate::report::Check;
use crate::workspace::{Workspace, line_of};

// ---------------------------------------------------------------------------------------------
// Rule 6: platform conditions
// ---------------------------------------------------------------------------------------------

/// The only places where code may depend on the operating system or the processor.
const PLATFORM_CODE: &[&str] = &[
    "crates/platform-services/",
    "apps/desktop/src-tauri/src/platform/",
    "apps/desktop/src-tauri/src/platform.rs",
];

/// The only manifests that may have platform-specific dependency tables.
const PLATFORM_MANIFESTS: &[&str] = &[
    "crates/platform-services/Cargo.toml",
    "apps/desktop/src-tauri/Cargo.toml",
];

/// Macros that exist to choose code by platform.
const PLATFORM_MACROS: &[&str] = &["cfg_if", "cfg_match", "cfg_select"];

pub fn platform_conditions(workspace: &Workspace) -> Check {
    let mut check =
        Check::new("platform conditions stay inside platform-services and the shell's platform module");
    let mut files = 0;
    let mut permitted = 0;
    for path in workspace.files_ending_with(&[".rs"]) {
        let Some(source) = workspace.read(path) else {
            continue;
        };
        files += 1;
        let code = rust_code_only(&source);
        let allowed_here = starts_with_any(path, PLATFORM_CODE);
        for (position, key) in platform_conditions_in(&code) {
            if allowed_here {
                permitted += 1;
            } else {
                check.problem(format!(
                    "{path}:{}: the code depends on `{key}`",
                    line_of(&code, position)
                ));
            }
        }
    }
    for path in workspace.files_ending_with(&["Cargo.toml"]) {
        if PLATFORM_MANIFESTS.contains(&path) {
            continue;
        }
        let Some(manifest) = workspace.read(path) else {
            continue;
        };
        for (index, line) in manifest.lines().enumerate() {
            if line.trim_start().starts_with("[target.") {
                check.problem(format!(
                    "{path}:{}: platform-specific dependency table",
                    index + 1
                ));
            }
        }
    }
    check.note(format!(
        "{files} Rust files; {permitted} platform conditions, all in the permitted locations"
    ));
    check
}

/// Every platform condition in `code`: its position and the key it tests.
fn platform_conditions_in(code: &str) -> Vec<(usize, String)> {
    let bytes = code.as_bytes();
    let mut found = Vec::new();
    for (position, word) in words(code, is_rust_word_byte) {
        if PLATFORM_MACROS.contains(&word) {
            found.push((position, format!("{word}!")));
            continue;
        }
        if word != "cfg" && word != "cfg_attr" {
            continue;
        }
        let mut cursor = skip_white_space(bytes, position + word.len());
        if bytes.get(cursor) == Some(&b'!') {
            cursor = skip_white_space(bytes, cursor + 1);
        }
        if bytes.get(cursor) != Some(&b'(') {
            continue;
        }
        let Some(end) = matching_close(bytes, cursor, b'(', b')') else {
            continue;
        };
        let arguments = &code[cursor + 1..end];
        // `cfg_attr(condition, attributes...)`: only the condition counts.
        let condition = if word == "cfg_attr" {
            first_argument(arguments)
        } else {
            arguments
        };
        for (_, key) in words(condition, is_rust_word_byte) {
            if key == "windows" || key == "unix" || key.starts_with("target_") {
                found.push((position, key.to_owned()));
            }
        }
    }
    found
}

// ---------------------------------------------------------------------------------------------
// Rules 7, 9 and 10: exceptions to the lints
// ---------------------------------------------------------------------------------------------

struct Exception {
    path: &'static str,
    lint: &'static str,
    reason: &'static str,
}

/// Every place where a lint is relaxed in product or tool code. The list is complete: an `allow` or
/// `expect` attribute anywhere else fails the check.
const EXCEPTIONS: &[Exception] = &[
    Exception {
        path: "crates/network-manager/src/resolver.rs",
        lint: "clippy::disallowed_methods",
        reason: "the one place where a host name is looked up; the address rules are applied to the result before any connection",
    },
    Exception {
        path: "crates/network-manager/src/wire.rs",
        lint: "clippy::disallowed_types",
        reason: "the one file of the product that names a socket: every connection of the engine is opened here, to an address that passed the address rules, and nothing here listens",
    },
    Exception {
        path: "crates/network-manager/src/wire.rs",
        lint: "clippy::disallowed_methods",
        reason: "the one place where a connection is handed to the HTTP library, with a request body type that cannot hold a byte",
    },
    Exception {
        path: UNSAFE_FILE,
        lint: "unsafe_code",
        reason: "the one file with `unsafe` code: twenty-four calls to Windows that have no safe form, each behind a safe function, the one read of what two of them hand out, and the one entry into Tokio that takes raw security attributes (docs/roadmap.md, D26, D41, D50, D65, D81, D116, D154 and D157)",
    },
    Exception {
        path: UNSAFE_FILE_UNIX,
        lint: "unsafe_code",
        reason: "the one file of Linux and macOS with `unsafe` code: nine calls to the C library and the system library that have no safe form, each behind a safe function, the one entry into Tokio that runs the floor of a tool's sandbox in the tool's process, and the one call on a type of the Core Foundation bindings that gives the list of hosts that need no proxy its type on macOS (Phase 11, subphases 11C and 11G; docs/roadmap.md, D161, points E and J, D164, points 1 and 7, and D170)",
    },
    Exception {
        path: UNSAFE_FILE_UNIX,
        lint: "deprecated",
        reason: "the one call of Mach the readings of macOS need, the port of the host for `host_statistics64`, which the bindings mark deprecated in favour of a crate of their own (`mach2`); made once for the life of the process, so that no crate is added to the product for one number (Phase 11, subphase 11G; docs/roadmap.md, D170)",
    },
    Exception {
        path: "crates/platform-services/src/processes.rs",
        lint: "clippy::disallowed_types",
        reason: "the one file of the product that starts a program of the product's own: the engine process, beside the program that starts it (rule 9; docs/roadmap.md, D117)",
    },
    Exception {
        path: "tests/support/src/sockets.rs",
        lint: "clippy::disallowed_types",
        reason: "the test server and the catch-all listener: loopback sockets for tests, never part of a product build",
    },
    Exception {
        path: "xtask/src/process.rs",
        lint: "clippy::disallowed_types",
        reason: "this development tool starts cargo, git and pnpm; it is not part of the application",
    },
];

/// Lints that integration tests may relax. Unit tests need no attribute: `clippy.toml` already
/// permits `unwrap` inside test modules.
const RELAXED_IN_INTEGRATION_TESTS: &[&str] = &["clippy::unwrap_used"];

/// Comments that switch a JavaScript or TypeScript check off. None is permitted.
const SUPPRESSION_MARKERS: &[&str] = &["eslint-disable", "@ts-ignore", "@ts-nocheck", "@ts-expect-error"];

pub fn lint_exceptions(workspace: &Workspace) -> Check {
    let mut check = Check::new("lint exceptions are exactly the listed ones");
    let mut seen = vec![false; EXCEPTIONS.len()];
    let mut in_tests = 0;

    for path in workspace.files_ending_with(&[".rs"]) {
        let Some(source) = workspace.read(path) else {
            continue;
        };
        let code = rust_code_only(&source);
        for (position, lint) in relaxed_lints(&code) {
            let listed = EXCEPTIONS
                .iter()
                .position(|exception| exception.path == path && exception.lint == lint);
            if let Some(index) = listed {
                seen[index] = true;
            } else if path.contains("/tests/") && RELAXED_IN_INTEGRATION_TESTS.contains(&lint.as_str()) {
                in_tests += 1;
            } else {
                check.problem(format!(
                    "{path}:{}: `{lint}` is relaxed here and that exception is not listed in xtask/src/sources.rs",
                    line_of(&code, position)
                ));
            }
        }
    }
    for (exception, seen) in EXCEPTIONS.iter().zip(seen) {
        if seen {
            check.note(format!(
                "{}: {} ({})",
                exception.path, exception.lint, exception.reason
            ));
        } else {
            check.problem(format!(
                "the listed exception for `{}` in {} no longer exists; remove it from the list",
                exception.lint, exception.path
            ));
        }
    }
    check.note(format!(
        "{in_tests} integration-test files relax `{}`",
        RELAXED_IN_INTEGRATION_TESTS.join("`, `")
    ));

    // Every crate takes its lint levels from the workspace, and the workspace forbids `unsafe`.
    // One crate has tables of its own, which must be the workspace's with `unsafe` denied in place
    // of forbidden: the crate of the one file that may allow it.
    let workspace_manifest = workspace.read("Cargo.toml").unwrap_or_default();
    for member in workspace.members() {
        let manifest = format!("{}/Cargo.toml", member.folder);
        let text = workspace.read(&manifest).unwrap_or_default();
        if manifest == UNSAFE_CRATE_MANIFEST {
            for problem in own_lint_table_problems(&workspace_manifest, &text) {
                check.problem(format!("{manifest}: {problem}"));
            }
            continue;
        }
        if manifest_value(&text, "lints", "workspace").as_deref() != Some("true") {
            check.problem(format!("{manifest} does not take its lints from the workspace"));
        }
    }
    let forbids_unsafe = manifest_value(&workspace_manifest, "workspace.lints.rust", "unsafe_code");
    if forbids_unsafe.as_deref() != Some("\"forbid\"") {
        check.problem("the workspace no longer forbids `unsafe` code");
    }

    for path in interface_files(workspace) {
        let Some(source) = workspace.read(path) else {
            continue;
        };
        for marker in SUPPRESSION_MARKERS {
            if let Some(position) = source.find(marker) {
                check.problem(format!(
                    "{path}:{}: `{marker}` switches a check off",
                    line_of(&source, position)
                ));
            }
        }
    }
    check
}

/// Every lint named in an `allow` or `expect` attribute in `code`, with the attribute's position.
fn relaxed_lints(code: &str) -> Vec<(usize, String)> {
    let bytes = code.as_bytes();
    let mut found = Vec::new();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] != b'#' {
            index += 1;
            continue;
        }
        let mut open = index + 1;
        if bytes.get(open) == Some(&b'!') {
            open += 1;
        }
        let end = match bytes.get(open) {
            Some(b'[') => matching_close(bytes, open, b'[', b']'),
            _ => None,
        };
        let Some(end) = end else {
            index += 1;
            continue;
        };
        let attribute = &code[open + 1..end];
        let attribute_bytes = attribute.as_bytes();
        for (position, word) in words(attribute, is_rust_word_byte) {
            if word != "allow" && word != "expect" {
                continue;
            }
            let list_open = skip_white_space(attribute_bytes, position + word.len());
            if attribute_bytes.get(list_open) != Some(&b'(') {
                continue;
            }
            let Some(list_close) = matching_close(attribute_bytes, list_open, b'(', b')') else {
                continue;
            };
            for item in attribute[list_open + 1..list_close].split(',') {
                // `reason = "..."` is not a lint name.
                if item.trim().is_empty() || item.contains('=') {
                    continue;
                }
                found.push((index, item.split_whitespace().collect::<String>()));
            }
        }
        index = end + 1;
    }
    found
}

/// The value of `key` in `[section]` of a manifest, as written.
fn manifest_value(manifest: &str, section: &str, key: &str) -> Option<String> {
    let mut current = "";
    for line in manifest.lines() {
        let line = line.trim();
        if let Some(name) = line.strip_prefix('[').and_then(|rest| rest.strip_suffix(']')) {
            current = name.trim();
        } else if current == section
            && let Some((name, value)) = line.split_once('=')
            && name.trim() == key
        {
            return Some(value.trim().to_owned());
        }
    }
    None
}

/// The keys and values of `[section]` of a manifest, as written. Comments are left out.
fn manifest_table(manifest: &str, section: &str) -> BTreeMap<String, String> {
    let mut table = BTreeMap::new();
    let mut current = "";
    for line in manifest.lines() {
        let line = line.trim();
        if let Some(name) = line.strip_prefix('[').and_then(|rest| rest.strip_suffix(']')) {
            current = name.trim();
        } else if current == section
            && !line.starts_with('#')
            && let Some((name, value)) = line.split_once('=')
        {
            table.insert(name.trim().to_owned(), value.trim().to_owned());
        }
    }
    table
}

/// What is wrong with the lint tables of the one crate that has its own: they must be the
/// workspace's, key for key, with `unsafe_code` denied where the workspace forbids it.
pub fn own_lint_table_problems(workspace_manifest: &str, crate_manifest: &str) -> Vec<String> {
    let mut problems = Vec::new();
    if manifest_value(crate_manifest, "lints", "workspace").is_some() {
        problems.push(
            "it takes its lints from the workspace, where `unsafe` is forbidden, and has a file that allows it"
                .to_owned(),
        );
        return problems;
    }
    for group in ["rust", "clippy"] {
        let expected = manifest_table(workspace_manifest, &format!("workspace.lints.{group}"));
        let own = manifest_table(crate_manifest, &format!("lints.{group}"));
        for (key, value) in &expected {
            let wanted = if group == "rust" && key == "unsafe_code" {
                "\"deny\""
            } else {
                value.as_str()
            };
            match own.get(key) {
                Some(found) if found == wanted => {}
                Some(found) => problems.push(format!(
                    "[lints.{group}] sets {key} = {found}; it must be {wanted}"
                )),
                None => problems.push(format!(
                    "[lints.{group}] lacks {key} = {wanted}, which the workspace sets"
                )),
            }
        }
        for key in own.keys().filter(|key| !expected.contains_key(*key)) {
            problems.push(format!(
                "[lints.{group}] sets {key}, which the workspace does not set"
            ));
        }
    }
    problems
}

// ---------------------------------------------------------------------------------------------
// Rule 10: `unsafe` code in two files, and the calls, the read and the entries approved for each
// ---------------------------------------------------------------------------------------------

/// The one file of Windows that may contain `unsafe` code (docs/roadmap.md, decisions D26, D41,
/// D50, D65 and D81).
pub const UNSAFE_FILE: &str = "crates/platform-services/src/windows.rs";

/// The one file of Linux and macOS that may contain `unsafe` code (Phase 11, subphase 11C;
/// docs/roadmap.md, D161, point E, and D164).
pub const UNSAFE_FILE_UNIX: &str = "crates/platform-services/src/unix.rs";

/// The manifest of the crate those files belong to: the one crate with lint tables of its own.
pub const UNSAFE_CRATE_MANIFEST: &str = "crates/platform-services/Cargo.toml";

/// The calls the Windows file may make: the five of D26; the one of D41 that reads a value of
/// the user's settings in the registry; the three of D50, with which Windows seals the key of
/// the stored credentials for the user, opens it again, and takes back the memory in which the
/// two hand out their result; the one of D81, which hands a completed download or its folder to
/// the system to be opened; and the seven of D116, for the local endpoint of Phase 7: the
/// security descriptor of its pipes from its text, the user of this process and of the process
/// at the other end of a pipe, and the handles those take; and the two of D128, for the
/// registration with the browsers: the one that writes where a browser of the user's finds the
/// host manifest, below the user's own hive of the registry, and the one that removes that key
/// again (the reading is the call of D41). A further call needs a decision of the owner, and
/// then a line here.
pub const UNSAFE_CALLS: &[&str] = &[
    "GetVolumeInformationByHandleW",
    "DeviceIoControl",
    "GetDiskFreeSpaceExW",
    "GetProcessTimes",
    "GlobalMemoryStatusEx",
    "RegGetValueW",
    "CryptProtectData",
    "CryptUnprotectData",
    "LocalFree",
    "ShellExecuteW",
    "ConvertStringSecurityDescriptorToSecurityDescriptorW",
    "OpenProcessToken",
    "GetTokenInformation",
    "OpenProcess",
    "CloseHandle",
    "GetNamedPipeClientProcessId",
    "GetNamedPipeServerProcessId",
    "RegSetKeyValueW",
    "RegDeleteKeyExW",
    // Phase 9, subphase 9B (docs/phase-9-plan.md, section 4.10; D154): the job object of a tool
    // of the media manager, its limits, and the tool's process put under it.
    "CreateJobObjectW",
    "SetInformationJobObject",
    "AssignProcessToJobObject",
    // Phase 10, subphase 10A (docs/phase-10-plan.md, section 4.1; D157): the two readings of
    // the resource monitor, the private memory of this process and the bytes it read and wrote.
    "K32GetProcessMemoryInfo",
    "GetProcessIoCounters",
];

/// The calls the Unix file may make (Phase 11, subphase 11C; D161, points E, F and G; D164): the
/// signal to a tool's whole process group and the group's priority (Decision F), and the
/// extended attribute that marks a finished file (Decision G), which is one call of the C
/// library on Linux, the one that follows no link (`lsetxattr`; `setxattr` until the audit of
/// `a707d38`), and, under the second name here, the same call on macOS, where it takes a
/// position and is told to follow none; and the five of subphase 11G (Decision J of Phase 11;
/// D170), for the readings of the controller's veto and the resource monitor: the processor
/// time of this process (`getrusage`, on both systems), and on macOS what the system keeps of
/// this process's own cost (`proc_pid_rusage`), the port of the host (`mach_host_self`, asked
/// once), the counts of the machine's pages (`host_statistics64`) and a number of the system
/// by its name (`sysctlbyname`). A further call needs a decision of the owner, and then a
/// line here.
pub const UNSAFE_CALLS_UNIX: &[&str] = &[
    "kill",
    "setpriority",
    "lsetxattr",
    "setxattr_with_position",
    "getrusage",
    "proc_pid_rusage",
    "mach_host_self",
    "host_statistics64",
    "sysctlbyname",
];

/// The one block of the Windows file that is not a call to Windows (docs/roadmap.md, D65): the
/// read of what the two data-protection calls hand out, an address and a length, as a slice of
/// bytes. It is made in one place, and its two arguments are names. A second kind of block needs
/// a decision of the owner, and then a rule here.
pub const UNSAFE_READ: &str = "std::slice::from_raw_parts_mut";

/// The one entry into Tokio of the Windows file that is `unsafe` (docs/roadmap.md, D116): the
/// creation of the server end of a named pipe with raw security attributes, as
/// `<options>.create_with_security_attributes_raw(<name>, <attributes>)`, whose two arguments
/// are names, made in one place.
pub const UNSAFE_CREATE: &str = "create_with_security_attributes_raw";

/// The one entry into Tokio of the Unix file that is `unsafe` (Phase 11, subphase 11C; D161,
/// point E): what runs in a tool's process after Tokio has forked it and before the program
/// replaces it, the floor of the sandbox, as `<command>.pre_exec(<closure>)`, whose one argument
/// is a name, made in one place.
pub const UNSAFE_PRE_EXEC: &str = "pre_exec";

/// The one call on a type of the Unix file (Phase 11, subphase 11C; D164, point 7): the call of
/// the Core Foundation bindings that gives the list of hosts that need no proxy, which macOS
/// hands out untyped, its type, as `CFArray::wrap_under_get_rule(<reference>)`, whose one
/// argument is a name, made in one place. A further form needs a decision of the owner, and
/// then a rule here.
pub const UNSAFE_ON_A_TYPE: &str = "CFArray::wrap_under_get_rule";

/// What a file that may contain `unsafe` code may contain: its calls, each in one place; its
/// read, where it has one; its entry into Tokio, a method on a name over so many names; and its
/// call on a type, where it has one, a function of a type over so many names.
struct UnsafeFile {
    path: &'static str,
    calls: &'static [&'static str],
    read: Option<&'static str>,
    entry: (&'static str, usize),
    on_a_type: Option<(&'static str, usize)>,
}

const UNSAFE_FILES: &[UnsafeFile] = &[
    UnsafeFile {
        path: UNSAFE_FILE,
        calls: UNSAFE_CALLS,
        read: Some(UNSAFE_READ),
        entry: (UNSAFE_CREATE, 2),
        on_a_type: None,
    },
    UnsafeFile {
        path: UNSAFE_FILE_UNIX,
        calls: UNSAFE_CALLS_UNIX,
        read: None,
        entry: (UNSAFE_PRE_EXEC, 1),
        on_a_type: Some((UNSAFE_ON_A_TYPE, 1)),
    },
];

/// What an `unsafe` block of one of the two files may be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Approved {
    /// One of the file's calls.
    Call(&'static str),
    /// The file's read, over two names.
    Read,
    /// The file's entry into Tokio, on a name, over its names.
    Entry,
    /// The file's call on a type, over its names.
    OnAType,
}

pub fn unsafe_code(workspace: &Workspace) -> Check {
    let mut check = Check::new(
        "`unsafe` code is in two files: the one of Windows makes the twenty-four approved calls, the one approved read and the one approved entry into Tokio, the one of Linux and macOS the nine approved calls, the one approved entry and the one approved call on a type, and neither anything else",
    );
    let mut sources: Vec<(&str, String)> = Vec::new();
    for path in workspace.files_ending_with(&[".rs"]) {
        if let Some(source) = workspace.read(path) {
            sources.push((path, source));
        }
    }
    let files = sources.len();
    for problem in unsafe_code_problems(sources.iter().map(|(path, source)| (*path, source.as_str()))) {
        check.problem(problem);
    }
    check.note(format!(
        "{files} Rust files; `unsafe` only in {UNSAFE_FILE}: {}; one read, {UNSAFE_READ} of two names; and one entry into Tokio, {UNSAFE_CREATE} of two names; and in {UNSAFE_FILE_UNIX}: {}; one entry into Tokio, {UNSAFE_PRE_EXEC} of one name; and one call on a type, {UNSAFE_ON_A_TYPE} of one name",
        UNSAFE_CALLS.join(", "),
        UNSAFE_CALLS_UNIX.join(", ")
    ));
    check
}

/// What is wrong with the `unsafe` code in a set of source files, given as path and text.
///
/// Outside the two files the word may not appear in code at all. Inside each, every use must be
/// a block that consists of one of that file's approved calls and nothing else, with arguments in
/// which nothing is called or dereferenced, or its approved read, whose arguments are two names,
/// or its approved entry, on a name, over its names, or its approved call on a type, over its
/// names; and each approved call, the read, the entry and the call on a type must be made in
/// exactly one place.
pub fn unsafe_code_problems<'files>(
    files: impl IntoIterator<Item = (&'files str, &'files str)>,
) -> Vec<String> {
    let mut problems = Vec::new();
    let mut seen: Vec<&'static str> = Vec::new();
    for (path, source) in files {
        let code = rust_code_only(source);
        let uses: Vec<usize> = words(&code, is_rust_word_byte)
            .into_iter()
            .filter(|(_, word)| *word == "unsafe")
            .map(|(position, _)| position)
            .collect();
        let Some(file) = UNSAFE_FILES.iter().find(|file| file.path == path) else {
            for position in uses {
                problems.push(format!(
                    "{path}:{}: `unsafe` code; only {UNSAFE_FILE} and {UNSAFE_FILE_UNIX} may contain any",
                    line_of(&code, position)
                ));
            }
            continue;
        };

        seen.push(file.path);
        let mut made: BTreeMap<&str, usize> = BTreeMap::new();
        let mut reads = 0_usize;
        let mut entries = 0_usize;
        let mut on_a_type = 0_usize;
        for position in uses {
            match approved_block(&code, position, file) {
                Ok(Approved::Call(call)) => *made.entry(call).or_default() += 1,
                Ok(Approved::Read) => reads += 1,
                Ok(Approved::Entry) => entries += 1,
                Ok(Approved::OnAType) => on_a_type += 1,
                Err(what) => problems.push(format!("{path}:{}: {what}", line_of(&code, position))),
            }
        }
        if let Some(read) = file.read {
            match reads {
                1 => {}
                0 => problems.push(format!(
                    "{path}: the read with {read} is approved and is not made; remove it from the rule in xtask/src/sources.rs"
                )),
                times => problems.push(format!(
                    "{path}: {read} is used in {times} places; what Windows hands out is read in one place, behind one safe function"
                )),
            }
        }
        let (entry, _) = file.entry;
        match entries {
            1 => {}
            0 => problems.push(format!(
                "{path}: the entry {entry} is approved and is not made; remove it from the rule in xtask/src/sources.rs"
            )),
            times => problems.push(format!(
                "{path}: {entry} is used in {times} places; the entry is made in one place, behind one safe function"
            )),
        }
        if let Some((call, _)) = file.on_a_type {
            match on_a_type {
                1 => {}
                0 => problems.push(format!(
                    "{path}: the call on a type {call} is approved and is not made; remove it from the rule in xtask/src/sources.rs"
                )),
                times => problems.push(format!(
                    "{path}: {call} is used in {times} places; the call on a type is made in one place, behind one safe function"
                )),
            }
        }
        for call in file.calls {
            match made.get(call).copied().unwrap_or(0) {
                1 => {}
                0 => problems.push(format!(
                    "{path}: {call} is approved and is not called; remove it from the list in xtask/src/sources.rs"
                )),
                times => problems.push(format!(
                    "{path}: {call} is called in {times} places; each call is made in one place, behind one safe function"
                )),
            }
        }
    }
    for file in UNSAFE_FILES {
        if !seen.contains(&file.path) {
            problems.push(format!(
                "{} does not exist; remove the rule for it, and the lint tables of its crate",
                file.path
            ));
        }
    }
    problems
}

/// What the `unsafe` block at `position` consists of, an approved call, the approved read or the
/// approved entry of `file`, or what is wrong with it.
fn approved_block(code: &str, position: usize, file: &UnsafeFile) -> Result<Approved, String> {
    let bytes = code.as_bytes();
    let open = skip_white_space(bytes, position + "unsafe".len());
    if bytes.get(open) != Some(&b'{') {
        return Err(
            "`unsafe` is used for something other than a block; only blocks with one approved call are permitted"
                .to_owned(),
        );
    }
    let Some(close) = matching_close(bytes, open, b'{', b'}') else {
        return Err("an `unsafe` block that does not end".to_owned());
    };
    let block = code[open + 1..close].trim();

    if let Some(read) = file.read
        && let Some(rest) = block.strip_prefix(read)
        && !rest.bytes().next().is_some_and(is_rust_word_byte)
    {
        return approved_names(rest.trim_start(), read, 2, Approved::Read);
    }
    // The call on a type: `Type::function`, over its names.
    if let Some((on_a_type, arity)) = file.on_a_type
        && let Some(rest) = block.strip_prefix(on_a_type)
        && !rest.bytes().next().is_some_and(is_rust_word_byte)
    {
        return approved_names(rest.trim_start(), on_a_type, arity, Approved::OnAType);
    }
    let name_length = block.bytes().take_while(|byte| is_rust_word_byte(*byte)).count();
    let name = &block[..name_length];
    // The entry into Tokio: a method on a name, over its names.
    let (entry, arity) = file.entry;
    if let Some(rest) = block[name_length..].strip_prefix('.')
        && let Some(rest) = rest.strip_prefix(entry)
        && !rest.bytes().next().is_some_and(is_rust_word_byte)
        && name_length > 0
    {
        return approved_names(rest.trim_start(), entry, arity, Approved::Entry);
    }
    let Some(call) = file.calls.iter().copied().find(|call| *call == name) else {
        return Err(format!(
            "an `unsafe` block that begins with `{}`; it must consist of one of the approved calls{}: {}",
            block.chars().take(40).collect::<String>(),
            match file.read {
                Some(read) => format!(", or of the one read with {read}"),
                None => String::new(),
            },
            file.calls.join(", ")
        ));
    };
    // The call's own parentheses must be all that follows its name inside the block.
    let rest = block[name_length..].trim_start();
    let whole_block = || format!("the `unsafe` block with {call} holds more than that one call");
    if !rest.starts_with('(') {
        return Err(whole_block());
    }
    let end = matching_close(rest.as_bytes(), 0, b'(', b')').ok_or_else(whole_block)?;
    if !rest[end + 1..].trim().is_empty() {
        return Err(whole_block());
    }
    let inner = &rest[1..end];
    // Names, borrows and numbers only: whatever needs a call or a dereference is prepared in safe
    // code before the block.
    if let Some(found) = inner.chars().find(|character| "(){};*".contains(*character)) {
        return Err(format!(
            "the arguments of {call} contain `{found}`; nothing may be called, dereferenced or computed inside an `unsafe` block"
        ));
    }
    Ok(Approved::Call(call))
}

/// A block of one of the fixed forms that are no call to the system (the read, the entry into
/// Tokio, the call on a type), given what follows its name: its parentheses, with `arity` names
/// between them, and nothing else. The names are what safe code prepared before the block: the
/// address and the length a call to Windows wrote, the options and the attributes of a pipe,
/// the closure that runs in a tool's process, the reference of a list the system handed out.
fn approved_names(rest: &str, form: &str, arity: usize, approved: Approved) -> Result<Approved, String> {
    let whole_block = || format!("the `unsafe` block with {form} holds more than that one use");
    if !rest.starts_with('(') {
        return Err(whole_block());
    }
    let end = matching_close(rest.as_bytes(), 0, b'(', b')').ok_or_else(whole_block)?;
    if !rest[end + 1..].trim().is_empty() {
        return Err(whole_block());
    }
    let mut arguments: Vec<&str> = rest[1..end].split(',').map(str::trim).collect();
    // A comma after the last argument is how the formatter writes a call over several lines.
    if arguments.len() == arity + 1 && arguments[arity].is_empty() {
        arguments.pop();
    }
    let is_a_name = |argument: &&str| {
        !argument.is_empty()
            && argument.bytes().all(is_rust_word_byte)
            && !argument.as_bytes()[0].is_ascii_digit()
    };
    if arguments.len() != arity || !arguments.iter().all(is_a_name) {
        let names = match arity {
            1 => "one name".to_owned(),
            2 => "two names".to_owned(),
            other => format!("{other} names"),
        };
        return Err(format!(
            "the arguments of {form} must be {names}; nothing may be called, dereferenced or computed inside an `unsafe` block"
        ));
    }
    Ok(approved)
}

// ---------------------------------------------------------------------------------------------
// Layer 1: interface code uses no network API
// ---------------------------------------------------------------------------------------------

/// The page of the desktop program, the protocol's declarations, and since Phase 7 (subphase 7E)
/// the browser extension, which sends nothing anywhere but to the bridge, with the files of its
/// package that a browser is given as they stand (Phase 8, subphase 8G).
const INTERFACE_ROOTS: &[&str] = &[
    "apps/desktop/src/",
    "apps/desktop/index.html",
    "apps/browser-extension/src/",
    "apps/browser-extension/popup.html",
    "apps/browser-extension/public/",
    "packages/",
];
const INTERFACE_ENDINGS: &[&str] = &[".ts", ".tsx", ".js", ".jsx", ".mjs", ".cjs", ".html", ".css"];

/// The page isolation self-test has to call the network APIs to prove that they are blocked. It is
/// the single listed exception, here and in the ESLint configuration.
const ISOLATION_SELF_TEST: &str = "apps/desktop/src/diagnostics/isolation.ts";

const NETWORK_APIS: &[&str] = &[
    "fetch",
    "XMLHttpRequest",
    "WebSocket",
    "EventSource",
    "sendBeacon",
    "WebTransport",
    "RTCPeerConnection",
    "importScripts",
    "Worker",
    "SharedWorker",
    "serviceWorker",
];

const REMOTE_SCHEMES: &[&str] = &["http://", "https://", "ws://", "wss://", "ftp://"];

/// Identifiers of document formats. They look like addresses but nothing ever connects to them.
const NAMESPACE_IDENTIFIERS: &[&str] = &[
    "http://www.w3.org/2000/svg",
    "http://www.w3.org/1999/xhtml",
    "http://www.w3.org/1999/xlink",
    "http://www.w3.org/1998/Math/MathML",
];

fn interface_files(workspace: &Workspace) -> impl Iterator<Item = &str> {
    workspace
        .files_ending_with(INTERFACE_ENDINGS)
        .filter(|path| starts_with_any(path, INTERFACE_ROOTS))
}

pub fn interface_network_apis(workspace: &Workspace) -> Check {
    let mut check = Check::new("interface code uses no network API and names no remote address");
    let mut files = 0;
    let mut exception_is_needed = false;
    for path in interface_files(workspace) {
        let Some(source) = workspace.read(path) else {
            continue;
        };
        files += 1;
        let findings = network_use_in(path, &source);
        if path == ISOLATION_SELF_TEST {
            exception_is_needed = !findings.is_empty();
            continue;
        }
        for (position, what) in findings {
            check.problem(format!("{path}:{}: {what}", line_of(&source, position)));
        }
    }
    if exception_is_needed {
        check.note(format!(
            "single exception: {ISOLATION_SELF_TEST} (the self-test that proves these APIs are blocked)"
        ));
    } else {
        check.problem(format!(
            "{ISOLATION_SELF_TEST} is listed as the exception but uses no network API; remove the exception"
        ));
    }
    check.note(format!("{files} interface files"));
    check
}

/// Network API names and remote addresses in one interface file.
fn network_use_in(path: &str, source: &str) -> Vec<(usize, String)> {
    let mut found = Vec::new();
    let (without_comments, code_only) = if path.ends_with(".css") {
        let text = blank_between(source, "/*", "*/");
        (text.clone(), text)
    } else if path.ends_with(".html") {
        let text = blank_between(source, "<!--", "-->");
        (text.clone(), text)
    } else {
        javascript_without_comments(source)
    };

    for (position, word) in words(&code_only, is_javascript_word_byte) {
        if NETWORK_APIS.contains(&word) {
            found.push((position, format!("`{word}` is a network API")));
        }
    }
    for scheme in REMOTE_SCHEMES {
        for (position, _) in without_comments.match_indices(scheme) {
            // A scheme that follows a letter is the tail of a longer word, not an address.
            let preceded_by_letter =
                position > 0 && without_comments.as_bytes()[position - 1].is_ascii_alphabetic();
            if preceded_by_letter {
                continue;
            }
            let address = &without_comments[position..];
            if NAMESPACE_IDENTIFIERS
                .iter()
                .any(|identifier| address.starts_with(identifier))
            {
                continue;
            }
            found.push((position, format!("remote address (`{scheme}`)")));
        }
    }
    if path.ends_with(".css") {
        for (position, _) in without_comments.match_indices("url(//") {
            found.push((position, "remote address (`url(//`)".to_owned()));
        }
    }
    found.sort();
    found
}

// ---------------------------------------------------------------------------------------------
// Layer 1: the browser extension runs its own code alone, and in a page only at a click
// ---------------------------------------------------------------------------------------------

/// The manifests of the three packages of the extension (Phase 7, subphase 7E).
const EXTENSION_MANIFESTS: &[&str] = &[
    "apps/browser-extension/chrome/manifest.json",
    "apps/browser-extension/edge/manifest.json",
    "apps/browser-extension/firefox/manifest.json",
];

/// The sources of the extension, its pages, and the files of the package given to a browser as
/// they stand (Phase 8, subphase 8G: `find-media.js`, the one script that runs in a page).
const EXTENSION_SOURCES: &str = "apps/browser-extension/src/";
const EXTENSION_PAGES: &str = "apps/browser-extension/popup.html";
const EXTENSION_PACKAGE_FILES: &str = "apps/browser-extension/public/";

/// What no manifest of the extension declares (docs/phase-8-plan.md, section 4.10): a script in
/// every page at rest, a host at install, a file of the package that pages of the web could
/// reach, a policy of its own, a page that other pages could connect to, a sandbox.
const MANIFEST_KEYS_REFUSED: &[&str] = &[
    "content_scripts",
    "host_permissions",
    "web_accessible_resources",
    "content_security_policy",
    "externally_connectable",
    "sandbox",
];

/// The rule of Decision H of Phase 8 (docs/phase-8-plan.md, section 4.10), held of the sources:
/// no manifest asks for a script in every page or for a host at install; code runs in a page
/// only through `scripting.executeScript`, with a function of the extension's own or a file of
/// its package, never text made into code; nothing loads code at run time (`import()`); and the
/// pages of the extension load their scripts and styles from the package alone. The network
/// APIs are the matter of `interface code uses no network API`, which reads the same files.
pub fn extension_own_code(workspace: &Workspace) -> Check {
    let mut check =
        Check::new("the browser extension runs its own code alone, and in a page only at the user's click");
    for path in EXTENSION_MANIFESTS {
        match workspace.read(path) {
            Some(manifest) => {
                for what in manifest_problems(&manifest) {
                    check.problem(format!("{path}: {what}"));
                }
            }
            None => check.problem(format!("{path} is missing")),
        }
    }
    let package_files: Vec<&str> = workspace
        .files
        .iter()
        .map(String::as_str)
        .filter(|path| path.starts_with(EXTENSION_PACKAGE_FILES))
        .collect();
    let in_the_package =
        |file: &str| package_files.contains(&format!("{EXTENSION_PACKAGE_FILES}{file}").as_str());
    let mut calls = 0;
    let mut files = 0;
    for path in workspace.files_ending_with(&[".ts", ".js", ".html"]) {
        let is_a_source = path.starts_with(EXTENSION_SOURCES) || path == EXTENSION_PAGES;
        let is_a_package_file = path.starts_with(EXTENSION_PACKAGE_FILES);
        if !is_a_source && !is_a_package_file {
            continue;
        }
        let Some(source) = workspace.read(path) else {
            continue;
        };
        files += 1;
        let findings = if path.ends_with(".html") {
            page_problems(&source)
        } else if is_a_package_file {
            package_file_problems(&source)
        } else {
            let (found, counted) = script_run_problems(&source, &in_the_package);
            calls += counted;
            found
        };
        for (position, what) in findings {
            check.problem(format!("{path}:{}: {what}", line_of(&source, position)));
        }
    }
    if calls == 0 {
        check.problem("no call of executeScript was found: the rule has nothing to hold".to_owned());
    }
    check.note(format!(
        "{} manifests, {files} files, {calls} calls that run code in a page, {} files of the package",
        EXTENSION_MANIFESTS.len(),
        package_files.len()
    ));
    check
}

/// Whether a permission names a host: a pattern of a scheme, or every address.
fn names_a_host(permission: &str) -> bool {
    permission == "<all_urls>" || permission.contains("://") || permission.starts_with('*')
}

/// What is wrong with a manifest of the extension, in words.
fn manifest_problems(manifest: &str) -> Vec<String> {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(manifest) else {
        return vec!["the manifest is not JSON".to_owned()];
    };
    let Some(object) = value.as_object() else {
        return vec!["the manifest is not an object".to_owned()];
    };
    let mut problems = Vec::new();
    for key in MANIFEST_KEYS_REFUSED {
        if object.contains_key(*key) {
            problems.push(format!("the manifest declares `{key}`"));
        }
    }
    for key in ["permissions", "optional_permissions"] {
        if let Some(permissions) = object.get(key).and_then(serde_json::Value::as_array) {
            for permission in permissions {
                let permission = permission.as_str().unwrap_or("");
                if names_a_host(permission) {
                    problems.push(format!("`{key}` names a host: `{permission}`"));
                }
            }
        }
    }
    problems
}

/// The words with which an extension registers a script to run in pages at rest, without a
/// manifest's `content_scripts`: refused, as the manifest's key is.
const SCRIPTS_AT_REST: &[&str] = &["registerContentScripts", "updateContentScripts", "userScripts"];

/// Every call of `executeScript` in a source, held to its two forms, every `import()`, and every
/// word that would register a script to run in pages at rest. Returns what is wrong, and how
/// many calls were seen.
fn script_run_problems(source: &str, in_the_package: &dyn Fn(&str) -> bool) -> (Vec<(usize, String)>, usize) {
    let (without_comments, code_only) = javascript_without_comments(source);
    let mut problems = Vec::new();
    let mut calls = 0;
    // The brackets are matched in the code alone, where a text holds none; the argument is
    // then read with its texts, since a file is named in one.
    let bytes = code_only.as_bytes();
    for (position, word) in words(&code_only, is_javascript_word_byte) {
        if word == "import" {
            let next = skip_white_space(bytes, position + word.len());
            if bytes.get(next) == Some(&b'(') {
                problems.push((position, "`import()` loads code at run time".to_owned()));
            }
            continue;
        }
        if SCRIPTS_AT_REST.contains(&word) {
            problems.push((
                position,
                format!("`{word}` would register a script to run in pages at rest"),
            ));
            continue;
        }
        if word != "executeScript" {
            continue;
        }
        let open = skip_white_space(bytes, position + word.len());
        if bytes.get(open) != Some(&b'(') {
            // The name of the method, and no call.
            continue;
        }
        let Some(close) = matching_close(bytes, open, b'(', b')') else {
            problems.push((position, "the call of executeScript does not close".to_owned()));
            continue;
        };
        let first = skip_white_space(bytes, open + 1);
        if bytes.get(first) != Some(&b'{') {
            // The declaration of the method names its parameter and its type, `(injection:
            // ...)`; a call that hands a value by its name writes nothing out, and is refused.
            let name_end = (first..close)
                .find(|index| !is_javascript_word_byte(bytes[*index]))
                .unwrap_or(close);
            let is_a_declaration =
                name_end > first && bytes.get(skip_white_space(bytes, name_end)) == Some(&b':');
            if !is_a_declaration {
                calls += 1;
                problems.push((
                    position,
                    "executeScript is given an argument that is not written out".to_owned(),
                ));
            }
            continue;
        }
        calls += 1;
        let arguments = &without_comments[open + 1..close];
        for what in injection_problems(arguments, in_the_package) {
            problems.push((position, what));
        }
    }
    (problems, calls)
}

/// What is wrong with the argument of one call of `executeScript`: text made into code (`code`),
/// a file that is not of the package or not named as a text, a function not named by its name,
/// or neither a file nor a function.
fn injection_problems(arguments: &str, in_the_package: &dyn Fn(&str) -> bool) -> Vec<String> {
    let mut problems = Vec::new();
    if field_of(arguments, "code").is_some() {
        // Text made into code is the whole of what is wrong: nothing else is judged.
        problems.push("executeScript is given `code`: text made into code".to_owned());
        return problems;
    }
    let files = field_of(arguments, "files");
    let func = field_of(arguments, "func");
    match (files, func) {
        (None, None) => problems.push("executeScript names neither `files` nor `func`".to_owned()),
        (Some(_), Some(_)) => problems.push("executeScript names both `files` and `func`".to_owned()),
        (Some(list), None) => {
            let list = list.trim();
            let Some(inside) = list.strip_prefix('[').and_then(|rest| rest.strip_suffix(']')) else {
                problems.push("`files` of executeScript is not a list written out".to_owned());
                return problems;
            };
            let mut entries = 0;
            for entry in inside.split(',').map(str::trim).filter(|entry| !entry.is_empty()) {
                entries += 1;
                let Some(name) = entry.strip_prefix('"').and_then(|rest| rest.strip_suffix('"')) else {
                    problems.push(format!(
                        "`files` of executeScript holds `{entry}`, which is no name written out"
                    ));
                    continue;
                };
                if name.contains("://")
                    || name.starts_with('/')
                    || name.contains("..")
                    || !in_the_package(name)
                {
                    problems.push(format!(
                        "`files` of executeScript names `{name}`, which is no file of the package"
                    ));
                }
            }
            if entries == 0 {
                problems.push("`files` of executeScript names no file".to_owned());
            }
        }
        (None, Some(function)) => {
            let function = function.trim();
            let is_a_name = !function.is_empty()
                && !function.as_bytes()[0].is_ascii_digit()
                && function.bytes().all(is_javascript_word_byte);
            if !is_a_name {
                problems.push("`func` of executeScript is not a function named by its name".to_owned());
            }
        }
    }
    problems
}

/// The value written after `name:` in an object literal, up to the comma or the brace that
/// ends it, with brackets kept whole.
fn field_of<'text>(arguments: &'text str, name: &str) -> Option<&'text str> {
    let bytes = arguments.as_bytes();
    for (position, word) in words(arguments, is_javascript_word_byte) {
        if word != name {
            continue;
        }
        let colon = skip_white_space(bytes, position + word.len());
        if bytes.get(colon) != Some(&b':') {
            // A shorthand `{ files }`, or the word elsewhere: the value is not written here.
            if bytes
                .get(colon)
                .is_some_and(|byte| *byte == b',' || *byte == b'}')
            {
                return Some("");
            }
            continue;
        }
        let start = skip_white_space(bytes, colon + 1);
        let mut depth = 0_usize;
        let mut end = start;
        while end < bytes.len() {
            match bytes[end] {
                b'(' | b'[' | b'{' => depth += 1,
                b')' | b']' | b'}' if depth > 0 => depth -= 1,
                b',' | b'}' | b')' if depth == 0 => break,
                _ => {}
            }
            end += 1;
        }
        return Some(&arguments[start..end]);
    }
    None
}

/// What is wrong with a page of the extension: a script or a style loaded from anywhere but
/// the package, or a script written into the page.
fn page_problems(source: &str) -> Vec<(usize, String)> {
    let text = blank_between(source, "<!--", "-->");
    let mut problems = Vec::new();
    for attribute in ["src=\"", "href=\""] {
        for (position, _) in text.match_indices(attribute) {
            let start = position + attribute.len();
            let value = &text[start..];
            let value = &value[..value.find('"').unwrap_or(value.len())];
            let has_a_scheme = value.split_once(':').is_some_and(|(scheme, _)| {
                !scheme.is_empty()
                    && scheme
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'-' | b'.'))
                    && !value.starts_with('/')
            });
            if value.starts_with("//") || has_a_scheme {
                problems.push((position, format!("`{value}` is loaded from outside the package")));
            }
        }
    }
    let lower = text.to_ascii_lowercase();
    let mut from = 0;
    while let Some(found) = lower[from..].find("<script") {
        let position = from + found;
        let end = lower[position..]
            .find('>')
            .map_or(lower.len(), |offset| position + offset);
        let tag = &lower[position..end];
        if !tag.contains("src=") {
            problems.push((position, "a script is written into the page".to_owned()));
        }
        from = end;
    }
    problems
}

/// What is wrong with a file of the package that runs in a page: it imports, exports or
/// requires, which a browser would refuse or which would reach beyond the file.
fn package_file_problems(source: &str) -> Vec<(usize, String)> {
    let (_, code_only) = javascript_without_comments(source);
    words(&code_only, is_javascript_word_byte)
        .into_iter()
        .filter(|(_, word)| matches!(*word, "import" | "export" | "require"))
        .map(|(position, word)| {
            (
                position,
                format!("`{word}` reaches beyond the file, which stands alone"),
            )
        })
        .collect()
}

// ---------------------------------------------------------------------------------------------
// Test data stays inside the repository
// ---------------------------------------------------------------------------------------------

/// The one place that creates temporary folders: a helper that puts them in the build folder.
const SCRATCH_HELPER: &str = "tests/support/";

/// Names that reach the system's temporary folder: `std::env::temp_dir`, and the `tempfile` crate
/// and its `tempdir` function used directly.
const TEMPORARY_FOLDER_NAMES: &[&str] = &["temp_dir", "tempdir", "tempfile"];

/// Running the tests must write nothing outside the repository (docs/phase-3-plan.md, section 2.4).
pub fn scratch_folders(workspace: &Workspace) -> Check {
    let mut check = Check::new("tests keep their files inside the build folder");
    let mut files = 0;
    for path in workspace.files_ending_with(&[".rs"]) {
        if path.starts_with(SCRATCH_HELPER) {
            continue;
        }
        let Some(source) = workspace.read(path) else {
            continue;
        };
        files += 1;
        let code = rust_code_only(&source);
        for (position, word) in words(&code, is_rust_word_byte) {
            if TEMPORARY_FOLDER_NAMES.contains(&word) {
                check.problem(format!(
                    "{path}:{}: `{word}` reaches the system's temporary folder; use test_support::scratch_dir()",
                    line_of(&code, position)
                ));
            }
        }
    }
    for member in workspace.members() {
        if member.folder.starts_with(SCRATCH_HELPER.trim_end_matches('/')) {
            continue;
        }
        if member
            .package
            .dependencies
            .iter()
            .any(|dependency| dependency.name == "tempfile")
        {
            check.problem(format!(
                "{} depends on tempfile directly; use the test-support crate instead",
                member.name()
            ));
        }
    }
    check.note(format!("{files} Rust files outside {SCRATCH_HELPER}"));
    check
}

// ---------------------------------------------------------------------------------------------
// The scripts hold no character beyond ASCII
// ---------------------------------------------------------------------------------------------

/// Windows PowerShell 5.1, which the workflow runs the scripts with, reads a script file that has
/// no byte-order mark in the code page of the system, and not as UTF-8: a character beyond ASCII
/// in a script comes out as two or three others on the runner, and a name the script looks for
/// with one in it is found nowhere (the fifty-second run of the workflow). Such a character is
/// written as its number, `[char]0x2026`, and the files stay as every file of the repository
/// is: UTF-8 without a mark.
pub fn ascii_scripts(workspace: &Workspace) -> Check {
    let mut check = Check::new("the PowerShell scripts hold no character beyond ASCII");
    let mut files = 0;
    for path in workspace.files_ending_with(&[".ps1", ".psm1", ".psd1"]) {
        let Some(source) = workspace.read(path) else {
            continue;
        };
        files += 1;
        for (line, character) in characters_beyond_ascii(&source) {
            check.problem(format!(
                "{path}:{line}: the character U+{:04X} is written out here; write it as `[char]0x{:X}` instead, since Windows PowerShell reads the file in the code page of the system",
                u32::from(character),
                u32::from(character)
            ));
        }
    }
    check.note(format!("{files} scripts looked through"));
    check
}

/// Every character beyond ASCII in `text`, with the line it stands on, counted from one.
fn characters_beyond_ascii(text: &str) -> Vec<(usize, char)> {
    text.char_indices()
        .filter(|(_, character)| !character.is_ascii())
        .map(|(position, character)| (line_of(text, position), character))
        .collect()
}

// ---------------------------------------------------------------------------------------------
// No file names the account of the machine it was written on
// ---------------------------------------------------------------------------------------------

/// How the folder of a user is written in what is kept in the repository: in a report, in the
/// output of a script that is copied into one, in what this tool writes (docs/roadmap.md, D74).
pub const USER_FOLDER_PLACEHOLDER: &str = "<USERPROFILE>";

/// The variables in which a system names the folder of the user who runs a program.
const USER_FOLDER_VARIABLES: &[&str] = &["USERPROFILE", "HOME"];

/// The folders of the user who runs this tool, as the system names them. Usually one; a shell
/// of another system's kind on Windows sets a second variable, and both are looked for.
pub fn folders_of_the_user() -> Vec<String> {
    let mut folders: Vec<String> = Vec::new();
    for variable in USER_FOLDER_VARIABLES {
        let Ok(folder) = std::env::var(variable) else {
            continue;
        };
        let folder = folder.trim_end_matches(['\\', '/']).to_owned();
        if is_a_folder_of_a_user(&folder) && !folders.contains(&folder) {
            folders.push(folder);
        }
    }
    folders
}

/// Whether a text can be the folder of one user: a path below the root of a volume. The root
/// itself, which a system may name for an account that has no folder, names nobody, and is in
/// every path.
fn is_a_folder_of_a_user(folder: &str) -> bool {
    let below_the_root = folder
        .split(['\\', '/'])
        .filter(|part| !part.is_empty() && !part.ends_with(':'))
        .count();
    below_the_root >= 1 && folder.len() >= 4
}

/// The ways one folder is written in a file: as the system writes it, with every backslash
/// doubled or doubled twice, as text inside a program or inside JSON has it, and with forward
/// slashes.
fn written_forms(folder: &str) -> Vec<String> {
    let mut forms = vec![folder.to_owned()];
    if folder.contains('\\') {
        forms.push(folder.replace('\\', "\\\\"));
        forms.push(folder.replace('\\', "\\\\\\\\"));
        forms.push(folder.replace('\\', "/"));
    }
    forms
}

/// Where `form` stands in `text` as a whole name: not as the beginning of a longer name, and,
/// where it begins with a slash, not as the end of a longer path. The letters of a path of
/// Windows are compared without regard to their case, as Windows compares them.
fn places_of(text: &str, form: &str) -> Vec<usize> {
    let of_windows = form.contains('\\') || form.as_bytes().get(1) == Some(&b':');
    let (haystack, needle) = if of_windows {
        (text.to_ascii_lowercase(), form.to_ascii_lowercase())
    } else {
        (text.to_owned(), form.to_owned())
    };
    let is_part_of_a_name = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.');
    let bytes = haystack.as_bytes();
    let mut places = Vec::new();
    let mut from = 0;
    while let Some(found) = haystack[from..].find(&needle) {
        let start = from + found;
        let end = start + needle.len();
        let goes_on = bytes
            .get(end)
            .is_some_and(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'));
        let is_the_end_of_a_longer_path =
            needle.starts_with('/') && start > 0 && is_part_of_a_name(bytes[start - 1]);
        if !goes_on && !is_the_end_of_a_longer_path {
            places.push(start);
        }
        from = end;
    }
    places
}

/// The lines of `text` that name `folder`, in any of the ways it is written. Counted from one.
fn lines_that_name(text: &str, folder: &str) -> Vec<usize> {
    let mut lines: Vec<usize> = written_forms(folder)
        .iter()
        .flat_map(|form| places_of(text, form))
        .map(|place| line_of(text, place))
        .collect();
    lines.sort_unstable();
    lines.dedup();
    lines
}

/// `text` with every folder of `folders` written as the placeholder.
fn with_placeholders(text: &str, folders: &[String]) -> String {
    let mut masked = text.to_owned();
    for folder in folders {
        // No form of a folder holds another one of its forms, so their order does not matter.
        for form in written_forms(folder) {
            // From the last place to the first, so that the places before it stay where they are.
            for start in places_of(&masked, &form).into_iter().rev() {
                masked.replace_range(start..start + form.len(), USER_FOLDER_PLACEHOLDER);
            }
        }
    }
    masked
}

/// What this tool writes to a file that may be kept, with the folder of the user who runs it
/// written as the placeholder: a report in the repository does not name the account of the
/// machine it was made on.
pub fn without_the_folder_of_the_user(text: &str) -> String {
    let mut folders = folders_of_the_user();
    // A folder that lies in another one is replaced after it.
    folders.sort_by_key(|folder| std::cmp::Reverse(folder.len()));
    with_placeholders(text, &folders)
}

/// The repository is public, and what is kept in it was written on somebody's machine: the
/// output of a script, a path in a measurement, a line of a log. None of it may name the folder
/// of that user, which carries the name of the account. This looks for the folder of whoever
/// runs the check, in every file git tracks or would track. It does not print the folder.
///
/// It is a tripwire for the machine it runs on, and says nothing of another machine's names: a
/// file that was written elsewhere is looked at where it was written.
pub fn user_folders(workspace: &Workspace) -> Check {
    let mut check = Check::new("no file names the folder of the user who runs this check");
    let folders = folders_of_the_user();
    if folders.is_empty() {
        check.note("the system names no folder of a user here: nothing was looked for");
        return check;
    }
    let mut files = 0;
    for path in &workspace.files {
        let Some(text) = workspace.read(path) else {
            continue;
        };
        files += 1;
        let mut lines: Vec<usize> = folders
            .iter()
            .flat_map(|folder| lines_that_name(&text, folder))
            .collect();
        lines.sort_unstable();
        lines.dedup();
        for line in lines {
            check.problem(format!(
                "{path}:{line}: the folder of the user is written out here; write `{USER_FOLDER_PLACEHOLDER}` in its place"
            ));
        }
    }
    check.note(format!(
        "{files} files of text looked through, for the folder the system names for this user (not printed here)"
    ));
    check
}

// ---------------------------------------------------------------------------------------------
// Temporary names
// ---------------------------------------------------------------------------------------------

pub struct Name {
    pub what: &'static str,
    pub text: &'static str,
}

/// The names of the product (docs/roadmap.md, D2 and D114), defined once in `ipc-protocol`
/// (`brand.rs`) and written into the shell's configuration file, which `check-architecture`
/// holds to the same two. Their occurrences are counted for the record.
pub const NAMES: &[Name] = &[
    Name {
        what: "display name",
        text: ipc_protocol::brand::PRODUCT_NAME,
    },
    Name {
        what: "application identifier",
        text: ipc_protocol::brand::IDENTIFIER,
    },
];

/// The temporary names of Phases 3 to 6, replaced in subphase 7A of Phase 7 (D114). They may
/// stand only where their time is described: the documents, and this check.
pub const FORMER_NAMES: &[Name] = &[
    Name {
        what: "former display name",
        text: "Download Manager (dev)",
    },
    Name {
        what: "former application identifier",
        text: "dev.dlm.placeholder",
    },
];

/// Where the former names may still be written.
const FORMER_NAME_HOMES: &[&str] = &["docs/", "xtask/src/sources.rs"];

/// The working codename. It is used for internal names throughout, so it is listed, not restricted.
pub const CODENAME: &str = "dlm";

/// How often each temporary name occurs, per file.
pub struct Occurrences {
    pub by_name: Vec<BTreeMap<String, usize>>,
    pub by_former_name: Vec<BTreeMap<String, usize>>,
    pub codename: BTreeMap<String, usize>,
}

fn count_in_files(workspace: &Workspace, names: &[Name]) -> Vec<BTreeMap<String, usize>> {
    let mut by_name = vec![BTreeMap::new(); names.len()];
    for path in &workspace.files {
        let Some(text) = workspace.read(path) else {
            continue;
        };
        for (name, counts) in names.iter().zip(by_name.iter_mut()) {
            let count = text.matches(name.text).count();
            if count > 0 {
                counts.insert(path.clone(), count);
            }
        }
    }
    by_name
}

pub fn name_occurrences(workspace: &Workspace) -> Occurrences {
    let mut codename = BTreeMap::new();
    for path in &workspace.files {
        let Some(text) = workspace.read(path) else {
            continue;
        };
        let count = count_codename(&text);
        if count > 0 {
            codename.insert(path.clone(), count);
        }
    }
    Occurrences {
        by_name: count_in_files(workspace, NAMES),
        by_former_name: count_in_files(workspace, FORMER_NAMES),
        codename,
    }
}

/// The names of the product are what `ipc-protocol` says, and the temporary names of the phases
/// before the branding are gone from everything but the documents.
pub fn names(workspace: &Workspace) -> Check {
    let mut check =
        Check::new("the names of the product are the ones decided, and the former names are gone");
    let occurrences = name_occurrences(workspace);
    for (name, counts) in FORMER_NAMES.iter().zip(&occurrences.by_former_name) {
        for (path, count) in counts {
            if !starts_with_any(path, FORMER_NAME_HOMES) {
                check.problem(format!(
                    "{path}: the {} `{}` is still written here ({count} times); the name is `{}` since Phase 7 (D114)",
                    name.what,
                    name.text,
                    NAMES.iter().find(|current| current.what.ends_with(&name.what["former ".len()..])).map_or("", |current| current.text)
                ));
            }
        }
    }
    for (name, counts) in NAMES.iter().zip(&occurrences.by_name) {
        check.note(format!(
            "{} `{}`: {} occurrences in {} files",
            name.what,
            name.text,
            counts.values().sum::<usize>(),
            counts.len()
        ));
    }
    check.note(format!(
        "codename `{CODENAME}`: {} occurrences in {} files (`cargo xtask names` lists them)",
        occurrences.codename.values().sum::<usize>(),
        occurrences.codename.len()
    ));
    check
}

/// Prints every occurrence of the names, the former names and the codename.
pub fn list_names(workspace: &Workspace) {
    let occurrences = name_occurrences(workspace);
    for (name, counts) in NAMES.iter().zip(&occurrences.by_name) {
        println!("{} `{}`", name.what, name.text);
        print_counts(counts);
    }
    for (name, counts) in FORMER_NAMES.iter().zip(&occurrences.by_former_name) {
        println!("{} `{}`", name.what, name.text);
        print_counts(counts);
    }
    println!("codename `{CODENAME}`");
    print_counts(&occurrences.codename);
}

fn print_counts(counts: &BTreeMap<String, usize>) {
    if counts.is_empty() {
        println!("    (no occurrence)");
    }
    for (path, count) in counts {
        println!("  {count:4}  {path}");
    }
}

/// Occurrences of the codename as a word of its own, in any letter case.
fn count_codename(text: &str) -> usize {
    let lower = text.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    lower
        .match_indices(CODENAME)
        .filter(|(position, _)| {
            let before = position.checked_sub(1).and_then(|index| bytes.get(index));
            let after = bytes.get(position + CODENAME.len());
            !before.is_some_and(u8::is_ascii_alphabetic) && !after.is_some_and(u8::is_ascii_alphabetic)
        })
        .count()
}

// ---------------------------------------------------------------------------------------------
// Reading source text
// ---------------------------------------------------------------------------------------------

/// Rust source with comments and the contents of string and character literals replaced by spaces.
/// Line breaks and everything else keep their positions.
pub fn rust_code_only(source: &str) -> String {
    let bytes = source.as_bytes();
    let mut output = bytes.to_vec();
    let mut index = 0;
    while index < bytes.len() {
        let rest = &bytes[index..];
        if rest.starts_with(b"//") {
            let end = line_end(bytes, index);
            blank(&mut output, index, end);
            index = end;
        } else if rest.starts_with(b"/*") {
            let end = rust_block_comment_end(bytes, index);
            blank(&mut output, index, end);
            index = end;
        } else if let Some(end) = raw_string_end(bytes, index) {
            blank(&mut output, index, end);
            index = end;
        } else if rest[0] == b'"' {
            let end = quoted_end(bytes, index, b'"');
            blank(&mut output, index + 1, end.saturating_sub(1).max(index + 1));
            index = end;
        } else if rest[0] == b'\'' {
            match character_literal_end(source, index) {
                Some(end) => {
                    blank(&mut output, index + 1, end - 1);
                    index = end;
                }
                // A lifetime or a loop label.
                None => index += 1,
            }
        } else {
            index += 1;
        }
    }
    String::from_utf8_lossy(&output).into_owned()
}

/// Rust block comments nest.
fn rust_block_comment_end(bytes: &[u8], start: usize) -> usize {
    let mut depth = 0_usize;
    let mut index = start;
    while index < bytes.len() {
        let rest = &bytes[index..];
        if rest.starts_with(b"/*") {
            depth += 1;
            index += 2;
        } else if rest.starts_with(b"*/") {
            depth = depth.saturating_sub(1);
            index += 2;
            if depth == 0 {
                return index;
            }
        } else {
            index += 1;
        }
    }
    bytes.len()
}

/// The end of a raw string (`r"..."`, `r#"..."#`, with an optional `b` or `c` in front) that starts
/// at `index`, or `None` if no raw string starts there.
fn raw_string_end(bytes: &[u8], index: usize) -> Option<usize> {
    if bytes[index] != b'r' {
        return None;
    }
    if index > 0 && is_rust_word_byte(bytes[index - 1]) {
        let is_prefix = matches!(bytes[index - 1], b'b' | b'c');
        let prefix_starts_word = index < 2 || !is_rust_word_byte(bytes[index - 2]);
        if !(is_prefix && prefix_starts_word) {
            return None;
        }
    }
    let mut cursor = index + 1;
    let mut hashes = 0;
    while bytes.get(cursor) == Some(&b'#') {
        hashes += 1;
        cursor += 1;
    }
    if bytes.get(cursor) != Some(&b'"') {
        return None;
    }
    cursor += 1;
    while cursor < bytes.len() {
        if bytes[cursor] == b'"' {
            let closing = &bytes[cursor + 1..];
            if closing.len() >= hashes && closing[..hashes].iter().all(|byte| *byte == b'#') {
                return Some(cursor + 1 + hashes);
            }
        }
        cursor += 1;
    }
    Some(bytes.len())
}

/// The end of a quoted literal that starts at `start`, honouring backslash escapes.
fn quoted_end(bytes: &[u8], start: usize, quote: u8) -> usize {
    let mut index = start + 1;
    while index < bytes.len() {
        if bytes[index] == b'\\' {
            index += 2;
        } else if bytes[index] == quote {
            return index + 1;
        } else {
            index += 1;
        }
    }
    bytes.len()
}

/// The end of a character literal that starts at `index`, or `None` for a lifetime or a label.
fn character_literal_end(source: &str, index: usize) -> Option<usize> {
    let rest = source.get(index + 1..)?;
    let mut characters = rest.char_indices();
    let (_, first) = characters.next()?;
    if first == '\\' {
        let (_, escaped) = characters.next()?;
        let after_escape = 1 + escaped.len_utf8();
        // The longest escape is `\u{10FFFF}`.
        let closing = rest.get(after_escape..)?.find('\'')?;
        (closing <= 8).then_some(index + 1 + after_escape + closing + 1)
    } else {
        let (position, second) = characters.next()?;
        (second == '\'').then_some(index + 1 + position + 1)
    }
}

/// JavaScript or TypeScript source in two forms: with comments blanked, and with comments and the
/// contents of string literals blanked. Template literals are followed into their `${...}` parts.
///
/// Regular-expression literals are not recognised; one that contains a quote character would be
/// read as the start of a string. The linter is the precise tool; this is the backstop.
fn javascript_without_comments(source: &str) -> (String, String) {
    enum Context {
        Code { open_braces: usize },
        Template,
    }

    let bytes = source.as_bytes();
    let mut without_comments = bytes.to_vec();
    let mut code_only = bytes.to_vec();
    let mut stack = vec![Context::Code { open_braces: 0 }];
    let mut index = 0;
    while index < bytes.len() {
        let rest = &bytes[index..];
        let nesting = stack.len();
        let Some(context) = stack.last_mut() else {
            break;
        };
        match context {
            Context::Template => {
                if rest[0] == b'\\' {
                    blank(&mut code_only, index, index + 2);
                    index += 2;
                } else if rest[0] == b'`' {
                    stack.pop();
                    index += 1;
                } else if rest.starts_with(b"${") {
                    stack.push(Context::Code { open_braces: 0 });
                    index += 2;
                } else {
                    blank(&mut code_only, index, index + 1);
                    index += 1;
                }
            }
            Context::Code { open_braces } => {
                if rest.starts_with(b"//") {
                    let end = line_end(bytes, index);
                    blank(&mut without_comments, index, end);
                    blank(&mut code_only, index, end);
                    index = end;
                } else if rest.starts_with(b"/*") {
                    let end = find_from(bytes, index + 2, b"*/").map_or(bytes.len(), |position| position + 2);
                    blank(&mut without_comments, index, end);
                    blank(&mut code_only, index, end);
                    index = end;
                } else if rest[0] == b'"' || rest[0] == b'\'' {
                    let end = quoted_end(bytes, index, rest[0]);
                    blank(&mut code_only, index + 1, end.saturating_sub(1).max(index + 1));
                    index = end;
                } else if rest[0] == b'`' {
                    stack.push(Context::Template);
                    index += 1;
                } else if rest[0] == b'{' {
                    *open_braces += 1;
                    index += 1;
                } else if rest[0] == b'}' {
                    if *open_braces == 0 && nesting > 1 {
                        // The end of a `${...}` part: back to the template literal around it.
                        stack.pop();
                    } else {
                        *open_braces = open_braces.saturating_sub(1);
                    }
                    index += 1;
                } else {
                    index += 1;
                }
            }
        }
    }
    (
        String::from_utf8_lossy(&without_comments).into_owned(),
        String::from_utf8_lossy(&code_only).into_owned(),
    )
}

/// Blanks every region that starts with `open` and ends with `close`.
fn blank_between(source: &str, open: &str, close: &str) -> String {
    let bytes = source.as_bytes();
    let mut output = bytes.to_vec();
    let mut index = 0;
    while let Some(start) = find_from(bytes, index, open.as_bytes()) {
        let end = find_from(bytes, start + open.len(), close.as_bytes())
            .map_or(bytes.len(), |position| position + close.len());
        blank(&mut output, start, end);
        index = end;
    }
    String::from_utf8_lossy(&output).into_owned()
}

fn find_from(bytes: &[u8], start: usize, needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || start >= bytes.len() {
        return None;
    }
    bytes[start..]
        .windows(needle.len())
        .position(|window| window == needle)
        .map(|position| start + position)
}

/// Replaces bytes with spaces, keeping line breaks so that line numbers stay right.
fn blank(output: &mut [u8], start: usize, end: usize) {
    let end = end.min(output.len());
    if start >= end {
        return;
    }
    for byte in &mut output[start..end] {
        if *byte != b'\n' {
            *byte = b' ';
        }
    }
}

fn line_end(bytes: &[u8], start: usize) -> usize {
    bytes[start..]
        .iter()
        .position(|byte| *byte == b'\n')
        .map_or(bytes.len(), |position| start + position)
}

fn skip_white_space(bytes: &[u8], mut index: usize) -> usize {
    while bytes.get(index).is_some_and(u8::is_ascii_whitespace) {
        index += 1;
    }
    index
}

/// The position of the bracket that closes the one at `open_at`.
fn matching_close(bytes: &[u8], open_at: usize, open: u8, close: u8) -> Option<usize> {
    let mut depth = 0_usize;
    for (offset, byte) in bytes.get(open_at..)?.iter().enumerate() {
        if *byte == open {
            depth += 1;
        } else if *byte == close {
            depth = depth.checked_sub(1)?;
            if depth == 0 {
                return Some(open_at + offset);
            }
        }
    }
    None
}

/// The text before the first comma that is not inside brackets.
fn first_argument(arguments: &str) -> &str {
    let mut depth = 0_usize;
    for (position, byte) in arguments.bytes().enumerate() {
        match byte {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth = depth.saturating_sub(1),
            b',' if depth == 0 => return &arguments[..position],
            _ => {}
        }
    }
    arguments
}

fn is_rust_word_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

fn is_javascript_word_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'$'
}

/// Every maximal run of word bytes in `text` that does not start with a digit, with its position.
fn words(text: &str, is_word_byte: fn(u8) -> bool) -> Vec<(usize, &str)> {
    let bytes = text.as_bytes();
    let mut found = Vec::new();
    let mut index = 0;
    while index < bytes.len() {
        if !is_word_byte(bytes[index]) {
            index += 1;
            continue;
        }
        let start = index;
        while index < bytes.len() && is_word_byte(bytes[index]) {
            index += 1;
        }
        if !bytes[start].is_ascii_digit() {
            found.push((start, &text[start..index]));
        }
    }
    found
}

fn starts_with_any(path: &str, prefixes: &[&str]) -> bool {
    prefixes.iter().any(|prefix| path.starts_with(prefix))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_character_beyond_ascii_in_a_script_is_found_with_its_line() {
        let script = "$a = 'plain'\n$b = \"Move to queue\u{2026}\"\n$c = [char]0x2026\n# caf\u{e9}\n";
        assert_eq!(characters_beyond_ascii(script), [(2, '\u{2026}'), (4, '\u{e9}')]);
        assert!(characters_beyond_ascii("nothing beyond ASCII\n").is_empty());
    }

    #[test]
    fn the_folder_of_a_user_is_found_however_it_is_written_and_is_written_as_a_placeholder() {
        // Made-up folders: the check itself looks for the folder of whoever runs it.
        let folder = r"C:\Users\Zoe";
        let text = [
            // As the system writes it, in the output of a script.
            r"ok    the database is in the application's own folder  (C:\Users\Zoe\AppData\Local\app\data.sqlite3)",
            // As JSON writes it, and as JSON inside JSON does.
            r#"  "program": "C:\\Users\\Zoe\\repository\\target\\release\\app.exe","#,
            r#"  "line": "{\"path\":\"C:\\\\Users\\\\Zoe\\\\file\"}","#,
            // With forward slashes, in other letters, and at the end of a line.
            "cd C:/Users/Zoe/repository",
            r"c:\users\zoe\Desktop",
            r"the folder is C:\Users\Zoe",
            // Another user, a folder of nobody, and what only begins alike.
            r"C:\Users\Zoey\AppData",
            r"C:\Users\Public\Documents, C:\UsersZoe and C:\Users\Zoe-old",
            // The placeholders name nobody.
            r"<USERPROFILE>\AppData\Local and %USERPROFILE%\AppData\Local",
        ]
        .join("\n");
        assert_eq!(lines_that_name(&text, folder), [1, 2, 3, 4, 5, 6]);

        let masked = with_placeholders(&text, &[folder.to_owned()]);
        assert!(lines_that_name(&masked, folder).is_empty(), "{masked}");
        assert!(
            masked.contains(r"(<USERPROFILE>\AppData\Local\app\data.sqlite3)"),
            "{masked}"
        );
        assert!(
            masked.contains(r#""program": "<USERPROFILE>\\repository\\target\\release\\app.exe""#),
            "{masked}"
        );
        assert!(
            masked.contains(r#"{\"path\":\"<USERPROFILE>\\\\file\"}"#),
            "{masked}"
        );
        assert!(masked.contains("cd <USERPROFILE>/repository"), "{masked}");
        assert!(masked.contains(r"<USERPROFILE>\Desktop"), "{masked}");
        assert!(masked.ends_with(r"%USERPROFILE%\AppData\Local"), "{masked}");
        // What named nobody is as it was.
        for untouched in [
            r"C:\Users\Zoey\AppData",
            r"C:\Users\Public\Documents",
            r"C:\Users\Zoe-old",
        ] {
            assert!(masked.contains(untouched), "{untouched}: {masked}");
        }
        // Writing it a second time changes nothing.
        assert_eq!(with_placeholders(&masked, &[folder.to_owned()]), masked);

        // A folder as the other systems write it: letters count as they are written, and the
        // end of a longer path is another folder.
        let home = "/home/zoe";
        let text = [
            "/home/zoe/.config/app/settings",
            "HOME=/home/zoe",
            "see /home/zoe.",
            "/home/zoey/x",
            "/mnt/home/zoe/x and docs/home/zoe",
            "/Home/Zoe",
        ]
        .join("\n");
        assert_eq!(lines_that_name(&text, home), [1, 2, 3]);
        let masked = with_placeholders(&text, &[home.to_owned()]);
        assert!(
            masked.starts_with("<USERPROFILE>/.config/app/settings\nHOME=<USERPROFILE>\n"),
            "{masked}"
        );
        assert!(masked.contains("/mnt/home/zoe/x and docs/home/zoe"), "{masked}");

        // Of two folders of which one lies in the other, each is replaced as itself when the
        // longer one comes first.
        let both = with_placeholders(
            "/home/zoe/work/file and /home/zoe/file",
            &["/home/zoe/work".to_owned(), "/home/zoe".to_owned()],
        );
        assert_eq!(both, "<USERPROFILE>/file and <USERPROFILE>/file");
    }

    #[test]
    fn the_root_of_a_volume_is_the_folder_of_nobody() {
        for nobody in ["", "/", "C:", r"C:\", "C:/", "//"] {
            assert!(!is_a_folder_of_a_user(nobody), "{nobody}");
        }
        for somebody in [
            r"C:\Users\Zoe",
            "C:/Users/Zoe",
            "/home/zoe",
            "/Users/zoe",
            "/root",
        ] {
            assert!(is_a_folder_of_a_user(somebody), "{somebody}");
        }
        // What the system names here is looked for as it is, without a separator at its end.
        for folder in folders_of_the_user() {
            assert!(is_a_folder_of_a_user(&folder));
            assert!(!folder.ends_with(['\\', '/']));
            // And what this tool writes to a file names it as the placeholder.
            let written = without_the_folder_of_the_user(&format!("in {folder} and below it"));
            assert_eq!(written, format!("in {USER_FOLDER_PLACEHOLDER} and below it"));
        }
    }

    fn keys(source: &str) -> Vec<String> {
        platform_conditions_in(&rust_code_only(source))
            .into_iter()
            .map(|(_, key)| key)
            .collect()
    }

    /// The one read the Windows file may make, in a function of its own.
    const THE_READ: &str =
        "fn read() {\n    let bytes = unsafe { std::slice::from_raw_parts_mut(address, length) };\n}\n";

    /// The one entry into Tokio the Windows file may make, in a function of its own.
    const THE_CREATE: &str = "fn create() {\n    let server = unsafe { options.create_with_security_attributes_raw(name, pointer) };\n}\n";

    /// The one entry into Tokio the Unix file may make, in a function of its own.
    const THE_PRE_EXEC: &str = "fn enter() {\n    let _ = unsafe { command.pre_exec(closure) };\n}\n";

    /// The one call on a type the Unix file may make, in a function of its own.
    const THE_WRAP: &str =
        "fn wrap() {\n    let values = unsafe { CFArray::wrap_under_get_rule(reference) };\n}\n";

    /// The Unix file as the rule wants it: its nine calls, each once, its entry, and its call
    /// on a type.
    fn the_unix_file() -> String {
        let mut text: String = UNSAFE_CALLS_UNIX
            .iter()
            .map(|call| format!("fn f() {{ unsafe {{ {call}(group, signal) }}; }}\n"))
            .collect();
        text.push_str(THE_PRE_EXEC);
        text.push_str(THE_WRAP);
        text
    }

    #[test]
    fn the_word_unsafe_is_found_in_code_and_not_in_comments_text_or_longer_words() {
        let elsewhere = "crates/storage/src/lib.rs";
        let mut approved: String = UNSAFE_CALLS
            .iter()
            .map(|call| format!("fn f() {{ unsafe {{ {call}(handle, &raw mut output) }}; }}\n"))
            .collect();
        approved.push_str(THE_READ);
        approved.push_str(THE_CREATE);
        let the_file = (UNSAFE_FILE, approved.as_str());
        let unix = the_unix_file();
        let the_unix_file = (UNSAFE_FILE_UNIX, unix.as_str());

        // Comments, strings, and words that only contain it are not code that is unsafe.
        let harmless = "#![forbid(unsafe_code)]\n// unsafe { }\nconst TEXT: &str = \"unsafe { }\";\nfn unsafe_free() {}\n";
        assert!(unsafe_code_problems([(elsewhere, harmless), the_file, the_unix_file]).is_empty());

        let block = "fn f(p: *const u8) -> u8 {\n    unsafe { *p }\n}\n";
        let problems = unsafe_code_problems([(elsewhere, block), the_file, the_unix_file]);
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert!(
            problems[0].starts_with("crates/storage/src/lib.rs:2: `unsafe` code"),
            "{problems:?}"
        );

        // Without the two files there is nothing for the rule to be about: each is missed.
        let problems = unsafe_code_problems([(elsewhere, harmless)]);
        assert_eq!(problems.len(), 2, "{problems:?}");
        assert!(
            problems.iter().all(|problem| problem.contains("does not exist")),
            "{problems:?}"
        );
        let problems = unsafe_code_problems([(elsewhere, harmless), the_file]);
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert!(problems[0].starts_with(UNSAFE_FILE_UNIX), "{problems:?}");
    }

    #[test]
    fn the_unix_file_makes_its_nine_calls_its_entry_and_its_call_on_a_type_once_each_and_nothing_else() {
        let windows: String = UNSAFE_CALLS
            .iter()
            .map(|call| format!("fn f() {{ unsafe {{ {call}(handle, &raw mut output) }}; }}\n"))
            .chain([THE_READ.to_owned(), THE_CREATE.to_owned()])
            .collect();
        let problems_of =
            |unix: &str| unsafe_code_problems([(UNSAFE_FILE, windows.as_str()), (UNSAFE_FILE_UNIX, unix)]);
        assert_eq!(UNSAFE_CALLS_UNIX.len(), 9);
        assert_eq!(UNSAFE_ON_A_TYPE, "CFArray::wrap_under_get_rule");
        assert_eq!(problems_of(&the_unix_file()), Vec::<String>::new());

        // The entry is not there; it is there twice; it is over two names, or over none.
        let calls: String = the_unix_file().replace(THE_PRE_EXEC, "");
        let problems = problems_of(&calls);
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert!(
            problems[0].contains("the entry pre_exec is approved and is not made"),
            "{problems:?}"
        );
        let twice = format!(
            "{}{}",
            the_unix_file(),
            THE_PRE_EXEC.replace("fn enter", "fn again")
        );
        assert!(
            problems_of(&twice)
                .iter()
                .any(|problem| problem.contains("pre_exec is used in 2 places"))
        );
        for (was, is) in [
            ("(closure)", "(closure, more)"),
            ("(closure)", "()"),
            ("(closure)", "(make_closure())"),
        ] {
            let text = format!("{calls}{}", THE_PRE_EXEC.replace(was, is));
            let problems = problems_of(&text);
            assert!(
                problems
                    .iter()
                    .any(|problem| problem.contains("must be one name")),
                "{is}: {problems:?}"
            );
        }

        // The call on a type likewise: not there; there twice; over a call, two names or none;
        // and on another type, which is no approved call of either kind.
        let without = the_unix_file().replace(THE_WRAP, "");
        let problems = problems_of(&without);
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert!(
            problems[0]
                .contains("the call on a type CFArray::wrap_under_get_rule is approved and is not made"),
            "{problems:?}"
        );
        let twice = format!("{}{}", the_unix_file(), THE_WRAP.replace("fn wrap", "fn again"));
        assert!(
            problems_of(&twice)
                .iter()
                .any(|problem| problem.contains("CFArray::wrap_under_get_rule is used in 2 places")),
            "{:?}",
            problems_of(&twice)
        );
        for (was, is) in [
            ("(reference)", "(list.as_concrete_TypeRef())"),
            ("(reference)", "(reference, more)"),
            ("(reference)", "()"),
        ] {
            let text = format!("{without}{}", THE_WRAP.replace(was, is));
            let problems = problems_of(&text);
            assert!(
                problems.iter().any(|problem| problem
                    .contains("the arguments of CFArray::wrap_under_get_rule must be one name")),
                "{is}: {problems:?}"
            );
        }
        let other_type = format!("{without}{}", THE_WRAP.replace("CFArray::", "CFString::"));
        let problems = problems_of(&other_type);
        assert!(
            problems
                .iter()
                .any(|problem| problem.contains("must consist of one of the approved calls")),
            "{problems:?}"
        );
        // The Windows file has no call on a type.
        let problems = unsafe_code_problems([
            (UNSAFE_FILE, format!("{windows}{THE_WRAP}").as_str()),
            (UNSAFE_FILE_UNIX, the_unix_file().as_str()),
        ]);
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert!(
            problems[0].starts_with(UNSAFE_FILE)
                && problems[0].contains("must consist of one of the approved calls"),
            "{problems:?}"
        );

        // A call of the Windows file is not one of the Unix file's, and the read is not for it.
        let text = format!(
            "{}{}",
            the_unix_file(),
            "fn g() { unsafe { CloseHandle(handle) }; }\n"
        );
        let problems = problems_of(&text);
        assert!(
            problems
                .iter()
                .any(|problem| problem.contains("must consist of one of the approved calls")),
            "{problems:?}"
        );
        let text = format!("{}{THE_READ}", the_unix_file());
        assert!(!problems_of(&text).is_empty());
        // One of the calls is missing.
        let text = the_unix_file().replacen("fn f() { unsafe { kill(group, signal) }; }\n", "", 1);
        let problems = problems_of(&text);
        assert!(
            problems
                .iter()
                .any(|problem| problem.contains("kill is approved and is not called")),
            "{problems:?}"
        );
    }

    #[test]
    fn the_entry_into_tokio_is_made_once_on_a_name_over_two_names() {
        let calls: String = UNSAFE_CALLS
            .iter()
            .map(|call| format!("fn f() {{ unsafe {{ {call}(handle, &raw mut output) }}; }}\n"))
            .collect();
        let unix = the_unix_file();
        let problems_of = |create: &str| {
            let text = format!("{calls}{THE_READ}{create}");
            unsafe_code_problems([(UNSAFE_FILE, text.as_str()), (UNSAFE_FILE_UNIX, unix.as_str())])
        };
        assert_eq!(problems_of(THE_CREATE), Vec::<String>::new());
        // Not there, and there twice.
        let problems = problems_of("");
        assert!(
            problems
                .iter()
                .any(|problem| problem.contains("is approved and is not made")),
            "{problems:?}"
        );
        let problems = problems_of(&format!(
            "{THE_CREATE}{}",
            THE_CREATE.replace("fn create", "fn again")
        ));
        assert!(
            problems
                .iter()
                .any(|problem| problem.contains("is used in 2 places")),
            "{problems:?}"
        );
        // Arguments that are not two names, a receiver that is computed, and the function by
        // another name.
        for (was, is) in [
            ("(name, pointer)", "(name, attributes.as_mut_ptr())"),
            ("(name, pointer)", "(name)"),
            ("options.create_with", "ServerOptions::new().create_with"),
            ("create_with_security_attributes_raw", "create"),
        ] {
            let problems = problems_of(&THE_CREATE.replace(was, is));
            assert!(!problems.is_empty(), "{is}");
        }
    }

    #[test]
    fn the_one_file_must_make_each_approved_call_once_in_a_block_of_its_own() {
        let block = |call: &str| {
            format!(
                "fn f() {{\n    let _ = unsafe {{\n        {call}(\n            handle,\n            &raw mut output,\n        )\n    }};\n}}\n"
            )
        };
        // The list is the twenty-four calls the owner approved, by name (D26, D41, D50, D81,
        // D116, D128, D154 and D157): a call that is added here without a decision changes this
        // number.
        assert_eq!(UNSAFE_CALLS.len(), 24);
        let unix = the_unix_file();
        let calls: String = UNSAFE_CALLS.iter().map(|call| block(call)).collect();
        let approved = format!("{calls}{THE_READ}{THE_CREATE}");
        assert!(
            unsafe_code_problems([
                (UNSAFE_FILE, approved.as_str()),
                (UNSAFE_FILE_UNIX, unix.as_str())
            ])
            .is_empty()
        );

        // One of them is missing.
        let mut all_but_one: String = UNSAFE_CALLS[1..].iter().map(|call| block(call)).collect();
        all_but_one.push_str(THE_READ);
        all_but_one.push_str(THE_CREATE);
        let problems = unsafe_code_problems([
            (UNSAFE_FILE, all_but_one.as_str()),
            (UNSAFE_FILE_UNIX, unix.as_str()),
        ]);
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert!(problems[0].contains("GetVolumeInformationByHandleW is approved and is not called"));

        // Another function, a second use, another kind of `unsafe`, and a block that does more.
        for (addition, expected) in [
            (
                "fn g() { unsafe { CreateFileW(name) }; }\n",
                "must consist of one of the approved calls",
            ),
            (
                "fn g() { unsafe { GetProcessTimes(a, b) }; }\n",
                "GetProcessTimes is called in 2 places",
            ),
            ("unsafe impl Send for Handle {}\n", "something other than a block"),
            (
                "unsafe extern \"system\" { fn Sleep(ms: u32); }\n",
                "something other than a block",
            ),
        ] {
            let text = format!("{approved}{addition}");
            let problems =
                unsafe_code_problems([(UNSAFE_FILE, text.as_str()), (UNSAFE_FILE_UNIX, unix.as_str())]);
            assert!(
                problems.iter().any(|problem| problem.contains(expected)),
                "{addition}: {problems:?}"
            );
        }
        for (argument, found) in [
            ("file.as_raw_handle()", "`(`"),
            ("*pointer", "`*`"),
            ("{ let x = 1; x }", "`{`"),
        ] {
            let text = approved.replacen("handle,", &format!("{argument},"), 1);
            let problems =
                unsafe_code_problems([(UNSAFE_FILE, text.as_str()), (UNSAFE_FILE_UNIX, unix.as_str())]);
            assert!(
                problems.iter().any(|problem| problem.contains(found)),
                "{argument}: {problems:?}"
            );
        }
        let text = approved.replacen(")\n    };", ");\n        other()\n    };", 1);
        let problems =
            unsafe_code_problems([(UNSAFE_FILE, text.as_str()), (UNSAFE_FILE_UNIX, unix.as_str())]);
        assert!(
            problems[0].contains("holds more than that one call"),
            "{problems:?}"
        );
    }

    #[test]
    fn the_one_file_reads_what_windows_hands_out_in_one_place_and_in_one_form() {
        let calls: String = UNSAFE_CALLS
            .iter()
            .map(|call| format!("fn f() {{ unsafe {{ {call}(handle, &raw mut output) }}; }}\n"))
            .collect();
        let with = |read: &str| format!("{calls}{read}{THE_CREATE}");
        let unix = the_unix_file();
        let problems_of =
            |text: &str| unsafe_code_problems([(UNSAFE_FILE, text), (UNSAFE_FILE_UNIX, unix.as_str())]);

        // The form, as the formatter writes it on one line and over several.
        assert!(problems_of(&with(THE_READ)).is_empty());
        let over_several_lines = "fn read() {\n    let bytes = unsafe {\n        std::slice::from_raw_parts_mut(\n            address,\n            length,\n        )\n    };\n}\n";
        assert_eq!(problems_of(&with(over_several_lines)), Vec::<String>::new());

        // The read is not there; it is there twice.
        let problems = problems_of(&format!("{calls}{THE_CREATE}"));
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert!(
            problems[0].contains("is approved and is not made"),
            "{problems:?}"
        );
        let problems = problems_of(&with(&format!(
            "{THE_READ}{}",
            THE_READ.replace("fn read", "fn again")
        )));
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert!(problems[0].contains("is used in 2 places"), "{problems:?}");

        // Arguments that are not two names: a field, a sum, a call, one too few, one too many,
        // a number.
        for arguments in [
            "blob.pbData, length",
            "address, length + 1",
            "address.add(1), length",
            "address",
            "address, length, more",
            "address, 32",
            "*address, length",
            "",
        ] {
            let read = THE_READ.replace("address, length", arguments);
            let problems = problems_of(&with(&read));
            assert!(
                problems
                    .iter()
                    .any(|problem| problem.contains("must be two names")),
                "{arguments}: {problems:?}"
            );
        }

        // Something behind the read inside its block.
        for (was, is) in [
            ("(address, length) }", "(address, length).to_vec() }"),
            ("(address, length) }", "(address, length); address.read() }"),
        ] {
            let problems = problems_of(&with(&THE_READ.replace(was, is)));
            assert!(
                problems
                    .iter()
                    .any(|problem| problem.contains("holds more than that one use")),
                "{is}: {problems:?}"
            );
        }

        // Every other way to read memory is none of the approved blocks: the same function by
        // another path or without its last word, another function, and a plain dereference.
        for other in [
            "core::slice::from_raw_parts_mut(address, length)",
            "slice::from_raw_parts_mut(address, length)",
            "std::slice::from_raw_parts(address, length)",
            "std::slice::from_raw_parts_mut_unchecked(address, length)",
            "std::ptr::read(address)",
            "std::ptr::copy_nonoverlapping(address, target, length)",
            "*address",
            "address.read()",
        ] {
            let read = THE_READ.replace("std::slice::from_raw_parts_mut(address, length)", other);
            let problems = problems_of(&with(&read));
            assert!(
                problems
                    .iter()
                    .any(|problem| problem.contains("it must consist of one of the approved calls")),
                "{other}: {problems:?}"
            );
            // And the read that is approved is then missing.
            assert!(
                problems
                    .iter()
                    .any(|problem| problem.contains("is approved and is not made")),
                "{other}: {problems:?}"
            );
        }
    }

    #[test]
    fn the_crate_of_the_one_file_has_the_workspaces_lints_with_unsafe_denied() {
        let workspace = "[workspace.lints.rust]\nunsafe_code = \"forbid\"\nunused_must_use = \"deny\"\n\n[workspace.lints.clippy]\nall = { level = \"warn\", priority = -1 }\ntodo = \"deny\"\n";
        let good = "[lints.rust]\n# a comment\nunsafe_code = \"deny\"\nunused_must_use = \"deny\"\n\n[lints.clippy]\nall = { level = \"warn\", priority = -1 }\ntodo = \"deny\"\n";
        assert!(own_lint_table_problems(workspace, good).is_empty());

        let cases = [
            // Inherited: then nothing could allow `unsafe`, and the file could not compile.
            (
                "[lints]\nworkspace = true\n",
                "takes its lints from the workspace",
            ),
            // `unsafe` merely warned about, or not mentioned.
            (
                "[lints.rust]\nunsafe_code = \"warn\"\nunused_must_use = \"deny\"\n\n[lints.clippy]\nall = { level = \"warn\", priority = -1 }\ntodo = \"deny\"\n",
                "sets unsafe_code = \"warn\"; it must be \"deny\"",
            ),
            (
                "[lints.rust]\nunused_must_use = \"deny\"\n\n[lints.clippy]\nall = { level = \"warn\", priority = -1 }\ntodo = \"deny\"\n",
                "lacks unsafe_code = \"deny\"",
            ),
            // A lint of the workspace left out, weakened, or one of the crate's own added.
            (
                "[lints.rust]\nunsafe_code = \"deny\"\nunused_must_use = \"deny\"\n\n[lints.clippy]\nall = { level = \"warn\", priority = -1 }\n",
                "lacks todo = \"deny\"",
            ),
            (
                "[lints.rust]\nunsafe_code = \"deny\"\nunused_must_use = \"deny\"\n\n[lints.clippy]\nall = { level = \"warn\", priority = -1 }\ntodo = \"allow\"\n",
                "sets todo = \"allow\"; it must be \"deny\"",
            ),
            (
                "[lints.rust]\nunsafe_code = \"deny\"\nunused_must_use = \"deny\"\ndead_code = \"allow\"\n\n[lints.clippy]\nall = { level = \"warn\", priority = -1 }\ntodo = \"deny\"\n",
                "sets dead_code, which the workspace does not set",
            ),
        ];
        for (manifest, expected) in cases {
            let problems = own_lint_table_problems(workspace, manifest);
            assert!(
                problems.iter().any(|problem| problem.contains(expected)),
                "{expected}: {problems:?}"
            );
        }
    }

    #[test]
    fn blanking_keeps_positions_and_line_breaks() {
        let source =
            "let a = \"x // y\"; // note\nlet b = 'c'; /* one\n two */ let c = r#\"raw \" text\"#;\n";
        let code = rust_code_only(source);
        assert_eq!(code.len(), source.len());
        assert_eq!(code.matches('\n').count(), source.matches('\n').count());
        assert!(!code.contains("note"));
        assert!(!code.contains("x // y"));
        assert!(!code.contains("two"));
        assert!(!code.contains("raw"));
        assert!(code.contains("let a ="));
        assert!(code.contains("let c ="));
    }

    #[test]
    fn lifetimes_are_not_character_literals() {
        let code = rust_code_only("fn f<'a>(x: &'a str) -> &'a str { let q = '\"'; let n = '\\n'; x }");
        assert!(code.contains("fn f<'a>(x: &'a str) -> &'a str"));
        assert!(code.ends_with("x }"));
        assert!(!code.contains('"'));
    }

    #[test]
    fn finds_platform_conditions_in_every_form() {
        assert_eq!(keys("#[cfg(windows)]\nfn f() {}"), ["windows"]);
        assert_eq!(keys("#[cfg(target_os = \"macos\")]\nfn f() {}"), ["target_os"]);
        assert_eq!(
            keys("#[cfg(all(unix, not(target_os = \"macos\")))]\nfn f() {}"),
            ["unix", "target_os"]
        );
        assert_eq!(
            keys("if cfg!(target_pointer_width = \"64\") {}"),
            ["target_pointer_width"]
        );
        assert_eq!(keys("#![cfg_attr(windows, feature(x))]"), ["windows"]);
        assert_eq!(keys("cfg_select! { unix => {} _ => {} }"), ["cfg_select!"]);
    }

    #[test]
    fn ordinary_conditions_are_not_platform_conditions() {
        assert!(keys("#[cfg(test)]\nmod tests {}").is_empty());
        assert!(keys("#[cfg(feature = \"windows\")]\nfn f() {}").is_empty());
        assert!(keys("#[cfg_attr(feature = \"ts\", derive(ts_rs::TS), ts(export))]\nstruct S;").is_empty());
        assert!(keys("#![cfg_attr(not(debug_assertions), windows_subsystem = \"windows\")]").is_empty());
        assert!(keys("// #[cfg(windows)]\nlet text = \"cfg(unix)\";").is_empty());
        assert!(keys("let windows = 1; let unix = cfg;").is_empty());
    }

    #[test]
    fn finds_relaxed_lints() {
        let lints = |source: &str| -> Vec<String> {
            relaxed_lints(&rust_code_only(source))
                .into_iter()
                .map(|(_, lint)| lint)
                .collect()
        };
        assert_eq!(
            lints("#![allow(clippy::disallowed_types)]"),
            ["clippy::disallowed_types"]
        );
        assert_eq!(
            lints("#[expect(dead_code, clippy::todo, reason = \"allow(unsafe_code)\")]\nfn f() {}"),
            ["dead_code", "clippy::todo"]
        );
        assert_eq!(lints("#[cfg_attr(test, allow(unused))]\nfn f() {}"), ["unused"]);
        assert!(lints("let value = option.expect(\"present\");").is_empty());
        assert!(lints("#[derive(Debug)]\nstruct S;\nfn allow(x: u8) {}").is_empty());
        assert!(lints("// #[allow(unsafe_code)]").is_empty());
    }

    #[test]
    fn reads_manifest_values() {
        let manifest = "[package]\nname = \"x\"\n\n[lints]\nworkspace = true\n\n[workspace.lints.rust]\nunsafe_code = \"forbid\"\n";
        assert_eq!(
            manifest_value(manifest, "lints", "workspace").as_deref(),
            Some("true")
        );
        assert_eq!(
            manifest_value(manifest, "workspace.lints.rust", "unsafe_code").as_deref(),
            Some("\"forbid\"")
        );
        assert_eq!(manifest_value(manifest, "package", "workspace"), None);
    }

    #[test]
    fn finds_network_apis_in_code_but_not_in_comments_or_text() {
        let what = |path: &str, source: &str| -> Vec<String> {
            network_use_in(path, source)
                .into_iter()
                .map(|(_, what)| what)
                .collect()
        };
        assert_eq!(
            what("a.ts", "const r = await fetch(url);"),
            ["`fetch` is a network API"]
        );
        assert_eq!(
            what("a.ts", "new WebSocket(address)"),
            ["`WebSocket` is a network API"]
        );
        assert_eq!(
            what("a.ts", "const x = `${navigator.sendBeacon(u)}`;"),
            ["`sendBeacon` is a network API"]
        );
        assert!(what("a.ts", "// fetch(url)\n/* XMLHttpRequest */ const fetched = 1;").is_empty());
        assert!(what("a.ts", "const label = \"Could not fetch the list\";").is_empty());
        assert!(what("a.ts", "const label = `fetch ${count} items`;").is_empty());
    }

    #[test]
    fn finds_remote_addresses_but_not_namespace_identifiers() {
        let what = |path: &str, source: &str| -> Vec<String> {
            network_use_in(path, source)
                .into_iter()
                .map(|(_, what)| what)
                .collect()
        };
        assert_eq!(
            what("a.ts", "const u = \"https://example.org/x\";"),
            ["remote address (`https://`)"]
        );
        assert_eq!(
            what("a.css", "a { background: url(//example.org/x.png); }"),
            ["remote address (`url(//`)"]
        );
        assert_eq!(
            what("a.html", "<img src=\"http://example.org/x.png\">"),
            ["remote address (`http://`)"]
        );
        assert!(what("a.tsx", "<svg xmlns=\"http://www.w3.org/2000/svg\" />").is_empty());
        assert!(what("a.ts", "// see https://example.org\nconst x = 1;").is_empty());
        assert!(what("a.html", "<!-- https://example.org --><p>text</p>").is_empty());
        assert!(what("a.css", "/* https://example.org */ a { color: red; }").is_empty());
    }

    #[test]
    fn a_manifest_that_asks_for_a_script_in_every_page_or_a_host_at_install_is_refused() {
        let good = r#"{ "manifest_version": 3, "permissions": ["downloads", "activeTab", "scripting"],
            "optional_permissions": ["cookies"], "optional_host_permissions": ["http://*/*", "https://*/*"] }"#;
        assert!(manifest_problems(good).is_empty());
        let bad = r#"{ "manifest_version": 3, "permissions": ["downloads", "<all_urls>", "*://*.example.org/*"],
            "optional_permissions": ["cookies", "https://example.org/*"],
            "content_scripts": [{ "matches": ["<all_urls>"], "js": ["find-media.js"] }],
            "host_permissions": ["https://*/*"], "web_accessible_resources": [] }"#;
        let problems = manifest_problems(bad);
        assert_eq!(
            problems,
            [
                "the manifest declares `content_scripts`",
                "the manifest declares `host_permissions`",
                "the manifest declares `web_accessible_resources`",
                "`permissions` names a host: `<all_urls>`",
                "`permissions` names a host: `*://*.example.org/*`",
                "`optional_permissions` names a host: `https://example.org/*`",
            ]
        );
        assert_eq!(manifest_problems("not json"), ["the manifest is not JSON"]);
    }

    #[test]
    fn code_runs_in_a_page_only_as_a_function_of_the_extension_or_a_file_of_the_package() {
        let in_the_package = |file: &str| file == "find-media.js";
        let what = |source: &str| -> (Vec<String>, usize) {
            let (problems, calls) = script_run_problems(source, &in_the_package);
            (problems.into_iter().map(|(_, what)| what).collect(), calls)
        };
        let good = r#"
            // executeScript({ code: "in a comment" })
            const results = await scripting.executeScript({ target: { tabId }, func: linksInPage, args: [true] });
            await scripting.executeScript({
              target: { tabId },
              files: ["find-media.js"],
            });
            executeScript(injection: { readonly files: readonly string[] }): Promise<unknown>;
        "#;
        assert_eq!(what(good), (vec![], 2));
        for (bad, problem) in [
            (
                r#"executeScript({ target: { tabId }, code: "alert(1)" })"#,
                "executeScript is given `code`: text made into code",
            ),
            (
                r#"executeScript({ target: { tabId }, files: ["https://evil.example/x.js"] })"#,
                "`files` of executeScript names `https://evil.example/x.js`, which is no file of the package",
            ),
            (
                r#"executeScript({ target: { tabId }, files: ["other.js"] })"#,
                "`files` of executeScript names `other.js`, which is no file of the package",
            ),
            (
                r#"executeScript({ target: { tabId }, files: [name] })"#,
                "`files` of executeScript holds `name`, which is no name written out",
            ),
            (
                r#"executeScript({ target: { tabId }, files: [] })"#,
                "`files` of executeScript names no file",
            ),
            (
                r#"executeScript({ target: { tabId }, files })"#,
                "`files` of executeScript is not a list written out",
            ),
            (
                r#"executeScript({ target: { tabId }, func: () => fetchIt(), args: [] })"#,
                "`func` of executeScript is not a function named by its name",
            ),
            (
                r#"executeScript({ target: { tabId }, func: "linksInPage" })"#,
                "`func` of executeScript is not a function named by its name",
            ),
            (
                r#"executeScript({ target: { tabId } })"#,
                "executeScript names neither `files` nor `func`",
            ),
            (
                r#"executeScript({ target: { tabId }, files: ["find-media.js"], func: linksInPage })"#,
                "executeScript names both `files` and `func`",
            ),
            (
                "executeScript(injection)",
                "executeScript is given an argument that is not written out",
            ),
        ] {
            let (problems, calls) = what(bad);
            assert_eq!(calls, 1, "{bad}");
            assert_eq!(problems, [problem], "{bad}");
        }
        assert_eq!(
            what("const module = await import(address);"),
            (vec!["`import()` loads code at run time".to_owned()], 0)
        );
        // A script registered to run in pages at rest, by any of the browsers' three ways.
        for registering in [
            "await chrome.scripting.registerContentScripts([{ id: \"x\", js: [\"find-media.js\"], matches: [\"<all_urls>\"] }]);",
            "chrome.scripting.updateContentScripts(scripts)",
            "browser.userScripts.register(scripts)",
        ] {
            let (problems, calls) = what(registering);
            assert_eq!(calls, 0, "{registering}");
            assert_eq!(problems.len(), 1, "{registering}: {problems:?}");
            assert!(
                problems[0].ends_with("would register a script to run in pages at rest"),
                "{registering}: {problems:?}"
            );
        }
        assert!(
            what("const label = \"registerContentScripts is refused\";")
                .0
                .is_empty()
        );
        assert_eq!(
            what("import { a } from \"./a\";\nimport type { B } from \"./b\";"),
            (vec![], 0)
        );
    }

    #[test]
    fn a_page_of_the_extension_loads_from_the_package_alone() {
        let what = |source: &str| -> Vec<String> {
            page_problems(source).into_iter().map(|(_, what)| what).collect()
        };
        assert!(what(r#"<link rel="stylesheet" href="./src/popup.css" /><script type="module" src="./src/popup.ts"></script>"#).is_empty());
        assert!(what(r#"<!-- <script src="https://cdn.example/x.js"></script> --><p>text</p>"#).is_empty());
        assert_eq!(
            what(r#"<script src="https://cdn.example/x.js"></script>"#),
            ["`https://cdn.example/x.js` is loaded from outside the package"]
        );
        assert_eq!(
            what(r#"<script src="//cdn.example/x.js"></script>"#),
            ["`//cdn.example/x.js` is loaded from outside the package"]
        );
        assert_eq!(
            what(r#"<link rel="stylesheet" href="HTTP://cdn.example/x.css">"#),
            ["`HTTP://cdn.example/x.css` is loaded from outside the package"]
        );
        assert_eq!(
            what("<p>a</p><script>alert(1)</script>"),
            ["a script is written into the page"]
        );
        assert_eq!(
            what("<SCRIPT TYPE=\"module\">x()</SCRIPT>"),
            ["a script is written into the page"]
        );
    }

    #[test]
    fn a_file_of_the_package_stands_alone() {
        let what = |source: &str| -> Vec<String> {
            package_file_problems(source)
                .into_iter()
                .map(|(_, what)| what)
                .collect()
        };
        assert!(what("// import nothing\n(() => { const urls = []; return { urls }; })();").is_empty());
        assert!(what("const label = \"export of the page\";").is_empty());
        assert_eq!(
            what("import { x } from \"./x.js\";\nexport const y = 1;\nconst z = require(\"z\");"),
            [
                "`import` reaches beyond the file, which stands alone",
                "`export` reaches beyond the file, which stands alone",
                "`require` reaches beyond the file, which stands alone",
            ]
        );
    }

    #[test]
    fn counts_the_codename_only_as_a_word() {
        assert_eq!(
            count_codename("dlm @dlm/desktop DLM_DIAGNOSTICS dlm.sqlite3 dev.dlm.placeholder"),
            5
        );
        assert_eq!(count_codename("handlment dlmx xdlm"), 0);
    }
}
