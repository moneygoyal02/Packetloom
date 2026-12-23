//! Reading what a tool prints (docs/phase-8-plan.md, section 4.5): the standard output under a
//! cap, a stall limit and an overall limit; the standard error's tail, with addresses and names
//! of files replaced before any of it can reach a log; and the progress lines of the fixed
//! template, which hold numbers alone.

use std::io;
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::time::{Instant, timeout};

/// The limits under which an output is read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OutputLimits {
    /// The most bytes kept; one more ends the reading.
    pub cap: usize,
    /// The longest silence before the reading ends.
    pub stall: Duration,
    /// The longest reading in all; `None` for one with no end set.
    pub overall: Option<Duration>,
}

/// Why a reading ended before the output did.
#[derive(Debug)]
pub enum OutputEnd {
    TooLarge,
    Stalled,
    TimedOut,
    Io(io::Error),
}

/// Reads `reader` to its end under `limits`: what was read, or why the reading ended first.
///
/// # Errors
///
/// [`OutputEnd`]: the cap was passed, nothing arrived for the stall limit, the overall limit
/// passed, or the pipe could not be read.
pub async fn read_capped<R>(mut reader: R, limits: OutputLimits) -> Result<Vec<u8>, OutputEnd>
where
    R: AsyncRead + Unpin,
{
    let deadline = limits.overall.map(|overall| Instant::now() + overall);
    let mut kept: Vec<u8> = Vec::new();
    let mut chunk = vec![0u8; 16 * 1024];
    loop {
        let mut patience = limits.stall;
        let mut the_deadline_is_nearer = false;
        if let Some(deadline) = deadline {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(OutputEnd::TimedOut);
            }
            if left < patience {
                patience = left;
                the_deadline_is_nearer = true;
            }
        }
        match timeout(patience, reader.read(&mut chunk)).await {
            Ok(Ok(0)) => return Ok(kept),
            Ok(Ok(read)) => {
                if kept.len() + read > limits.cap {
                    return Err(OutputEnd::TooLarge);
                }
                kept.extend_from_slice(&chunk[..read]);
            }
            Ok(Err(error)) => return Err(OutputEnd::Io(error)),
            Err(_) if the_deadline_is_nearer => return Err(OutputEnd::TimedOut),
            Err(_) => return Err(OutputEnd::Stalled),
        }
    }
}

/// Reads `reader` to its end and keeps its last `keep` bytes, as text with addresses and names
/// of files replaced ([`redacted`]). It ends when the pipe closes: when the tool ends, or is
/// ended. A pipe that cannot be read ends it as well, with what was read until then.
pub async fn read_tail<R>(mut reader: R, keep: usize) -> String
where
    R: AsyncRead + Unpin,
{
    let mut tail: Vec<u8> = Vec::new();
    let mut chunk = vec![0u8; 16 * 1024];
    let mut cut = false;
    loop {
        match reader.read(&mut chunk).await {
            Ok(0) | Err(_) => break,
            Ok(read) => {
                tail.extend_from_slice(&chunk[..read]);
                if tail.len() > keep {
                    let surplus = tail.len() - keep;
                    tail.drain(..surplus);
                    cut = true;
                }
            }
        }
    }
    // A tail that was cut begins with part of a line: that part is dropped, so that no word
    // is read in a form the redaction would not know (half an address, say).
    if cut && let Some(end_of_line) = tail.iter().position(|byte| *byte == b'\n') {
        tail.drain(..=end_of_line);
    }
    redacted(&String::from_utf8_lossy(&tail))
}

/// `text` with every address and every name of a file or a folder replaced by a word that says
/// what stood there, and control characters other than the line's end taken out: what a tool
/// prints on its standard error names what it was asked for, and the log must not.
///
/// An address is a word with `://` in it; a path is a word with a path separator in it, or
/// everything after `Destination:` on its line, which is how yt-dlp names the file it writes;
/// a name of a file is a word with an extension of two to five letters or digits after a last
/// dot, which is not a version number.
pub fn redacted(text: &str) -> String {
    let mut lines: Vec<String> = Vec::new();
    for line in text.split('\n') {
        let line = line.trim_end_matches('\r');
        let line: String = line
            .chars()
            .map(|character| if character.is_control() { ' ' } else { character })
            .collect();
        let line = match line.find("Destination:") {
            Some(at) => format!("{}Destination: <path>", &line[..at]),
            None => line,
        };
        // What stands between a pair of quotes is one name, spaces and all.
        let segments: Vec<&str> = line.split('"').collect();
        let quoted_are_balanced = segments.len() % 2 == 1;
        let mut rebuilt: Vec<String> = Vec::new();
        for (index, segment) in segments.iter().enumerate() {
            if quoted_are_balanced && index % 2 == 1 {
                rebuilt.push(redacted_word(segment));
            } else {
                let words: Vec<String> = segment.split(' ').map(redacted_word).collect();
                rebuilt.push(words.join(" "));
            }
        }
        lines.push(rebuilt.join("\""));
    }
    lines.join("\n")
}

fn redacted_word(word: &str) -> String {
    let opening: &[char] = &['"', '\'', '(', '[', '<', '{'];
    let closing: &[char] = &['"', '\'', ')', ']', '>', '}', ',', ';', ':', '.', '!', '?'];
    let core_begins = word.len() - word.trim_start_matches(opening).len();
    let core_ends = word.trim_end_matches(closing).len().max(core_begins);
    let (prefix, rest) = word.split_at(core_begins);
    let (core, suffix) = rest.split_at(core_ends - core_begins);
    if core.is_empty() {
        return word.to_owned();
    }
    let replaced = if core.contains("://") {
        "<address>"
    } else if core.contains('\\') || core.contains('/') {
        "<path>"
    } else if looks_like_a_file_name(core) {
        "<file>"
    } else {
        return word.to_owned();
    };
    format!("{prefix}{replaced}{suffix}")
}

/// A word with an extension after its last dot, where the word is not a number with dots
/// (a version) and not an abbreviation of one-letter parts (`e.g.`).
fn looks_like_a_file_name(word: &str) -> bool {
    let Some((stem, extension)) = word.rsplit_once('.') else {
        return false;
    };
    let extension_is_one = (2..=5).contains(&extension.len())
        && extension.bytes().all(|byte| byte.is_ascii_alphanumeric())
        && extension.bytes().any(|byte| byte.is_ascii_alphabetic());
    if !extension_is_one || stem.is_empty() {
        return false;
    }
    let is_version = word
        .trim_start_matches('v')
        .bytes()
        .all(|byte| byte.is_ascii_digit() || byte == b'.');
    let is_abbreviation = stem.split('.').all(|part| part.len() <= 1);
    !is_version && !is_abbreviation
}

/// One progress line of the fixed template (`run::PROGRESS_TEMPLATE`): the mark `PL`, then the
/// bytes downloaded, the total, the total as estimated, the speed in bytes a second and the
/// seconds left, each a number or `NA`. The tool writes the speed and the estimate with a
/// fraction, which is dropped.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Progress {
    pub downloaded: Option<u64>,
    pub total: Option<u64>,
    pub estimate: Option<u64>,
    pub speed: Option<u64>,
    pub eta: Option<u64>,
}

impl Progress {
    /// The mark that begins a progress line.
    pub const MARK: &'static str = "PL";

    /// The progress a line of the standard output carries, or `None` for a line that is not
    /// one of the template's: a line of the tool's own, which may hold a name or a title, is
    /// never read as progress.
    pub fn parse(line: &str) -> Option<Self> {
        let line = line.trim();
        let mut words = line.split_whitespace();
        if words.next()? != Self::MARK {
            return None;
        }
        let mut numbers = [None; 5];
        for slot in &mut numbers {
            *slot = number(words.next()?);
        }
        if words.next().is_some() {
            return None;
        }
        Some(Self {
            downloaded: numbers[0],
            total: numbers[1],
            estimate: numbers[2],
            speed: numbers[3],
            eta: numbers[4],
        })
    }
}

/// A number of the template: digits, with a fraction the tool may write, or `NA`. A negative
/// number or one that is not a number is read as none.
fn number(word: &str) -> Option<u64> {
    if word == "NA" {
        return None;
    }
    let whole = word.split_once('.').map_or(word, |(whole, _)| whole);
    if whole.is_empty() || whole.len() > 18 || !whole.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    whole.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncWriteExt, duplex};

    #[tokio::test]
    async fn the_output_is_read_to_its_end_under_the_cap() {
        let (mut writer, reader) = duplex(64);
        tokio::spawn(async move {
            for _ in 0..10 {
                writer.write_all(&[7u8; 100]).await.unwrap();
            }
        });
        let limits = OutputLimits {
            cap: 1_000,
            stall: Duration::from_secs(5),
            overall: None,
        };
        let read = read_capped(reader, limits).await.unwrap();
        assert_eq!(read.len(), 1_000);
    }

    #[tokio::test]
    async fn one_byte_over_the_cap_ends_the_reading_as_too_large() {
        let (mut writer, reader) = duplex(64);
        tokio::spawn(async move {
            writer.write_all(&[7u8; 1_001]).await.unwrap();
        });
        let limits = OutputLimits {
            cap: 1_000,
            stall: Duration::from_secs(5),
            overall: None,
        };
        assert!(matches!(
            read_capped(reader, limits).await,
            Err(OutputEnd::TooLarge)
        ));
    }

    #[tokio::test]
    async fn a_silence_longer_than_the_stall_limit_ends_the_reading() {
        let (writer, reader) = duplex(64);
        let limits = OutputLimits {
            cap: 1_000,
            stall: Duration::from_millis(50),
            overall: Some(Duration::from_secs(5)),
        };
        let began = Instant::now();
        assert!(matches!(
            read_capped(reader, limits).await,
            Err(OutputEnd::Stalled)
        ));
        assert!(began.elapsed() < Duration::from_secs(2));
        drop(writer);
    }

    #[tokio::test]
    async fn a_reading_that_outlasts_the_overall_limit_ends_as_timed_out() {
        let (mut writer, reader) = duplex(64);
        tokio::spawn(async move {
            for _ in 0..100 {
                if writer.write_all(b"x").await.is_err() {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        });
        let limits = OutputLimits {
            cap: 1_000,
            stall: Duration::from_secs(5),
            overall: Some(Duration::from_millis(80)),
        };
        assert!(matches!(
            read_capped(reader, limits).await,
            Err(OutputEnd::TimedOut)
        ));
    }

    #[tokio::test]
    async fn the_tail_keeps_the_last_bytes_and_names_neither_an_address_nor_a_file() {
        let (mut writer, reader) = duplex(64);
        tokio::spawn(async move {
            writer.write_all(&[b'a'; 200]).await.unwrap();
            writer
                .write_all(b"\nERROR: [generic] Unable to download https://media.example/watch?v=abc: HTTP Error 403\n")
                .await
                .unwrap();
            writer
                .write_all(b"[download] Destination: C:\\Users\\someone\\Videos\\My holiday.mp4\n")
                .await
                .unwrap();
            writer
                .write_all(b"WARNING: file \"report q3.pdf\" exists, version 2026.12.12, e.g. this\x07\n")
                .await
                .unwrap();
        });
        let tail = read_tail(reader, 300).await;
        assert!(!tail.contains("media.example"), "{tail}");
        assert!(!tail.contains("holiday"), "{tail}");
        assert!(!tail.contains("someone"), "{tail}");
        assert!(!tail.contains("report"), "{tail}");
        assert!(
            tail.contains("Unable to download <address>: HTTP Error 403"),
            "{tail}"
        );
        assert!(tail.contains("[download] Destination: <path>"), "{tail}");
        assert!(
            tail.contains("file \"<file>\" exists, version 2026.12.12, e.g. this "),
            "{tail}"
        );
        assert!(!tail.contains('\x07'));
        // The run of `a` was cut, and with it the rest of its line.
        assert!(!tail.contains("aaaa"), "{tail}");
        assert!(tail.starts_with("ERROR:"), "{tail}");
    }

    #[test]
    fn redaction_leaves_plain_words_and_versions_and_replaces_paths_of_every_form() {
        assert_eq!(
            redacted("deno 2.9.10 (stable, release)"),
            "deno 2.9.10 (stable, release)"
        );
        assert_eq!(redacted("v22.12.0"), "v22.12.0");
        assert_eq!(redacted("at /home/u/x.bin"), "at <path>");
        assert_eq!(redacted("at D:\\x"), "at <path>");
        assert_eq!(redacted("\\\\server\\share"), "<path>");
        assert_eq!(redacted("yt-dlp.exe is old"), "<file> is old");
        assert_eq!(redacted("see i.e. this.\r\n"), "see i.e. this.\n");
        assert_eq!(redacted("'http://x/y'."), "'<address>'.");
        assert_eq!(redacted("(see yt-dlp.exe)"), "(see <file>)");
    }

    #[test]
    fn a_progress_line_is_read_from_the_template_alone() {
        assert_eq!(
            Progress::parse("PL 301024 1048576 NA NA NA"),
            Some(Progress {
                downloaded: Some(301_024),
                total: Some(1_048_576),
                estimate: None,
                speed: None,
                eta: None,
            })
        );
        assert_eq!(
            Progress::parse("PL 3072 NA 1048576.5 1060660.3463944683 12\r"),
            Some(Progress {
                downloaded: Some(3_072),
                total: None,
                estimate: Some(1_048_576),
                speed: Some(1_060_660),
                eta: Some(12),
            })
        );
        // The last line of a file that was there already: nothing downloaded.
        assert_eq!(
            Progress::parse("PL NA 1048576 NA NA NA").unwrap().downloaded,
            None
        );
        assert_eq!(Progress::parse("[download] Destination: PL 1 2 3 4 5"), None);
        assert_eq!(Progress::parse("PL 1 2 3 4"), None);
        assert_eq!(Progress::parse("PL 1 2 3 4 5 6"), None);
        assert_eq!(Progress::parse("PL -1 2 3 4 5").unwrap().downloaded, None);
        assert_eq!(
            Progress::parse("PL 99999999999999999999 2 3 4 5")
                .unwrap()
                .downloaded,
            None
        );
        assert_eq!(Progress::parse(""), None);
    }
}
