//! Marking a file as downloaded, so that the operating system's own protections apply to it
//! (docs/download-engine.md, section 18, step 5; Phase 11, subphase 11C, Decision G).
//!
//! On Windows the mark is a small named stream beside the file's content, `Zone.Identifier`, which
//! says which security zone the file came from. Zone 3 is "the internet": it is what makes Windows
//! warn before such a file is run, and Office open it in protected view. The engine writes the zone
//! and nothing else. The address the file came from is not recorded in the file.
//!
//! On macOS the mark is the extended attribute `com.apple.quarantine`, which Gatekeeper reads
//! before a downloaded program runs: the flags of a download not yet looked at, the time, the
//! name of this program as the agent, and no identifier of an event, since the record of events
//! is the system's own and this program does not write it. On Linux the marks are the extended
//! attributes `user.xdg.origin.url` and `user.xdg.referrer.url` (the "shared MIME-info" and
//! "xattr" conventions of freedesktop.org), which file managers show as where a file came from:
//! the address as the record keeps it, without its query, and the referrer where there was one.
//! A file system that takes no extended attributes (`ENOTSUP`) refuses the mark, and the file is
//! complete all the same: the mark is reported as not applied, with the reason.

use std::path::Path;

/// What became of the attempt to mark a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OriginMark {
    Applied,
    /// The file is in place, without the mark. The reason is for the log and the user.
    NotApplied {
        reason: String,
    },
}

/// Where a finished file came from, for the marks of Linux. Windows records the zone alone,
/// and macOS the quarantine alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Provenance<'a> {
    /// The address the file was fetched from, as the record keeps it: without its query.
    pub origin: Option<&'a str>,
    /// The referrer the request carried, as the record keeps it.
    pub referrer: Option<&'a str>,
}

/// Whether marking is built for the system this runs on. Where it is not, every attempt reports
/// [`OriginMark::NotApplied`].
pub const fn is_built() -> bool {
    cfg!(any(windows, target_os = "linux", target_os = "macos"))
}

/// What the mark of this system is, by name, for whoever reads a marked file back (the tests
/// of the engine and of the service, which may not name a system themselves): where it is
/// kept and what it holds, as the words of this module say.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SystemMark {
    /// Windows: the stream `:Zone.Identifier` beside the file's content, holding the zone and
    /// nothing of the source.
    Zone {
        /// Appended to the file's own name, the stream is read as a file.
        stream_suffix: &'static str,
        /// What the stream holds.
        content: &'static [u8],
    },
    /// Linux: the extended attributes of the origin and of the referrer.
    Attributes {
        origin: &'static str,
        referrer: &'static str,
    },
    /// macOS: the quarantine attribute, holding the flags, the time and the agent.
    Quarantine {
        attribute: &'static str,
        flags: &'static str,
        agent: &'static str,
    },
    /// A system the mark is not built for.
    None,
}

/// The mark of the system this runs on ([`SystemMark`]).
pub const fn system_mark() -> SystemMark {
    if cfg!(windows) {
        SystemMark::Zone {
            stream_suffix: STREAM_SUFFIX,
            content: ZONE_INTERNET,
        }
    } else if cfg!(target_os = "linux") {
        SystemMark::Attributes {
            origin: ORIGIN_ATTRIBUTE,
            referrer: REFERRER_ATTRIBUTE,
        }
    } else if cfg!(target_os = "macos") {
        SystemMark::Quarantine {
            attribute: QUARANTINE_ATTRIBUTE,
            flags: QUARANTINE_FLAGS,
            agent: AGENT,
        }
    } else {
        SystemMark::None
    }
}

/// Marks the file at `path` as downloaded from the internet, from `provenance` where the
/// system's mark names it.
pub fn mark_as_downloaded(path: &Path, provenance: Provenance<'_>) -> OriginMark {
    mark(path, provenance)
}

/// The extended attribute `name` of the file at `path`, as the system keeps it: `None` where
/// the file has none of that name. For the tests of the crates above this one alone (the
/// feature `testing`), which read back the marks of Linux and macOS: the product writes its
/// marks and reads none. On Windows a file carries its mark in a stream, which a test reads as
/// a file, and every reading here is an error.
///
/// # Errors
///
/// What the system says: a file system without extended attributes among it.
#[cfg(all(feature = "testing", unix))]
pub fn extended_attribute(path: &Path, name: &str) -> std::io::Result<Option<Vec<u8>>> {
    xattr::get(path, name)
}

/// Windows keeps no extended attributes of this kind: every reading is an error.
///
/// # Errors
///
/// Always.
#[cfg(all(feature = "testing", not(unix)))]
pub fn extended_attribute(_path: &Path, _name: &str) -> std::io::Result<Option<Vec<u8>>> {
    Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "this system keeps no extended attributes",
    ))
}

/// The content of the mark: the zone, and nothing that says where the file came from.
const ZONE_INTERNET: &[u8] = b"[ZoneTransfer]\r\nZoneId=3\r\n";

/// The name of the stream, appended to the file's own name.
const STREAM_SUFFIX: &str = ":Zone.Identifier";

#[cfg(windows)]
fn mark(path: &Path, _provenance: Provenance<'_>) -> OriginMark {
    let mut stream = path.as_os_str().to_owned();
    stream.push(STREAM_SUFFIX);
    match std::fs::write(&stream, ZONE_INTERNET) {
        Ok(()) => OriginMark::Applied,
        // FAT, exFAT and some network shares have no named streams.
        Err(error) => OriginMark::NotApplied {
            reason: format!("the filesystem did not take the mark: {error}"),
        },
    }
}

/// The attributes of Linux: the origin and the referrer, each where the record has it.
const ORIGIN_ATTRIBUTE: &str = "user.xdg.origin.url";
const REFERRER_ATTRIBUTE: &str = "user.xdg.referrer.url";

/// The attribute of macOS, and its flags: `0081`, a download that the system has not yet
/// looked at, which is what Safari writes for one, with the time the mark was written as the
/// seconds since 1970 in hexadecimal, the agent, and no event identifier.
const QUARANTINE_ATTRIBUTE: &str = "com.apple.quarantine";
const QUARANTINE_FLAGS: &str = "0081";
const AGENT: &str = "Packetloom";

/// The value of the quarantine attribute, written `now` seconds after 1970.
#[cfg(any(target_os = "macos", test))]
fn quarantine_value(now: u64) -> String {
    format!("{QUARANTINE_FLAGS};{now:x};{AGENT};")
}

#[cfg(target_os = "linux")]
fn mark(path: &Path, provenance: Provenance<'_>) -> OriginMark {
    let Some(origin) = provenance.origin.filter(|origin| !origin.is_empty()) else {
        return OriginMark::NotApplied {
            reason: "the record holds no address to mark the file with".to_owned(),
        };
    };
    if let Err(error) = crate::unix::set_extended_attribute(path, ORIGIN_ATTRIBUTE, origin.as_bytes()) {
        return not_applied(&error);
    }
    if let Some(referrer) = provenance.referrer.filter(|referrer| !referrer.is_empty())
        && let Err(error) = crate::unix::set_extended_attribute(path, REFERRER_ATTRIBUTE, referrer.as_bytes())
    {
        return not_applied(&error);
    }
    OriginMark::Applied
}

#[cfg(target_os = "macos")]
fn mark(path: &Path, _provenance: Provenance<'_>) -> OriginMark {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|since| since.as_secs())
        .unwrap_or(0);
    match crate::unix::set_extended_attribute(path, QUARANTINE_ATTRIBUTE, quarantine_value(now).as_bytes()) {
        Ok(()) => OriginMark::Applied,
        Err(error) => not_applied(&error),
    }
}

/// Why an attribute was not written, as the user reads it: a file system without extended
/// attributes is the usual reason, and is told apart from the rest.
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn not_applied(error: &std::io::Error) -> OriginMark {
    let reason =
        if error.raw_os_error() == Some(libc::ENOTSUP) || error.raw_os_error() == Some(libc::EOPNOTSUPP) {
            "the file system takes no extended attributes, which the mark is".to_owned()
        } else {
            format!("the file system did not take the mark: {error}")
        };
    OriginMark::NotApplied { reason }
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
fn mark(_path: &Path, _provenance: Provenance<'_>) -> OriginMark {
    OriginMark::NotApplied {
        reason: "marking downloaded files is not built for this system".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A provenance of the tests.
    const FROM: Provenance<'static> = Provenance {
        origin: Some("https://files.example/setup.exe"),
        referrer: Some("https://files.example/downloads"),
    };

    #[test]
    fn the_mark_names_the_zone_and_nothing_else() {
        assert_eq!(ZONE_INTERNET, b"[ZoneTransfer]\r\nZoneId=3\r\n");
        let text = String::from_utf8_lossy(ZONE_INTERNET);
        assert!(!text.contains("Url") && !text.contains("http"), "{text}");
        assert_eq!(STREAM_SUFFIX, ":Zone.Identifier");
    }

    #[test]
    fn the_quarantine_value_holds_the_flags_the_time_and_the_agent_and_no_event() {
        assert_eq!(quarantine_value(0x5f0a_2d2b), "0081;5f0a2d2b;Packetloom;");
        assert_eq!(quarantine_value(0), "0081;0;Packetloom;");
        assert_eq!(QUARANTINE_ATTRIBUTE, "com.apple.quarantine");
        assert_eq!(ORIGIN_ATTRIBUTE, "user.xdg.origin.url");
        assert_eq!(REFERRER_ATTRIBUTE, "user.xdg.referrer.url");
    }

    #[cfg(windows)]
    #[test]
    fn a_marked_file_carries_exactly_the_zone_and_keeps_its_content() {
        let folder = test_support::scratch_dir();
        let path = folder.path().join("setup.exe");
        std::fs::write(&path, b"content").unwrap();

        assert_eq!(mark_as_downloaded(&path, FROM), OriginMark::Applied);

        let mut stream = path.as_os_str().to_owned();
        stream.push(":Zone.Identifier");
        assert_eq!(std::fs::read(&stream).unwrap(), b"[ZoneTransfer]\r\nZoneId=3\r\n");
        assert_eq!(std::fs::read(&path).unwrap(), b"content");
        // The stream is not a second file: the folder holds one entry.
        assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 1);

        // Marking again changes nothing.
        assert_eq!(mark_as_downloaded(&path, FROM), OriginMark::Applied);
        assert_eq!(std::fs::read(&stream).unwrap(), b"[ZoneTransfer]\r\nZoneId=3\r\n");
    }

    #[cfg(windows)]
    #[test]
    fn a_file_that_cannot_take_the_mark_is_reported_and_not_an_error() {
        let folder = test_support::scratch_dir();
        // No volume without named streams is available here; a file that does not exist stands in
        // for one, because the write fails in the same way: there is nothing to attach the stream to.
        let outcome = mark_as_downloaded(&folder.path().join("missing").join("file.bin"), FROM);
        assert!(
            matches!(&outcome, OriginMark::NotApplied { reason } if reason.contains("did not take the mark")),
            "{outcome:?}"
        );
    }

    /// Linux and macOS: a file of the test's folder takes the mark where the file system takes
    /// extended attributes (the runner's does), and keeps its content; a file that is not there
    /// is reported and no error.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn a_marked_file_takes_the_attributes_and_keeps_its_content() {
        let folder = test_support::scratch_dir();
        let path = folder.path().join("setup.bin");
        std::fs::write(&path, b"content").unwrap();

        let outcome = mark_as_downloaded(&path, FROM);
        if let OriginMark::NotApplied { reason } = &outcome {
            assert!(
                reason.contains("takes no extended attributes"),
                "a file system of the test machine refused the mark for another reason: {reason}"
            );
            eprintln!("the file system of this test takes no extended attributes: {reason}");
            return;
        }
        assert_eq!(std::fs::read(&path).unwrap(), b"content");
        // Marking again changes nothing.
        assert_eq!(mark_as_downloaded(&path, FROM), OriginMark::Applied);

        let missing = mark_as_downloaded(&folder.path().join("missing").join("file.bin"), FROM);
        assert!(
            matches!(&missing, OriginMark::NotApplied { reason } if reason.contains("did not take the mark")),
            "{missing:?}"
        );
    }

    /// Linux: a record without an address has nothing to mark the file with.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_file_without_an_origin_on_record_is_not_marked_and_says_so() {
        let folder = test_support::scratch_dir();
        let path = folder.path().join("file.bin");
        std::fs::write(&path, b"content").unwrap();
        let outcome = mark_as_downloaded(&path, Provenance::default());
        assert!(
            matches!(&outcome, OriginMark::NotApplied { reason } if reason.contains("no address")),
            "{outcome:?}"
        );
    }
}
