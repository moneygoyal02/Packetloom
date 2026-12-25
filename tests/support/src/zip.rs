//! The smallest writer of a zip archive, for the tests that serve a release asset that is a
//! zip (Phase 9, subphase 9A: the FFmpeg asset, the two programs and the libraries beside
//! them): every entry stored, none deflated, with its CRC-32 and its sizes in its local header
//! and in the central directory, and the end record last. What the product's reader
//! (`media-manager`, `tools/zip.rs`) reads of a real asset, it reads of this.

/// An entry: its name in the archive, with the folders above it in the name, and its bytes.
pub struct Entry<'a> {
    pub name: &'a str,
    pub data: &'a [u8],
}

/// The archive of `entries`, each stored as it is.
pub fn stored_archive(entries: &[Entry<'_>]) -> Vec<u8> {
    let mut body: Vec<u8> = Vec::new();
    let mut directory: Vec<u8> = Vec::new();
    for entry in entries {
        let crc = crc32(entry.data);
        let size = u32::try_from(entry.data.len()).expect("an entry under 4 GiB");
        let name_length = u16::try_from(entry.name.len()).expect("a name under 64 KiB");
        let local_at = u32::try_from(body.len()).expect("an archive under 4 GiB");
        // The local header: signature, version needed, flags, method (stored), time and date,
        // CRC, compressed and uncompressed sizes, the lengths of the name and the extra field.
        body.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        body.extend_from_slice(&20u16.to_le_bytes());
        body.extend_from_slice(&0u16.to_le_bytes());
        body.extend_from_slice(&0u16.to_le_bytes());
        body.extend_from_slice(&[0u8; 4]);
        body.extend_from_slice(&crc.to_le_bytes());
        body.extend_from_slice(&size.to_le_bytes());
        body.extend_from_slice(&size.to_le_bytes());
        body.extend_from_slice(&name_length.to_le_bytes());
        body.extend_from_slice(&0u16.to_le_bytes());
        body.extend_from_slice(entry.name.as_bytes());
        body.extend_from_slice(entry.data);
        // The central directory's record of it.
        directory.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        directory.extend_from_slice(&0u16.to_le_bytes());
        directory.extend_from_slice(&20u16.to_le_bytes());
        directory.extend_from_slice(&0u16.to_le_bytes());
        directory.extend_from_slice(&0u16.to_le_bytes());
        directory.extend_from_slice(&[0u8; 4]);
        directory.extend_from_slice(&crc.to_le_bytes());
        directory.extend_from_slice(&size.to_le_bytes());
        directory.extend_from_slice(&size.to_le_bytes());
        directory.extend_from_slice(&name_length.to_le_bytes());
        directory.extend_from_slice(&0u16.to_le_bytes());
        directory.extend_from_slice(&0u16.to_le_bytes());
        directory.extend_from_slice(&0u16.to_le_bytes());
        directory.extend_from_slice(&0u16.to_le_bytes());
        directory.extend_from_slice(&0u32.to_le_bytes());
        directory.extend_from_slice(&local_at.to_le_bytes());
        directory.extend_from_slice(entry.name.as_bytes());
    }
    let directory_at = u32::try_from(body.len()).expect("an archive under 4 GiB");
    let count = u16::try_from(entries.len()).expect("fewer than 65,536 entries");
    body.extend_from_slice(&directory);
    body.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    body.extend_from_slice(&0u16.to_le_bytes());
    body.extend_from_slice(&0u16.to_le_bytes());
    body.extend_from_slice(&count.to_le_bytes());
    body.extend_from_slice(&count.to_le_bytes());
    body.extend_from_slice(
        &u32::try_from(directory.len())
            .expect("a directory under 4 GiB")
            .to_le_bytes(),
    );
    body.extend_from_slice(&directory_at.to_le_bytes());
    body.extend_from_slice(&0u16.to_le_bytes());
    body
}

/// CRC-32 as the zip format has it (IEEE 802.3, reflected, the polynomial `0xEDB88320`), a
/// bit at a time: slow and short, which is what a test wants.
pub fn crc32(bytes: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for byte in bytes {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            let low = crc & 1;
            crc >>= 1;
            if low == 1 {
                crc ^= 0xEDB8_8320;
            }
        }
    }
    !crc
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_crc_is_the_one_the_format_names() {
        // The check value of the CRC-32 of the format: "123456789" is 0xCBF43926.
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(crc32(b""), 0);
    }

    #[test]
    fn an_archive_has_its_end_record_last_and_its_entries_whole() {
        let archive = stored_archive(&[
            Entry {
                name: "a/b.txt",
                data: b"hello",
            },
            Entry {
                name: "c.bin",
                data: &[0u8; 1000],
            },
        ]);
        assert!(archive.starts_with(&0x0403_4b50u32.to_le_bytes()));
        let end = archive.len() - 22;
        assert_eq!(&archive[end..end + 4], &0x0605_4b50u32.to_le_bytes());
        assert_eq!(&archive[end + 10..end + 12], &2u16.to_le_bytes());
        assert!(archive.windows(5).any(|window| window == b"hello"));
    }
}
