//! A reader of the zip assets of the tools (docs/phase-8-plan.md, Decision D, point 3, and
//! section 4.4): the smallest reader that unpacks a release's zip under limits, written here
//! instead of taking a library that reads every form of the format. It reads the end record
//! and the central directory, keeps the entries the pin names and no other, and holds to what
//! the plan asks:
//!
//! - a cap on the number of entries, read from the end record before the directory is;
//! - no entry with a path that leaves the folder: no `..`, no root, no drive, no backslash, no
//!   control character; no link (an entry whose Unix mode says it is one, or whose Windows
//!   attributes say it is a reparse point);
//! - stored and deflated entries alone; an encrypted entry, a ZIP64 archive and an archive of
//!   many disks are refused;
//! - a cap on the bytes unpacked across every kept entry together, held by a bounded reader
//!   over the unpacked stream (one byte more than what is left of the cap, so that an entry
//!   that would pass it is seen) and not by the sizes the headers claim;
//! - the CRC-32 of every kept entry checked against the directory's.
//!
//! Each kept entry is written under its last component, into the folder given.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use flate2::read::DeflateDecoder;

/// The CRC-32 of the format (the one of ISO 3309 and PKZIP), from a table of sixteen slices,
/// as the engine's own digests are made.
static CRC_32: crc::Crc<u32, crc::Table<16>> = crc::Crc::<u32, crc::Table<16>>::new(&crc::CRC_32_ISO_HDLC);

/// The limits an archive is read under.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// The most entries the archive may list.
    pub entries: usize,
    /// The most bytes unpacked across every kept entry together.
    pub bytes: u64,
}

/// Why an archive was not unpacked.
#[derive(Debug, thiserror::Error)]
pub enum ZipError {
    #[error("the file is not a zip archive")]
    NotAnArchive,
    #[error("the archive is of a form that is not read: {0}")]
    Unsupported(&'static str),
    #[error("the archive lists {listed} entries, more than the {most} allowed")]
    TooManyEntries { listed: usize, most: usize },
    #[error("the archive would unpack to more than {most} bytes")]
    TooLarge { most: u64 },
    #[error("an entry has a name that is not taken: {0}")]
    BadName(String),
    #[error("an entry is a link, which is not taken: {0}")]
    Link(String),
    #[error("the entry {0} is not in the archive")]
    Missing(String),
    #[error("the archive holds more than one entry named {0}")]
    Ambiguous(String),
    #[error("the entry {0} is not as the archive says: its checksum or its size differs")]
    Corrupt(String),
    #[error("the archive could not be read: {0}")]
    Io(#[from] io::Error),
}

/// One entry, as the central directory lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub method: u16,
    pub compressed: u64,
    pub uncompressed: u64,
    pub crc32: u32,
    pub is_link: bool,
    pub is_folder: bool,
    local_header: u64,
}

/// What was kept of an archive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Kept {
    /// The entry's name in the archive.
    pub name: String,
    /// Where it was written.
    pub path: PathBuf,
    pub bytes: u64,
}

const END_RECORD_SIGNATURE: u32 = 0x0605_4b50;
const CENTRAL_HEADER_SIGNATURE: u32 = 0x0201_4b50;
const LOCAL_HEADER_SIGNATURE: u32 = 0x0403_4b50;
const END_RECORD_LEAST: usize = 22;
const LONGEST_COMMENT: usize = 65_535;
const METHOD_STORED: u16 = 0;
const METHOD_DEFLATED: u16 = 8;
const FLAG_ENCRYPTED: u16 = 0x0001;
const FLAG_STRONG_ENCRYPTION: u16 = 0x0040;
const LONGEST_NAME: usize = 512;
/// The most bytes a central directory may take: enough for the most entries allowed with
/// names of the longest length and some extra fields, and no more.
const LONGEST_DIRECTORY: u64 = 64 * 1024 * 1024;

/// Lists the entries of the archive at `path`, under the entry cap of `limits`.
///
/// # Errors
///
/// [`ZipError`].
pub fn entries(path: &Path, limits: Limits) -> Result<Vec<Entry>, ZipError> {
    let mut file = File::open(path)?;
    read_directory(&mut file, limits)
}

/// Unpacks the entries of the archive at `path` named by `keep` (each by its last component,
/// which is the name it is written under in `into`), under `limits`. Every name of `keep` must
/// be in the archive exactly once. Nothing else of the archive is written.
///
/// # Errors
///
/// [`ZipError`]; whatever was written before the error is left for the caller to remove with
/// the folder.
pub fn unpack(path: &Path, into: &Path, keep: &[&str], limits: Limits) -> Result<Vec<Kept>, ZipError> {
    for name in keep {
        if name.is_empty() || name.contains(['/', '\\']) || name.starts_with('.') {
            return Err(ZipError::BadName((*name).to_owned()));
        }
    }
    let mut file = File::open(path)?;
    let listed = read_directory(&mut file, limits)?;
    let mut chosen: Vec<&Entry> = Vec::new();
    for name in keep {
        let matching: Vec<&Entry> = listed
            .iter()
            .filter(|entry| !entry.is_folder && last_component(&entry.name) == *name)
            .collect();
        match matching.as_slice() {
            [] => return Err(ZipError::Missing((*name).to_owned())),
            [one] => chosen.push(one),
            _ => return Err(ZipError::Ambiguous((*name).to_owned())),
        }
    }
    std::fs::create_dir_all(into)?;
    let mut left = limits.bytes;
    let mut kept = Vec::new();
    for entry in chosen {
        if entry.is_link {
            return Err(ZipError::Link(entry.name.clone()));
        }
        let destination = into.join(last_component(&entry.name));
        let written = unpack_entry(&mut file, entry, &destination, left)?;
        left -= written;
        kept.push(Kept {
            name: entry.name.clone(),
            path: destination,
            bytes: written,
        });
    }
    Ok(kept)
}

fn last_component(name: &str) -> &str {
    name.rsplit('/').next().unwrap_or(name)
}

/// Reads the end record and the central directory.
fn read_directory(file: &mut File, limits: Limits) -> Result<Vec<Entry>, ZipError> {
    let length = file.seek(SeekFrom::End(0))?;
    let least = u64::try_from(END_RECORD_LEAST).unwrap_or(u64::MAX);
    if length < least {
        return Err(ZipError::NotAnArchive);
    }
    // The end record is the last record of the file, before a comment of up to 64 KiB. The
    // tail that could hold it is read whole and searched backwards for its signature.
    let tail_length = length.min(u64::try_from(END_RECORD_LEAST + LONGEST_COMMENT).unwrap_or(u64::MAX));
    file.seek(SeekFrom::Start(length - tail_length))?;
    let mut tail = vec![0u8; usize::try_from(tail_length).unwrap_or(usize::MAX)];
    file.read_exact(&mut tail)?;
    let record_at = (0..=tail.len() - END_RECORD_LEAST)
        .rev()
        .find(|&at| read_u32(&tail, at) == END_RECORD_SIGNATURE)
        .ok_or(ZipError::NotAnArchive)?;
    let record = &tail[record_at..];
    let this_disk = read_u16(record, 4);
    let directory_disk = read_u16(record, 6);
    let entries_on_this_disk = read_u16(record, 8);
    let entries_in_all = read_u16(record, 10);
    let directory_size = u64::from(read_u32(record, 12));
    let directory_offset = u64::from(read_u32(record, 16));
    if this_disk != 0 || directory_disk != 0 || entries_on_this_disk != entries_in_all {
        return Err(ZipError::Unsupported("an archive of many disks"));
    }
    if entries_in_all == u16::MAX
        || directory_size == u64::from(u32::MAX)
        || directory_offset == u64::from(u32::MAX)
    {
        return Err(ZipError::Unsupported("a ZIP64 archive"));
    }
    let listed = usize::from(entries_in_all);
    if listed > limits.entries {
        return Err(ZipError::TooManyEntries {
            listed,
            most: limits.entries,
        });
    }
    if directory_size > LONGEST_DIRECTORY || directory_offset.saturating_add(directory_size) > length {
        return Err(ZipError::NotAnArchive);
    }
    file.seek(SeekFrom::Start(directory_offset))?;
    let mut directory = vec![0u8; usize::try_from(directory_size).unwrap_or(usize::MAX)];
    file.read_exact(&mut directory)?;
    let mut entries = Vec::with_capacity(listed);
    let mut at = 0usize;
    for _ in 0..listed {
        if at + 46 > directory.len() || read_u32(&directory, at) != CENTRAL_HEADER_SIGNATURE {
            return Err(ZipError::NotAnArchive);
        }
        let made_by = read_u16(&directory, at + 4);
        let flags = read_u16(&directory, at + 8);
        let method = read_u16(&directory, at + 10);
        let crc32 = read_u32(&directory, at + 16);
        let compressed = read_u32(&directory, at + 20);
        let uncompressed = read_u32(&directory, at + 24);
        let name_length = usize::from(read_u16(&directory, at + 28));
        let extra_length = usize::from(read_u16(&directory, at + 30));
        let comment_length = usize::from(read_u16(&directory, at + 32));
        let disk = read_u16(&directory, at + 34);
        let external = read_u32(&directory, at + 38);
        let local_header = read_u32(&directory, at + 42);
        let name_at = at + 46;
        let next = name_at + name_length + extra_length + comment_length;
        if next > directory.len() {
            return Err(ZipError::NotAnArchive);
        }
        let name = std::str::from_utf8(&directory[name_at..name_at + name_length])
            .map_err(|_| {
                ZipError::BadName(
                    String::from_utf8_lossy(&directory[name_at..name_at + name_length]).into_owned(),
                )
            })?
            .to_owned();
        check_name(&name)?;
        if flags & (FLAG_ENCRYPTED | FLAG_STRONG_ENCRYPTION) != 0 {
            return Err(ZipError::Unsupported("an encrypted entry"));
        }
        if disk != 0 {
            return Err(ZipError::Unsupported("an archive of many disks"));
        }
        if compressed == u32::MAX || uncompressed == u32::MAX || local_header == u32::MAX {
            return Err(ZipError::Unsupported("a ZIP64 entry"));
        }
        let is_folder = name.ends_with('/');
        if !is_folder && method != METHOD_STORED && method != METHOD_DEFLATED {
            return Err(ZipError::Unsupported(
                "an entry that is neither stored nor deflated",
            ));
        }
        // The high byte of "made by" names the system: 3 is Unix, whose mode is in the high
        // half of the external attributes, where 0xA000 is a symbolic link. On any system the
        // low byte may carry the Windows attributes, where 0x400 is a reparse point.
        let unix_mode = if made_by >> 8 == 3 {
            (external >> 16) & 0xF000
        } else {
            0
        };
        let is_link = unix_mode == 0xA000 || external & 0x400 != 0;
        entries.push(Entry {
            name,
            method,
            compressed: u64::from(compressed),
            uncompressed: u64::from(uncompressed),
            crc32,
            is_link,
            is_folder,
            local_header: u64::from(local_header),
        });
        at = next;
    }
    Ok(entries)
}

/// A name that stays in the folder it is unpacked into: components of plain text, with `/`
/// between them, none of them `.` or `..` or empty, no drive, no backslash, no control
/// character, and not too long.
fn check_name(name: &str) -> Result<(), ZipError> {
    let refused = || ZipError::BadName(name.to_owned());
    if name.is_empty() || name.len() > LONGEST_NAME {
        return Err(refused());
    }
    if name.starts_with('/') || name.contains('\\') || name.chars().any(char::is_control) {
        return Err(refused());
    }
    if name.as_bytes().get(1) == Some(&b':') {
        return Err(refused());
    }
    let body = name.strip_suffix('/').unwrap_or(name);
    for component in body.split('/') {
        if component.is_empty() || component == "." || component == ".." {
            return Err(refused());
        }
        if component.ends_with(['.', ' ']) {
            return Err(refused());
        }
    }
    Ok(())
}

/// Writes one entry to `destination`, unpacked under `left` bytes: how many were written.
fn unpack_entry(file: &mut File, entry: &Entry, destination: &Path, left: u64) -> Result<u64, ZipError> {
    file.seek(SeekFrom::Start(entry.local_header))?;
    let mut header = [0u8; 30];
    file.read_exact(&mut header)?;
    if read_u32(&header, 0) != LOCAL_HEADER_SIGNATURE {
        return Err(ZipError::NotAnArchive);
    }
    // The local header's own name and extra field lengths say where the data begins; they may
    // differ from the directory's.
    let name_length = u64::from(read_u16(&header, 26));
    let extra_length = u64::from(read_u16(&header, 28));
    file.seek(SeekFrom::Current(
        i64::try_from(name_length + extra_length).map_err(|_| ZipError::NotAnArchive)?,
    ))?;
    let raw = Read::by_ref(file).take(entry.compressed);
    let unpacked: Box<dyn Read + '_> = match entry.method {
        METHOD_STORED => Box::new(raw),
        METHOD_DEFLATED => Box::new(DeflateDecoder::new(raw)),
        _ => {
            return Err(ZipError::Unsupported(
                "an entry that is neither stored nor deflated",
            ));
        }
    };
    // One byte more than what is left: an entry that would pass the cap is seen as such,
    // whatever its header claims.
    let mut bounded = unpacked.take(left.saturating_add(1));
    let mut digest = CRC_32.digest();
    let mut output = File::create(destination)?;
    let mut written: u64 = 0;
    let mut piece = vec![0u8; 64 * 1024];
    loop {
        let read = bounded.read(&mut piece).map_err(|error| {
            if error.kind() == io::ErrorKind::InvalidData {
                ZipError::Corrupt(entry.name.clone())
            } else {
                ZipError::Io(error)
            }
        })?;
        if read == 0 {
            break;
        }
        written += u64::try_from(read).unwrap_or(u64::MAX);
        if written > left {
            drop(output);
            let _ = std::fs::remove_file(destination);
            return Err(ZipError::TooLarge { most: left });
        }
        digest.update(&piece[..read]);
        output.write_all(&piece[..read])?;
    }
    output.flush()?;
    drop(output);
    if written != entry.uncompressed || digest.finalize() != entry.crc32 {
        let _ = std::fs::remove_file(destination);
        return Err(ZipError::Corrupt(entry.name.clone()));
    }
    Ok(written)
}

fn read_u16(bytes: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([bytes[at], bytes[at + 1]])
}

fn read_u32(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use flate2::Compression;
    use flate2::write::DeflateEncoder;

    /// An entry to write into a test archive.
    pub(crate) struct TestEntry {
        pub name: String,
        pub data: Vec<u8>,
        pub deflate: bool,
        pub flags: u16,
        pub made_by: u16,
        pub external: u32,
        /// A CRC other than the data's, to write a corrupt entry.
        pub crc_override: Option<u32>,
        pub uncompressed_override: Option<u32>,
    }

    impl TestEntry {
        pub(crate) fn new(name: &str, data: &[u8], deflate: bool) -> Self {
            Self {
                name: name.to_owned(),
                data: data.to_vec(),
                deflate,
                flags: 0,
                made_by: 0,
                external: 0,
                crc_override: None,
                uncompressed_override: None,
            }
        }
    }

    /// The smallest writer of the format, for the tests: local headers, data, the central
    /// directory and the end record, with `comment` after the end record.
    pub(crate) fn archive(entries: &[TestEntry], comment: &[u8]) -> Vec<u8> {
        let mut body: Vec<u8> = Vec::new();
        let mut directory: Vec<u8> = Vec::new();
        for entry in entries {
            let compressed = if entry.deflate {
                let mut encoder = DeflateEncoder::new(Vec::new(), Compression::default());
                encoder.write_all(&entry.data).unwrap();
                encoder.finish().unwrap()
            } else {
                entry.data.clone()
            };
            let crc32 = entry.crc_override.unwrap_or_else(|| CRC_32.checksum(&entry.data));
            let uncompressed = entry
                .uncompressed_override
                .unwrap_or(u32::try_from(entry.data.len()).unwrap());
            let method: u16 = if entry.deflate {
                METHOD_DEFLATED
            } else {
                METHOD_STORED
            };
            let local_at = u32::try_from(body.len()).unwrap();
            body.extend_from_slice(&LOCAL_HEADER_SIGNATURE.to_le_bytes());
            body.extend_from_slice(&20u16.to_le_bytes());
            body.extend_from_slice(&entry.flags.to_le_bytes());
            body.extend_from_slice(&method.to_le_bytes());
            body.extend_from_slice(&[0u8; 4]);
            body.extend_from_slice(&crc32.to_le_bytes());
            body.extend_from_slice(&u32::try_from(compressed.len()).unwrap().to_le_bytes());
            body.extend_from_slice(&uncompressed.to_le_bytes());
            body.extend_from_slice(&u16::try_from(entry.name.len()).unwrap().to_le_bytes());
            // An extra field of four bytes in the local header alone, so that the reader is
            // seen to take the local lengths and not the directory's.
            body.extend_from_slice(&4u16.to_le_bytes());
            body.extend_from_slice(entry.name.as_bytes());
            body.extend_from_slice(&[0xCA, 0xFE, 0, 0]);
            body.extend_from_slice(&compressed);

            directory.extend_from_slice(&CENTRAL_HEADER_SIGNATURE.to_le_bytes());
            directory.extend_from_slice(&entry.made_by.to_le_bytes());
            directory.extend_from_slice(&20u16.to_le_bytes());
            directory.extend_from_slice(&entry.flags.to_le_bytes());
            directory.extend_from_slice(&method.to_le_bytes());
            directory.extend_from_slice(&[0u8; 4]);
            directory.extend_from_slice(&crc32.to_le_bytes());
            directory.extend_from_slice(&u32::try_from(compressed.len()).unwrap().to_le_bytes());
            directory.extend_from_slice(&uncompressed.to_le_bytes());
            directory.extend_from_slice(&u16::try_from(entry.name.len()).unwrap().to_le_bytes());
            directory.extend_from_slice(&0u16.to_le_bytes());
            directory.extend_from_slice(&0u16.to_le_bytes());
            directory.extend_from_slice(&0u16.to_le_bytes());
            directory.extend_from_slice(&0u16.to_le_bytes());
            directory.extend_from_slice(&entry.external.to_le_bytes());
            directory.extend_from_slice(&local_at.to_le_bytes());
            directory.extend_from_slice(entry.name.as_bytes());
        }
        let directory_at = u32::try_from(body.len()).unwrap();
        let count = u16::try_from(entries.len()).unwrap();
        body.extend_from_slice(&directory);
        body.extend_from_slice(&END_RECORD_SIGNATURE.to_le_bytes());
        body.extend_from_slice(&0u16.to_le_bytes());
        body.extend_from_slice(&0u16.to_le_bytes());
        body.extend_from_slice(&count.to_le_bytes());
        body.extend_from_slice(&count.to_le_bytes());
        body.extend_from_slice(&u32::try_from(directory.len()).unwrap().to_le_bytes());
        body.extend_from_slice(&directory_at.to_le_bytes());
        body.extend_from_slice(&u16::try_from(comment.len()).unwrap().to_le_bytes());
        body.extend_from_slice(comment);
        body
    }

    fn write_archive(folder: &Path, name: &str, entries: &[TestEntry], comment: &[u8]) -> PathBuf {
        let path = folder.join(name);
        std::fs::write(&path, archive(entries, comment)).unwrap();
        path
    }

    const LIMITS: Limits = Limits {
        entries: 16,
        bytes: 1024 * 1024,
    };

    #[test]
    fn the_named_entries_are_unpacked_under_their_last_component_and_nothing_else_is_written() {
        let folder = test_support::scratch_dir();
        let program = vec![0x4Du8; 300_000];
        let zip = write_archive(
            folder.path(),
            "deno.zip",
            &[
                TestEntry::new("deno.exe", &program, true),
                TestEntry::new("release/bin/ffmpeg.exe", b"stored program", false),
                TestEntry::new("release/doc/README.md", b"not kept", true),
                TestEntry::new("release/doc/", b"", false),
            ],
            b"a comment",
        );
        let into = folder.path().join("2.9.10");
        let kept = unpack(&zip, &into, &["deno.exe", "ffmpeg.exe"], LIMITS).unwrap();
        assert_eq!(kept.len(), 2);
        assert_eq!(kept[0].bytes, 300_000);
        assert_eq!(kept[0].path, into.join("deno.exe"));
        assert_eq!(std::fs::read(&kept[0].path).unwrap(), program);
        assert_eq!(std::fs::read(into.join("ffmpeg.exe")).unwrap(), b"stored program");
        let written: Vec<String> = std::fs::read_dir(&into)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(written.len(), 2);
        let listed = entries(&zip, LIMITS).unwrap();
        assert_eq!(listed.len(), 4);
        assert!(listed[3].is_folder);
    }

    #[test]
    fn an_entry_that_is_not_there_or_is_there_twice_is_refused() {
        let folder = test_support::scratch_dir();
        let zip = write_archive(
            folder.path(),
            "twice.zip",
            &[
                TestEntry::new("a/deno.exe", b"one", false),
                TestEntry::new("b/deno.exe", b"two", false),
            ],
            b"",
        );
        let into = folder.path().join("out");
        assert!(matches!(
            unpack(&zip, &into, &["deno.exe"], LIMITS),
            Err(ZipError::Ambiguous(_))
        ));
        assert!(matches!(
            unpack(&zip, &into, &["node.exe"], LIMITS),
            Err(ZipError::Missing(_))
        ));
        assert!(matches!(
            unpack(&zip, &into, &["../deno.exe"], LIMITS),
            Err(ZipError::BadName(_))
        ));
    }

    #[test]
    fn the_bytes_unpacked_are_capped_across_the_entries_whatever_the_headers_claim() {
        let folder = test_support::scratch_dir();
        let mut lying = TestEntry::new("big.bin", &vec![7u8; 700], true);
        // The header claims a small entry; the stream is larger.
        lying.uncompressed_override = Some(10);
        let zip = write_archive(
            folder.path(),
            "cap.zip",
            &[TestEntry::new("first.bin", &[1u8; 400], false), lying],
            b"",
        );
        let into = folder.path().join("out");
        let limits = Limits {
            entries: 16,
            bytes: 1_000,
        };
        let refused = unpack(&zip, &into, &["first.bin", "big.bin"], limits);
        assert!(
            matches!(refused, Err(ZipError::TooLarge { most: 600 })),
            "{refused:?}"
        );
        assert!(!into.join("big.bin").exists());
        // Alone and within the cap, the lying header is caught by the size check instead.
        let alone = unpack(&zip, &into, &["big.bin"], LIMITS);
        assert!(matches!(alone, Err(ZipError::Corrupt(_))), "{alone:?}");
        assert!(!into.join("big.bin").exists());
    }

    #[test]
    fn a_wrong_checksum_is_caught_and_the_file_removed() {
        let folder = test_support::scratch_dir();
        let mut corrupt = TestEntry::new("tool.exe", b"the program", true);
        corrupt.crc_override = Some(0xDEAD_BEEF);
        let zip = write_archive(folder.path(), "crc.zip", &[corrupt], b"");
        let into = folder.path().join("out");
        assert!(matches!(
            unpack(&zip, &into, &["tool.exe"], LIMITS),
            Err(ZipError::Corrupt(_))
        ));
        assert!(!into.join("tool.exe").exists());
    }

    #[test]
    fn names_that_leave_the_folder_links_encryption_and_too_many_entries_are_refused() {
        let folder = test_support::scratch_dir();
        for bad in [
            "../x.exe",
            "/x.exe",
            "C:/x.exe",
            "a\\x.exe",
            "a/./x.exe",
            "",
            "a//x.exe",
            "x.exe\u{1}",
            "a/..",
        ] {
            let zip = write_archive(folder.path(), "bad.zip", &[TestEntry::new(bad, b"x", false)], b"");
            let listed = entries(&zip, LIMITS);
            assert!(matches!(listed, Err(ZipError::BadName(_))), "{bad:?}: {listed:?}");
        }
        let mut unix_link = TestEntry::new("deno.exe", b"/bin/true", false);
        unix_link.made_by = 3 << 8;
        unix_link.external = 0o120_777 << 16;
        let zip = write_archive(folder.path(), "link.zip", &[unix_link], b"");
        let into = folder.path().join("out");
        assert!(matches!(
            unpack(&zip, &into, &["deno.exe"], LIMITS),
            Err(ZipError::Link(_))
        ));
        let mut reparse = TestEntry::new("deno.exe", b"x", false);
        reparse.external = 0x400;
        let zip = write_archive(folder.path(), "reparse.zip", &[reparse], b"");
        assert!(matches!(
            unpack(&zip, &into, &["deno.exe"], LIMITS),
            Err(ZipError::Link(_))
        ));
        let mut encrypted = TestEntry::new("deno.exe", b"x", false);
        encrypted.flags = FLAG_ENCRYPTED;
        let zip = write_archive(folder.path(), "enc.zip", &[encrypted], b"");
        assert!(matches!(entries(&zip, LIMITS), Err(ZipError::Unsupported(_))));
        let many: Vec<TestEntry> = (0..20)
            .map(|index| TestEntry::new(&format!("f{index}.bin"), b"x", false))
            .collect();
        let zip = write_archive(folder.path(), "many.zip", &many, b"");
        assert!(matches!(
            entries(&zip, LIMITS),
            Err(ZipError::TooManyEntries { listed: 20, most: 16 })
        ));
        std::fs::write(folder.path().join("not.zip"), b"not an archive at all, just text").unwrap();
        assert!(matches!(
            entries(&folder.path().join("not.zip"), LIMITS),
            Err(ZipError::NotAnArchive)
        ));
        std::fs::write(folder.path().join("short.zip"), b"PK").unwrap();
        assert!(matches!(
            entries(&folder.path().join("short.zip"), LIMITS),
            Err(ZipError::NotAnArchive)
        ));
    }

    #[test]
    fn a_zip64_archive_is_refused_by_its_sentinels() {
        let folder = test_support::scratch_dir();
        let mut bytes = archive(&[TestEntry::new("deno.exe", b"x", false)], b"");
        // The end record is the last 22 bytes: the total entries at offset 10 made the ZIP64
        // sentinel.
        let record_at = bytes.len() - END_RECORD_LEAST;
        bytes[record_at + 10] = 0xFF;
        bytes[record_at + 11] = 0xFF;
        bytes[record_at + 8] = 0xFF;
        bytes[record_at + 9] = 0xFF;
        let path = folder.path().join("zip64.zip");
        std::fs::write(&path, bytes).unwrap();
        assert!(matches!(
            entries(&path, LIMITS),
            Err(ZipError::Unsupported("a ZIP64 archive"))
        ));
    }
}
