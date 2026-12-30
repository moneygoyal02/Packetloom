//! The name a download is saved under (docs/download-engine.md, section 4.3; docs/security.md,
//! section 5).
//!
//! A name can come from the user, from the server's `Content-Disposition`, or from the address. The
//! last two are text from a stranger. Whatever the source, the name passes through [`sanitise`],
//! which leaves a single path component that is valid on every supported system: the same rules on
//! all of them, so that a name accepted on Linux is also valid on Windows. A server can therefore
//! propose a name, but never a folder.

use unicode_normalization::UnicodeNormalization;

/// The longest file name, in bytes, that every supported filesystem accepts.
pub const MAX_NAME_BYTES: usize = 255;

/// The name of a download about which nothing else is known.
const FALLBACK_NAME: &str = "download";

/// Characters that are not allowed in a file name on at least one supported system.
const INVALID_CHARACTERS: [char; 9] = ['<', '>', ':', '"', '/', '\\', '|', '?', '*'];

/// An extension longer than this is not treated as one when a name is shortened.
const LONGEST_EXTENSION: usize = 32;

/// Everything a file name can be made from, in the order of preference.
#[derive(Debug, Clone, Copy, Default)]
pub struct NameSources<'source> {
    /// The name the user typed.
    pub chosen: Option<&'source str>,
    /// The name the server proposed in `Content-Disposition`.
    pub proposed: Option<&'source str>,
    /// The last segment of the path of the final address, with its percent-encoding undone.
    pub url_segment: Option<&'source [u8]>,
    /// The media type of the response, for the extension of a nameless download.
    pub media_type: Option<&'source str>,
}

/// Chooses the file name of a download: the first source that yields a usable name, sanitised.
/// The result is always a single valid path component.
pub fn choose_file_name(sources: &NameSources<'_>) -> String {
    let from_url = sources.url_segment.map(text_of);
    [sources.chosen, sources.proposed, from_url.as_deref()]
        .into_iter()
        .flatten()
        .find_map(sanitise)
        .unwrap_or_else(|| match sources.media_type.and_then(extension_for) {
            Some(extension) => format!("{FALLBACK_NAME}.{extension}"),
            None => FALLBACK_NAME.to_owned(),
        })
}

/// Bytes as text: UTF-8 when they are valid UTF-8, otherwise one character per byte.
pub(crate) fn text_of(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(text) => text.to_owned(),
        Err(_) => bytes.iter().map(|byte| char::from(*byte)).collect(),
    }
}

/// Turns any text into a file name that is safe to create, or `None` if nothing usable remains.
///
/// The steps are those of docs/security.md, section 5, in that order.
pub fn sanitise(name: &str) -> Option<String> {
    // 1. The last path component only, without a drive prefix.
    let component = name.rsplit(['/', '\\']).find(|part| !part.is_empty())?;
    let component = without_drive_prefix(component);
    // 2. No control characters, and none of the characters that reverse the direction of text,
    //    which are used to make `gpj.exe` look like `exe.jpg`.
    // 3. One way of writing each accented letter.
    let cleaned: String = component
        .chars()
        .filter(|character| !character.is_control() && !is_direction_control(*character))
        .nfc()
        .collect();
    // 4. Characters that some system does not allow.
    let replaced: String = cleaned
        .chars()
        .map(|character| {
            if INVALID_CHARACTERS.contains(&character) {
                '_'
            } else {
                character
            }
        })
        .collect();
    // 5. Windows drops trailing dots and spaces, so a name must not rely on them. Leading spaces
    //    only hide a name in a listing.
    let trimmed = replaced.trim_end_matches(['.', ' ']).trim_start_matches(' ');
    if trimmed.is_empty() {
        return None;
    }
    let renamed = if is_reserved_device_name(trimmed) {
        format!("_{trimmed}")
    } else {
        trimmed.to_owned()
    };
    // 6. Short enough for every filesystem, keeping the extension.
    let limited = limited_to(&renamed, MAX_NAME_BYTES);
    let limited = limited.trim_end_matches(['.', ' ']);
    (!limited.is_empty()).then(|| limited.to_owned())
}

/// `C:name` without its `C:`.
fn without_drive_prefix(component: &str) -> &str {
    let mut characters = component.chars();
    match (characters.next(), characters.next()) {
        (Some(letter), Some(':')) if letter.is_ascii_alphabetic() => characters.as_str(),
        _ => component,
    }
}

/// The Unicode characters that control the direction of text.
const fn is_direction_control(character: char) -> bool {
    matches!(
        character,
        '\u{061C}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}'
    )
}

/// Names that Windows reserves for devices, whatever follows the first dot: `NUL`, `nul.txt`,
/// `COM1.tar.gz`.
fn is_reserved_device_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name).trim_end_matches(' ');
    let upper = stem.to_uppercase();
    if matches!(
        upper.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) {
        return true;
    }
    let mut characters = upper.chars();
    let prefix: String = characters.by_ref().take(3).collect();
    let (Some(digit), None) = (characters.next(), characters.next()) else {
        return false;
    };
    (prefix == "COM" || prefix == "LPT") && (digit.is_ascii_digit() || matches!(digit, '¹' | '²' | '³'))
}

/// `name` cut down to `limit` bytes without splitting a character. The extension is kept when the
/// name has one of ordinary length, and with it the `.tar` of a name like `backup.tar.gz`.
fn limited_to(name: &str, limit: usize) -> String {
    if name.len() <= limit {
        return name.to_owned();
    }
    let (stem, extension) = name.split_at(extension_start(name));
    let room = limit.saturating_sub(extension.len());
    let mut end = room.min(stem.len());
    while end > 0 && !stem.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}{extension}", &stem[..end])
}

/// The usual file extension of a media type, for a download that has no name at all.
pub fn extension_for(media_type: &str) -> Option<&'static str> {
    Some(match media_type.trim().to_ascii_lowercase().as_str() {
        "application/pdf" => "pdf",
        "application/zip" | "application/x-zip-compressed" => "zip",
        "application/x-7z-compressed" => "7z",
        "application/vnd.rar" | "application/x-rar-compressed" => "rar",
        "application/gzip" | "application/x-gzip" => "gz",
        "application/x-tar" => "tar",
        "application/x-bzip2" => "bz2",
        "application/x-xz" => "xz",
        "application/zstd" => "zst",
        "application/json" => "json",
        "application/xml" | "text/xml" => "xml",
        "application/x-iso9660-image" => "iso",
        "application/x-msdownload" | "application/vnd.microsoft.portable-executable" => "exe",
        "application/x-msi" => "msi",
        "application/vnd.android.package-archive" => "apk",
        "application/x-apple-diskimage" => "dmg",
        "application/vnd.debian.binary-package" => "deb",
        "application/x-rpm" => "rpm",
        "application/epub+zip" => "epub",
        "application/msword" => "doc",
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document" => "docx",
        "application/vnd.ms-excel" => "xls",
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet" => "xlsx",
        "application/vnd.ms-powerpoint" => "ppt",
        "application/vnd.openxmlformats-officedocument.presentationml.presentation" => "pptx",
        "text/plain" => "txt",
        "text/html" => "html",
        "text/css" => "css",
        "text/csv" => "csv",
        "text/javascript" | "application/javascript" => "js",
        "image/jpeg" => "jpg",
        "image/png" => "png",
        "image/gif" => "gif",
        "image/webp" => "webp",
        "image/svg+xml" => "svg",
        "image/bmp" => "bmp",
        "image/tiff" => "tif",
        "audio/mpeg" => "mp3",
        "audio/mp4" => "m4a",
        "audio/aac" => "aac",
        "audio/ogg" => "ogg",
        "audio/opus" => "opus",
        "audio/flac" | "audio/x-flac" => "flac",
        "audio/wav" | "audio/x-wav" => "wav",
        "video/mp4" => "mp4",
        "video/webm" => "webm",
        "video/x-matroska" => "mkv",
        "video/quicktime" => "mov",
        "video/x-msvideo" => "avi",
        "video/mpeg" => "mpg",
        _ => return None,
    })
}

/// File types that run when they are opened: programs, scripts, installers and shortcuts. The
/// one list of the engine for it; [`runs_when_opened`] and [`hides_an_executable`] read it.
///
/// It is a list of endings and judges a file by its name, never by what the file holds. It was
/// gone through in step 8 of Phase 5B, before the desktop program opened a file by it
/// (docs/roadmap.md, D93), against the kinds of file that Windows and the browsers treat with
/// care for the same reason, and compared line by line with their published lists in Phase 11,
/// subphase 11F (Decision M of the phase; `docs/reports/data/phase-11/endings-compared.md`,
/// D169), after which the owner had the fifty-one kinds added that the rule below covers and
/// the list lacked. What is in it starts a program, is run by a program the system or the user
/// has installed for it, installs something, or sends whoever opens it somewhere else. A
/// document that can hold macros is not in it (the Access and Visio families among them,
/// which the published lists carry and the owner left out by this rule), nor an archive or the
/// image of a disk: opening one of those shows what it holds and runs nothing by itself.
const RUNS_WHEN_OPENED: &[&str] = &[
    // Programs of Windows, and what it runs as one.
    "exe",
    "scr",
    "com",
    "pif",
    "cpl",
    "msc",
    "gadget",
    // Scripts Windows runs with what it brings along.
    "bat",
    "cmd",
    "ps1",
    "psm1",
    "psd1",
    "msh",
    "vb",
    "vbs",
    "vbe",
    "vba",
    "js",
    "jse",
    "ws",
    "wsf",
    "wsh",
    "wsc",
    "sct",
    "hta",
    // Installers, packages and what sets a system up.
    "msi",
    "msp",
    "msu",
    "appx",
    "appxbundle",
    "msix",
    "msixbundle",
    "appinstaller",
    "application",
    "appref-ms",
    "xbap",
    "reg",
    "inf",
    "diagcab",
    "settingcontent-ms",
    // Shortcuts and links: they send whoever opens them to a program or to an address.
    "lnk",
    "url",
    "website",
    "scf",
    "search-ms",
    "searchconnector-ms",
    "library-ms",
    // What a program that is installed runs: add-ins, help files with scripts, and scripts of
    // interpreters a user may have.
    "xll",
    "chm",
    "jar",
    "jnlp",
    "py",
    "pyw",
    "pyz",
    "rb",
    "pl",
    "ahk",
    // macOS.
    "app",
    "command",
    "terminal",
    "pkg",
    "mpkg",
    "webloc",
    "inetloc",
    // Linux, and the shells of both.
    "desktop",
    "appimage",
    "run",
    "deb",
    "rpm",
    "sh",
    "bash",
    "zsh",
    "csh",
    "ksh",
    // What the comparison with the published lists added (Phase 11, subphase 11F; Decision M
    // of the phase, the owner's word of 2026-12-30, D169: `docs/reports/data/phase-11/
    // endings-compared.md`): the kinds those lists carry that the rule above covers, and the
    // list lacked. Of Windows: help with macros of its own, the shell's scrap objects, compiled
    // scripts and programs of old tools, settings that are applied when opened, the transform
    // of an installer, a macro project, certificates (opening one starts the system's import),
    // a licence, a content package, the first names of PowerShell and its other files,
    // installers of AIR and of the firmware, and packages that install after a prompt.
    "hlp",
    "shb",
    "shs",
    "pcd",
    "prg",
    "fxp",
    "ins",
    "isp",
    "mst",
    "ops",
    "vsmacros",
    "cer",
    "crt",
    "der",
    "xrm-ms",
    "appcontent-ms",
    "msh1",
    "msh2",
    "mshxml",
    "msh1xml",
    "msh2xml",
    "ps1xml",
    "ps2",
    "ps2xml",
    "psc1",
    "psc2",
    "air",
    "efi",
    "crx",
    "oxt",
    "apk",
    // Of macOS: the other location files beside `webloc` and `inetloc`, AppleScript and
    // Automator, and profiles, which are installed when opened.
    "fileloc",
    "ftploc",
    "afploc",
    "atloc",
    "scpt",
    "scptd",
    "applescript",
    "workflow",
    "wflow",
    "action",
    "caction",
    "mobileconfig",
    "configprofile",
    // Of Linux and the interpreters: a zipped Python application for a window, another shell,
    // and the packages of distributions and of portable programs beside `deb`, `rpm` and `run`.
    "pyzw",
    "tcsh",
    "pet",
    "pup",
    "slp",
    "paf",
    "u3p",
];

/// File types a user expects to be harmless to open.
const LOOKS_HARMLESS: &[&str] = &[
    "pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "txt", "rtf", "csv", "htm", "html", "jpg", "jpeg",
    "png", "gif", "bmp", "mp3", "mp4", "avi", "mkv", "mov", "wav", "zip", "rar", "7z",
];

/// Whether opening a file of this name runs it, or runs what it holds: its ending is one of
/// the list, in either case. A name without an ending does not. Whoever opens a file for the
/// user asks before it opens one of these (docs/security.md, section 10).
pub fn runs_when_opened(name: &str) -> bool {
    // A system that passes over dots and spaces at the end of a name opens `setup.exe.` as
    // `setup.exe`. No name the engine gives a file ends that way; a name is judged as if one did.
    let name = name.trim_end_matches(['.', ' ']);
    name.rsplit_once('.')
        .is_some_and(|(_, ending)| RUNS_WHEN_OPENED.contains(&ending.trim().to_ascii_lowercase().as_str()))
}

/// Whether a name ends in two extensions of which the last one runs and the one before it looks
/// harmless: `report.pdf.exe`. The interface warns about such a file before it is opened.
pub fn hides_an_executable(name: &str) -> bool {
    let mut parts = name.rsplit('.');
    let (Some(last), Some(before), Some(_stem)) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    let last = last.trim().to_ascii_lowercase();
    let before = before.trim().to_ascii_lowercase();
    RUNS_WHEN_OPENED.contains(&last.as_str()) && LOOKS_HARMLESS.contains(&before.as_str())
}

/// The name with a number before its extension, for a download that must not replace a file of
/// the same name: `report (1).pdf`, `backup (2).tar.gz`.
pub fn numbered(name: &str, number: u32) -> String {
    let split = extension_start(name);
    let (stem, extension) = name.split_at(split);
    let suffix = format!(" ({number})");
    // The stem gives way if the result would be too long.
    let stem = limited_to(
        stem,
        MAX_NAME_BYTES.saturating_sub(extension.len() + suffix.len()),
    );
    // A stem that ends in a dot or a space would read oddly before the number. One that consists
    // of nothing else is kept as it is.
    let tidy = stem.trim_end_matches(['.', ' ']);
    let stem = if tidy.is_empty() { stem.as_str() } else { tidy };
    format!("{stem}{suffix}{extension}")
}

/// Where the extension of `name` starts: at its last dot, or at the dot before `tar` in a name like
/// `backup.tar.gz`. The length of the name when it has no extension.
fn extension_start(name: &str) -> usize {
    let Some(last_dot) = name.rfind('.').filter(|dot| *dot > 0) else {
        return name.len();
    };
    if name.len() - last_dot > LONGEST_EXTENSION {
        return name.len();
    }
    let before = &name[..last_dot];
    match before.rfind('.') {
        Some(dot) if dot > 0 && before[dot + 1..].eq_ignore_ascii_case("tar") => dot,
        _ => last_dot,
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn clean(name: &str) -> Option<String> {
        sanitise(name)
    }

    #[test]
    fn an_ordinary_name_is_left_alone() {
        for name in [
            "report.pdf",
            "Annual Report 2026 (final).pdf",
            "archive.tar.gz",
            ".htaccess",
            "no-extension",
            "ünïcödé-名前.txt",
            "a",
            "file.with.many.dots.txt",
            "100% done & more.txt",
        ] {
            assert_eq!(clean(name).as_deref(), Some(name), "{name}");
        }
    }

    #[test]
    fn only_the_last_path_component_is_kept() {
        let expected = [
            ("../../etc/passwd", "passwd"),
            (r"..\..\Windows\System32\evil.dll", "evil.dll"),
            (r"C:\Users\someone\file.txt", "file.txt"),
            ("/absolute/path/file.txt", "file.txt"),
            (r"\\server\share\file.txt", "file.txt"),
            ("folder/sub/", "sub"),
            (r"mixed/separators\file.txt", "file.txt"),
            ("C:file.txt", "file.txt"),
            ("d:setup.exe", "setup.exe"),
            ("./file.txt", "file.txt"),
            ("a/./b/../c.txt", "c.txt"),
        ];
        for (name, expected) in expected {
            assert_eq!(clean(name).as_deref(), Some(expected), "{name}");
        }
    }

    #[test]
    fn names_that_point_nowhere_are_refused() {
        for name in [
            "", ".", "..", "...", "/", "//", r"\", "../..", " ", "   ", ". . .", "\u{202E}", "\u{0}", "C:",
        ] {
            assert_eq!(clean(name), None, "{name:?}");
        }
    }

    #[test]
    fn control_characters_and_direction_marks_are_removed() {
        assert_eq!(clean("line\nbreak\ttab.txt").as_deref(), Some("linebreaktab.txt"));
        assert_eq!(clean("nul\u{0}byte.txt").as_deref(), Some("nulbyte.txt"));
        assert_eq!(clean("bell\u{7}\u{7F}\u{85}.txt").as_deref(), Some("bell.txt"));
        // "photo" followed by a right-to-left override, so that "gpj.exe" is displayed as "exe.jpg".
        assert_eq!(clean("photo\u{202E}gpj.exe").as_deref(), Some("photogpj.exe"));
        assert_eq!(
            clean("a\u{200E}b\u{200F}c\u{2066}d\u{2069}e\u{061C}f.txt").as_deref(),
            Some("abcdef.txt")
        );
    }

    #[test]
    fn accented_letters_are_written_one_way() {
        // "e" followed by a combining acute accent becomes the single letter.
        assert_eq!(clean("cafe\u{301}.txt").as_deref(), Some("caf\u{e9}.txt"));
        assert_eq!(clean("caf\u{e9}.txt").as_deref(), Some("caf\u{e9}.txt"));
    }

    #[test]
    fn characters_that_some_system_forbids_are_replaced() {
        assert_eq!(
            clean("a<b>c:d\"e|f?g*h.txt").as_deref(),
            Some("a_b_c_d_e_f_g_h.txt")
        );
        assert_eq!(clean("what?.txt").as_deref(), Some("what_.txt"));
        assert_eq!(clean("12:30 meeting.txt").as_deref(), Some("12_30 meeting.txt"));
        assert_eq!(clean("???").as_deref(), Some("___"));
    }

    #[test]
    fn trailing_dots_and_spaces_and_leading_spaces_are_dropped() {
        assert_eq!(clean("name.").as_deref(), Some("name"));
        assert_eq!(clean("name...").as_deref(), Some("name"));
        assert_eq!(clean("name.txt   ").as_deref(), Some("name.txt"));
        assert_eq!(clean("name . . ").as_deref(), Some("name"));
        assert_eq!(clean("   name.txt").as_deref(), Some("name.txt"));
    }

    #[test]
    fn device_names_of_windows_are_renamed() {
        for name in [
            "CON",
            "con",
            "PRN",
            "AUX",
            "NUL",
            "nul.txt",
            "NUL.tar.gz",
            "COM1",
            "com9.log",
            "LPT1",
            "lpt0",
            "COM0",
            "CONIN$",
            "conout$",
            "COM¹",
            "NUL .txt",
            "aux.",
        ] {
            let cleaned = clean(name).unwrap();
            assert!(cleaned.starts_with('_'), "{name} became {cleaned}");
            assert!(!is_reserved_device_name(&cleaned), "{cleaned}");
        }
        // Names that only contain one are fine.
        for name in [
            "CONSOLE.txt",
            "nullable.rs",
            "COM10",
            "LPT",
            "COMA",
            "icon",
            "my.NUL",
        ] {
            assert_eq!(clean(name).as_deref(), Some(name), "{name}");
        }
    }

    #[test]
    fn a_long_name_is_shortened_and_keeps_its_extension() {
        let long = format!("{}.pdf", "a".repeat(400));
        let cleaned = clean(&long).unwrap();
        assert_eq!(cleaned.len(), 255);
        assert!(cleaned.ends_with(".pdf"));

        // Characters of several bytes are not split.
        let wide = format!("{}.txt", "名".repeat(200));
        let cleaned = clean(&wide).unwrap();
        assert!(cleaned.len() <= 255 && cleaned.len() > 250, "{}", cleaned.len());
        assert!(cleaned.ends_with(".txt"));
        assert!(
            cleaned
                .chars()
                .all(|character| character == '名' || ".txt".contains(character))
        );

        // The extension of a compressed archive has two parts, and both are kept.
        let archive = format!("{}.tar.gz", "c".repeat(400));
        let cleaned = clean(&archive).unwrap();
        assert_eq!(cleaned.len(), 255);
        assert!(cleaned.ends_with("c.tar.gz"), "{cleaned}");

        // Without an extension, or with something too long to be one, the end is simply cut.
        assert_eq!(clean(&"b".repeat(300)).unwrap().len(), 255);
        let odd = format!("x.{}", "y".repeat(300));
        assert_eq!(clean(&odd).unwrap().len(), 255);
    }

    #[test]
    fn the_first_usable_source_names_the_file() {
        let all = NameSources {
            chosen: Some("mine.bin"),
            proposed: Some("servers.bin"),
            url_segment: Some(b"from-url.bin"),
            media_type: Some("application/pdf"),
        };
        assert_eq!(choose_file_name(&all), "mine.bin");
        assert_eq!(
            choose_file_name(&NameSources { chosen: None, ..all }),
            "servers.bin"
        );
        assert_eq!(
            choose_file_name(&NameSources {
                chosen: None,
                proposed: None,
                ..all
            }),
            "from-url.bin"
        );
        assert_eq!(
            choose_file_name(&NameSources {
                media_type: Some("application/pdf"),
                ..NameSources::default()
            }),
            "download.pdf"
        );
        assert_eq!(choose_file_name(&NameSources::default()), "download");
        assert_eq!(
            choose_file_name(&NameSources {
                media_type: Some("application/octet-stream"),
                ..NameSources::default()
            }),
            "download"
        );
    }

    #[test]
    fn a_source_that_yields_nothing_is_passed_over() {
        let sources = NameSources {
            chosen: Some("   "),
            proposed: Some("../.."),
            url_segment: Some(b"real.iso"),
            media_type: None,
        };
        assert_eq!(choose_file_name(&sources), "real.iso");
    }

    #[test]
    fn a_name_from_a_server_never_leaves_the_folder() {
        for proposed in [
            "../../../Windows/System32/drivers/etc/hosts",
            r"..\..\..\autoexec.bat",
            "/etc/cron.d/job",
            r"C:\Windows\win.ini",
            r"\\attacker\share\payload.exe",
        ] {
            let name = choose_file_name(&NameSources {
                proposed: Some(proposed),
                ..NameSources::default()
            });
            assert!(!name.contains(['/', '\\', ':']), "{proposed} became {name}");
            assert!(name != "." && name != "..", "{proposed} became {name}");
            let joined = std::path::Path::new("destination").join(&name);
            assert_eq!(
                joined.parent(),
                Some(std::path::Path::new("destination")),
                "{name}"
            );
        }
    }

    #[test]
    fn a_url_segment_that_is_not_utf8_is_still_a_name() {
        let sources = NameSources {
            url_segment: Some(b"caf\xE9.txt"),
            ..NameSources::default()
        };
        assert_eq!(choose_file_name(&sources), "caf\u{e9}.txt");
    }

    #[test]
    fn recognises_an_executable_behind_a_harmless_extension() {
        for name in [
            "report.pdf.exe",
            "photo.jpg.scr",
            "invoice.DOCX.Bat",
            "song.mp3.js",
            "x.zip.lnk",
        ] {
            assert!(hides_an_executable(name), "{name}");
        }
        for name in [
            "setup.exe",
            "report.pdf",
            "archive.tar.gz",
            "script.min.js",
            "pdf.exe",
            "notes.exe.txt",
            "plain",
        ] {
            assert!(!hides_an_executable(name), "{name}");
        }
    }

    #[test]
    fn a_file_that_runs_when_it_is_opened_is_known_by_its_ending() {
        for name in [
            "setup.exe",
            "SETUP.EXE",
            "install.msi",
            "run.bat",
            "script.ps1",
            "shortcut.lnk",
            "tool.jar",
            "start.sh",
            "Program.app",
            "launcher.desktop",
            "report.pdf.exe",
            "archive.tar.cmd",
            // An ending by itself is an ending, and what stands behind the name on a system
            // that passes over it does not hide one.
            ".exe",
            "setup.exe.",
            "setup.exe ",
            "setup.exe. .",
            "example.appx",
            "example.MSIXBundle",
            "example.py",
            "example.URL",
            "setup. exe",
            // Kinds that have been used to run something on whoever opened them, and that no
            // program shows as what they are.
            "update.msu",
            "printer.SettingContent-ms",
            "fix.diagcab",
            "tool.appref-ms",
            "files.searchConnector-ms",
            "viewer.jnlp",
            "macro.vb",
            "task.ws",
            "keys.ahk",
            // And those of the other two systems.
            "Installer.pkg",
            "Suite.mpkg",
            "profile.terminal",
            "page.webloc",
            "share.inetloc",
            "Viewer.AppImage",
            "driver.run",
            "tool.deb",
            "tool.rpm",
            "start.bash",
            "start.zsh",
            // And of the comparison with the published lists (Phase 11, subphase 11F, D169):
            // one of each kind that was added.
            "manual.hlp",
            "object.shs",
            "root.cer",
            "licence.xrm-ms",
            "profile.psc1",
            "setup.air",
            "boot.efi",
            "extension.crx",
            "app.apk",
            "site.fileloc",
            "script.scpt",
            "flow.workflow",
            "settings.mobileconfig",
            "app.pyzw",
            "start.tcsh",
            "package.pet",
        ] {
            assert!(runs_when_opened(name), "{name:?}");
        }
        for name in [
            "report.pdf",
            "film.mkv",
            "archive.tar.gz",
            "ubuntu.iso",
            // A document that can hold macros, an archive and the image of a disk run nothing
            // by being opened.
            "sheet.xlsm",
            "letter.docm",
            "backup.zip",
            "disk.vhdx",
            "disk.dmg",
            // The documents with macros the published lists carry, and the libraries, the
            // data and the images of disks they carry: left out by the rule (D169).
            "data.mdb",
            "data.accdb",
            "drawing.vsdm",
            "library.dll",
            "settings.ini",
            "page.mhtml",
            "image.sparseimage",
            "notes.exe.txt",
            "exe",
            "plain",
            "",
            ".",
            "setup.exe.part",
            "setup.exe_",
            "setup.exé",
        ] {
            assert!(!runs_when_opened(name), "{name:?}");
        }
        // Every name that hides a program is one that runs; the other way round it is not so.
        for name in [
            "report.pdf.exe",
            "photo.jpg.scr",
            "x.zip.lnk",
            "x.pdf.URL",
            "x.txt.pyw",
            "x.pdf.diagcab",
            "x.jpg.webloc",
        ] {
            assert!(hides_an_executable(name) && runs_when_opened(name), "{name}");
        }
        assert!(runs_when_opened("setup.exe") && !hides_an_executable("setup.exe"));
    }

    #[test]
    fn the_list_of_what_runs_names_each_ending_once_and_as_it_is_compared() {
        // A name is compared in lower case, so an ending that is written otherwise in the list
        // would never be found; and none is taken for harmless at the same time.
        let mut seen = std::collections::BTreeSet::new();
        for ending in RUNS_WHEN_OPENED {
            assert_eq!(ending.to_ascii_lowercase(), *ending, "{ending}");
            assert!(!ending.is_empty() && !ending.contains(['.', ' ']), "{ending:?}");
            assert!(seen.insert(*ending), "{ending} stands in the list twice");
            assert!(!LOOKS_HARMLESS.contains(ending), "{ending}");
        }
        // The documents say how many there are (docs/security.md, section 10): an ending that
        // is added or taken away changes this number, and that text with it. Seventy-four
        // from step 8 of Phase 5B, and fifty-one more from the comparison of Phase 11,
        // subphase 11F (D169).
        assert_eq!(seen.len(), 125);
    }

    #[test]
    fn a_number_goes_before_the_extension() {
        assert_eq!(numbered("report.pdf", 1), "report (1).pdf");
        assert_eq!(numbered("report.pdf", 12), "report (12).pdf");
        assert_eq!(numbered("backup.tar.gz", 2), "backup (2).tar.gz");
        assert_eq!(numbered("BACKUP.TAR.XZ", 2), "BACKUP (2).TAR.XZ");
        assert_eq!(numbered("no-extension", 3), "no-extension (3)");
        assert_eq!(numbered(".htaccess", 1), ".htaccess (1)");
        assert_eq!(numbered("a.b.c", 1), "a.b (1).c");

        // The result stays within the limit, and stays a valid name.
        let long = format!("{}.pdf", "a".repeat(251));
        let result = numbered(&long, 100);
        assert_eq!(result.len(), 255);
        assert!(result.ends_with(" (100).pdf"));
        assert_eq!(sanitise(&result).as_deref(), Some(result.as_str()));
    }

    #[test]
    fn media_types_map_to_their_usual_extensions() {
        assert_eq!(extension_for("application/pdf"), Some("pdf"));
        assert_eq!(extension_for(" Image/JPEG "), Some("jpg"));
        assert_eq!(extension_for("video/x-matroska"), Some("mkv"));
        assert_eq!(extension_for("application/octet-stream"), None);
        assert_eq!(extension_for("made/up"), None);
        assert_eq!(extension_for(""), None);
    }

    proptest! {
        #[test]
        fn a_sanitised_name_is_one_valid_component_on_every_system(name in any::<String>()) {
            if let Some(cleaned) = sanitise(&name) {
                prop_assert!(!cleaned.is_empty());
                prop_assert!(cleaned.len() <= MAX_NAME_BYTES);
                prop_assert!(!cleaned.chars().any(|character| INVALID_CHARACTERS.contains(&character)));
                prop_assert!(!cleaned.chars().any(|character| character.is_control() || is_direction_control(character)));
                prop_assert!(!cleaned.ends_with(['.', ' ']) && !cleaned.starts_with(' '));
                prop_assert!(cleaned != "." && cleaned != "..");
                prop_assert!(!is_reserved_device_name(&cleaned));
                // Joined to a folder it stays directly inside that folder.
                let joined = std::path::Path::new("destination").join(&cleaned);
                prop_assert_eq!(joined.parent(), Some(std::path::Path::new("destination")));
                prop_assert_eq!(joined.file_name().and_then(|name| name.to_str()), Some(cleaned.as_str()));
            }
        }

        #[test]
        fn sanitising_a_sanitised_name_changes_nothing(name in any::<String>()) {
            if let Some(cleaned) = sanitise(&name) {
                prop_assert_eq!(sanitise(&cleaned), Some(cleaned));
            }
        }

        #[test]
        fn names_built_from_the_dangerous_pieces_come_out_safe(
            pieces in proptest::collection::vec(
                prop_oneof![
                    Just("..".to_owned()),
                    Just("/".to_owned()),
                    Just("\\".to_owned()),
                    Just(":".to_owned()),
                    Just("NUL".to_owned()),
                    Just("COM1".to_owned()),
                    Just(".".to_owned()),
                    Just(" ".to_owned()),
                    Just("\u{202E}".to_owned()),
                    Just("\u{0}".to_owned()),
                    Just("e\u{301}".to_owned()),
                    "[a-zA-Z0-9]{1,8}",
                ],
                0..12,
            )
        ) {
            let name = pieces.concat();
            let chosen = choose_file_name(&NameSources { proposed: Some(&name), ..NameSources::default() });
            prop_assert_eq!(sanitise(&chosen), Some(chosen.clone()));
            let joined = std::path::Path::new("destination").join(&chosen);
            prop_assert_eq!(joined.parent(), Some(std::path::Path::new("destination")));
        }

        #[test]
        fn a_numbered_name_is_still_a_valid_name(name in any::<String>(), number in 1_u32..5_000) {
            if let Some(cleaned) = sanitise(&name) {
                let result = numbered(&cleaned, number);
                prop_assert!(result.len() <= MAX_NAME_BYTES);
                prop_assert_eq!(sanitise(&result), Some(result.clone()));
            }
        }
    }
}
