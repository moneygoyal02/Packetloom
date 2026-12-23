//! The thumbnail of an item (docs/phase-8-plan.md, section 4.7; docs/architecture.md, section
//! 10.5): the smallest of the source's pictures of at least [`LEAST_PIXELS`] on a side, `https`
//! alone, fetched through the engine's network code at most [`MOST_BYTES`] long on the first
//! ask and no sooner, sniffed as a JPEG, a PNG or a WebP before it counts, and kept in a cache
//! under the data folder (`thumbnails/<SHA-256 of the address>`) that drops its oldest files
//! beyond [`CACHE_BYTES`]. Nothing is fetched with a session.

use std::io;
use std::path::{Path, PathBuf};

use ipc_protocol::ThumbnailKind;
use sha2::{Digest, Sha256};

use crate::tools::{FetchError, Fetcher};

/// A thumbnail smaller than this on both sides is passed over.
pub const LEAST_PIXELS: u64 = 160;
/// The most bytes of a thumbnail; one more ends the fetch.
pub const MOST_BYTES: u64 = 512 * 1024;
/// The size the cache is held to: a hundred million bytes, the oldest files dropped first.
pub const CACHE_BYTES: u64 = 100_000_000;

/// One picture the source names, with the size it states of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub url: String,
    pub width: Option<u64>,
    pub height: Option<u64>,
}

/// Chooses the thumbnail: of the candidates that are `https` and at least [`LEAST_PIXELS`] on
/// a side, the one with the fewest pixels (the first of equals); where none is, `fallback` (the
/// source's own choice, whose size it does not state) if that is `https`.
pub fn choose(candidates: &[Candidate], fallback: Option<&str>) -> Option<String> {
    let chosen = candidates
        .iter()
        .filter(|candidate| is_secure(&candidate.url))
        .filter_map(|candidate| {
            let width = candidate.width.unwrap_or(0);
            let height = candidate.height.unwrap_or(0);
            if width < LEAST_PIXELS && height < LEAST_PIXELS {
                return None;
            }
            // A side the source does not state counts as the other, so that one known side
            // decides.
            let pixels = width.max(1).saturating_mul(height.max(1));
            Some((pixels, &candidate.url))
        })
        .min_by_key(|(pixels, _)| *pixels)
        .map(|(_, url)| url.clone());
    chosen.or_else(|| fallback.filter(|url| is_secure(url)).map(str::to_owned))
}

fn is_secure(url: &str) -> bool {
    url.len() >= 9 && url.as_bytes()[..8].eq_ignore_ascii_case(b"https://")
}

/// What a picture is, by its first bytes: the signatures of JPEG, PNG and WebP.
pub fn sniff(bytes: &[u8]) -> Option<ThumbnailKind> {
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return Some(ThumbnailKind::Jpeg);
    }
    if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        return Some(ThumbnailKind::Png);
    }
    if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Some(ThumbnailKind::Webp);
    }
    None
}

/// Standard base64 with padding (RFC 4648, section 4), for the bytes `media.thumbnail` answers.
pub fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut text = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for group in bytes.chunks(3) {
        let first = group[0];
        let second = group.get(1).copied().unwrap_or(0);
        let third = group.get(2).copied().unwrap_or(0);
        let sextets = [
            first >> 2,
            (first & 0b0000_0011) << 4 | second >> 4,
            (second & 0b0000_1111) << 2 | third >> 6,
            third & 0b0011_1111,
        ];
        for (position, sextet) in sextets.into_iter().enumerate() {
            // A group of one byte fills two characters, a group of two fills three.
            if position <= group.len() {
                text.push(char::from(ALPHABET[usize::from(sextet)]));
            } else {
                text.push('=');
            }
        }
    }
    text
}

/// Why a thumbnail was not had.
#[derive(Debug, thiserror::Error)]
pub enum ThumbnailError {
    #[error("the thumbnail's address is not https")]
    NotSecure,
    #[error(transparent)]
    Fetch(FetchError),
    #[error("what arrived is not a JPEG, a PNG or a WebP")]
    NotAPicture,
    #[error("the cache could not be written: {0}")]
    Io(#[from] io::Error),
}

/// The cache of thumbnails: a folder of files named by the SHA-256 of their address.
#[derive(Debug, Clone)]
pub struct Cache {
    folder: PathBuf,
    cap: u64,
}

impl Cache {
    /// The cache in `folder`, held to [`CACHE_BYTES`].
    pub fn new(folder: PathBuf) -> Self {
        Self {
            folder,
            cap: CACHE_BYTES,
        }
    }

    /// The cache held to `cap` bytes instead, for a test.
    #[must_use]
    pub fn held_to(mut self, cap: u64) -> Self {
        self.cap = cap;
        self
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// Where the thumbnail at `address` is kept, whether or not it has been fetched.
    pub fn path_for(&self, address: &str) -> PathBuf {
        self.folder.join(digest_of(address))
    }

    /// The thumbnail at `address`, where the cache holds it as a picture.
    pub fn read(&self, address: &str) -> Option<(ThumbnailKind, Vec<u8>)> {
        let bytes = std::fs::read(self.path_for(address)).ok()?;
        let kind = sniff(&bytes)?;
        Some((kind, bytes))
    }

    /// The thumbnail at `address`: from the cache where it holds it, otherwise fetched through
    /// `fetcher`, sniffed, and kept.
    ///
    /// # Errors
    ///
    /// [`ThumbnailError`].
    pub async fn get(
        &self,
        fetcher: &dyn Fetcher,
        address: &str,
    ) -> Result<(ThumbnailKind, Vec<u8>), ThumbnailError> {
        if !is_secure(address) {
            return Err(ThumbnailError::NotSecure);
        }
        if let Some(found) = self.read(address) {
            return Ok(found);
        }
        std::fs::create_dir_all(&self.folder)?;
        let place = self.path_for(address);
        let part = place.with_extension("part");
        let no_progress = |_: u64| {};
        let fetched = fetcher
            .fetch_to_file(address, &part, MOST_BYTES, &no_progress)
            .await;
        if let Err(error) = fetched {
            let _ = std::fs::remove_file(&part);
            return Err(ThumbnailError::Fetch(error));
        }
        let bytes = std::fs::read(&part)?;
        let Some(kind) = sniff(&bytes) else {
            let _ = std::fs::remove_file(&part);
            return Err(ThumbnailError::NotAPicture);
        };
        std::fs::rename(&part, &place)?;
        self.trim();
        Ok((kind, bytes))
    }

    /// Drops the oldest files of the cache until it is within its cap. A file being written
    /// (`.part`) is left alone.
    pub fn trim(&self) {
        let Ok(entries) = std::fs::read_dir(&self.folder) else {
            return;
        };
        let mut files: Vec<(std::time::SystemTime, u64, PathBuf)> = entries
            .filter_map(Result::ok)
            .filter_map(|entry| {
                let path = entry.path();
                if path.extension().is_some() {
                    return None;
                }
                let metadata = entry.metadata().ok()?;
                if !metadata.is_file() {
                    return None;
                }
                let modified = metadata.modified().unwrap_or(std::time::SystemTime::UNIX_EPOCH);
                Some((modified, metadata.len(), path))
            })
            .collect();
        let mut total: u64 = files.iter().map(|(_, size, _)| *size).sum();
        if total <= self.cap {
            return;
        }
        files.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.2.cmp(&b.2)));
        for (_, size, path) in files {
            if total <= self.cap {
                break;
            }
            if std::fs::remove_file(&path).is_ok() {
                total = total.saturating_sub(size);
            }
        }
    }
}

/// The SHA-256 of an address, in lower-case hexadecimal: the name of its file.
fn digest_of(address: &str) -> String {
    let digest = Sha256::digest(address.as_bytes());
    let mut text = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write;
        let _ = write!(text, "{byte:02x}");
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    fn candidate(url: &str, width: Option<u64>, height: Option<u64>) -> Candidate {
        Candidate {
            url: url.to_owned(),
            width,
            height,
        }
    }

    #[test]
    fn the_smallest_secure_picture_of_at_least_160_pixels_is_chosen() {
        let candidates = [
            candidate("https://i.example/tiny.jpg", Some(120), Some(90)),
            candidate("http://i.example/plain.jpg", Some(320), Some(180)),
            candidate("https://i.example/medium.jpg", Some(640), Some(360)),
            candidate("https://i.example/small.jpg", Some(320), Some(180)),
            candidate("https://i.example/tall.jpg", None, Some(200)),
            candidate("https://i.example/unsized.jpg", None, None),
        ];
        assert_eq!(
            choose(&candidates, None).as_deref(),
            Some("https://i.example/tall.jpg")
        );
        assert_eq!(
            choose(&candidates[..4], None).as_deref(),
            Some("https://i.example/small.jpg")
        );
        // None qualifies: the source's own choice, where it is secure.
        let none = [candidate("https://i.example/tiny.jpg", Some(100), Some(100))];
        assert_eq!(
            choose(&none, Some("https://i.example/own.jpg")).as_deref(),
            Some("https://i.example/own.jpg")
        );
        assert_eq!(choose(&none, Some("http://i.example/own.jpg")), None);
        assert_eq!(choose(&[], None), None);
    }

    #[test]
    fn pictures_are_known_by_their_first_bytes_and_nothing_else_counts() {
        assert_eq!(sniff(&[0xFF, 0xD8, 0xFF, 0xE0, 0, 0]), Some(ThumbnailKind::Jpeg));
        assert_eq!(
            sniff(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0]),
            Some(ThumbnailKind::Png)
        );
        assert_eq!(sniff(b"RIFF\x10\x00\x00\x00WEBPVP8 "), Some(ThumbnailKind::Webp));
        assert_eq!(sniff(b"RIFF\x10\x00\x00\x00WAVE"), None);
        assert_eq!(sniff(b"<html>"), None);
        assert_eq!(sniff(b""), None);
    }

    #[test]
    fn base64_matches_the_examples_of_the_standard() {
        // RFC 4648, section 10.
        for (plain, encoded) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
            ("fooba", "Zm9vYmE="),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(base64(plain.as_bytes()), encoded, "{plain}");
        }
    }

    #[test]
    fn the_file_of_an_address_is_its_digest_and_the_cache_drops_its_oldest_beyond_the_cap() {
        let scratch = test_support::scratch_dir();
        let cache = Cache::new(scratch.path().join("thumbnails")).held_to(2_500);
        let path = cache.path_for("https://i.example/a.jpg");
        assert_eq!(path.parent(), Some(cache.folder()));
        let name = path.file_name().unwrap().to_str().unwrap();
        assert_eq!(name.len(), 64);
        assert!(name.bytes().all(|byte| byte.is_ascii_hexdigit()));
        assert_eq!(
            name,
            test_support::hex(&test_support::sha256_of(b"https://i.example/a.jpg"))
        );
        std::fs::create_dir_all(cache.folder()).unwrap();
        let mut jpeg = vec![0xFF, 0xD8, 0xFF];
        jpeg.resize(1_000, 0);
        for (index, address) in [
            "https://i.example/1",
            "https://i.example/2",
            "https://i.example/3",
        ]
        .iter()
        .enumerate()
        {
            std::fs::write(cache.path_for(address), &jpeg).unwrap();
            let older = std::time::SystemTime::now() - std::time::Duration::from_secs(100 - index as u64);
            let file = std::fs::File::options()
                .write(true)
                .open(cache.path_for(address))
                .unwrap();
            file.set_modified(older).unwrap();
        }
        std::fs::write(cache.folder().join("x.part"), b"being written").unwrap();
        cache.trim();
        assert!(!cache.path_for("https://i.example/1").exists());
        assert!(cache.path_for("https://i.example/2").exists());
        assert!(cache.path_for("https://i.example/3").exists());
        assert!(cache.folder().join("x.part").exists());
        assert_eq!(
            cache
                .read("https://i.example/2")
                .map(|(kind, bytes)| (kind, bytes.len())),
            Some((ThumbnailKind::Jpeg, 1_000))
        );
        assert_eq!(cache.read("https://i.example/1"), None);
    }
}
