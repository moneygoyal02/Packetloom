//! What FFmpeg prints of its progress (Phase 9, subphase 9B; docs/phase-9-plan.md, section
//! 4.4): with `-progress pipe:1`, a block of `key=value` lines on the standard output every
//! `-stats_period`, ending in `progress=continue`, and a last one ending in `progress=end`. The
//! wrapper reads the lines as a stream: of each, `out_time_us`, `total_size` and `progress` are
//! read as numbers and a word, and the rest is passed over. `N/A`, a sign, or anything that is
//! not digits (what the tool writes before its first packet) leaves the last value as it was.
//! Nothing of the standard output is a path or a name.

/// How far a job has come, as the last block of progress said it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct JobProgress {
    /// How much of the recording is done, in microseconds of its own time.
    pub out_time_us: Option<u64>,
    /// The bytes written so far.
    pub total_size: Option<u64>,
    /// The tool said its work is at an end (`progress=end`).
    pub ended: bool,
}

/// The longest line of progress that is read as one; a longer one is no line of progress.
pub const LONGEST_PROGRESS_LINE: usize = 1024;

impl JobProgress {
    /// Takes one line of the standard output into this progress: `true` where the line was a
    /// `key=value` line of the tool's progress (whatever its key), `false` where it was not,
    /// which the wrapper counts as text the tool printed.
    pub fn take(&mut self, line: &[u8]) -> bool {
        if line.len() > LONGEST_PROGRESS_LINE {
            return false;
        }
        let text = String::from_utf8_lossy(line);
        let text = text.trim_end_matches(['\r', '\n']);
        let Some((key, value)) = text.split_once('=') else {
            return false;
        };
        let key = key.trim();
        if key.is_empty()
            || !key
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        {
            return false;
        }
        let value = value.trim();
        match key {
            "out_time_us" | "out_time_ms" => {
                // Both are microseconds in every release since 4.x (`out_time_ms` is misnamed).
                if let Some(number) = digits(value) {
                    self.out_time_us = Some(number);
                }
            }
            "total_size" => {
                if let Some(number) = digits(value) {
                    self.total_size = Some(number);
                }
            }
            "progress" => self.ended = value == "end",
            _ => {}
        }
        true
    }

    /// How far along the job is, in whole percent, against `duration` in seconds.
    pub fn percent_of(&self, duration: Option<f64>) -> Option<u8> {
        let duration = duration.filter(|seconds| seconds.is_finite() && *seconds > 0.0)?;
        let done_us = self.out_time_us? as f64;
        let percent = (done_us / 1_000_000.0 / duration * 100.0).clamp(0.0, 100.0);
        u8::try_from(percent as u64).ok()
    }

    /// How much of the recording is done, in whole seconds.
    pub fn out_time_s(&self) -> Option<u64> {
        self.out_time_us.map(|us| us / 1_000_000)
    }
}

/// A number of digits alone, within what fits: `N/A`, a sign, a fraction or anything else is
/// not one.
fn digits(value: &str) -> Option<u64> {
    if value.is_empty() || value.len() > 18 || !value.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    value.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_block_of_progress_is_read_into_its_numbers_and_its_end() {
        let mut progress = JobProgress::default();
        for line in [
            "frame=120\n",
            "fps=0.00\n",
            "bitrate=N/A\n",
            "total_size=N/A\n",
            "out_time_us=N/A\n",
            "out_time_ms=N/A\n",
            "out_time=N/A\n",
            "speed=N/A\n",
            "progress=continue\n",
        ] {
            assert!(progress.take(line.as_bytes()), "{line:?}");
        }
        assert_eq!(progress, JobProgress::default());
        for line in [
            "total_size=1048576\r\n",
            "out_time_us=4000000\n",
            "out_time_ms=4000000\n",
            "out_time=00:00:04.000000\n",
            "progress=continue\n",
        ] {
            assert!(progress.take(line.as_bytes()));
        }
        assert_eq!(progress.out_time_us, Some(4_000_000));
        assert_eq!(progress.total_size, Some(1_048_576));
        assert_eq!(progress.out_time_s(), Some(4));
        assert_eq!(progress.percent_of(Some(16.0)), Some(25));
        assert_eq!(progress.percent_of(Some(3.0)), Some(100));
        assert_eq!(progress.percent_of(None), None);
        assert_eq!(progress.percent_of(Some(0.0)), None);
        assert!(!progress.ended);
        assert!(progress.take(b"progress=end\n"));
        assert!(progress.ended);
    }

    #[test]
    fn what_is_no_number_leaves_the_last_value_and_what_is_no_line_of_progress_is_said() {
        let mut progress = JobProgress::default();
        assert!(progress.take(b"out_time_us=2500000\n"));
        for odd in [
            "out_time_us=-2500000\n",
            "out_time_us=N/A\n",
            "out_time_us=2.5\n",
            "out_time_us=\n",
            "out_time_us=9999999999999999999999\n",
            "total_size=+5\n",
        ] {
            assert!(progress.take(odd.as_bytes()), "{odd:?}");
        }
        assert_eq!(progress.out_time_us, Some(2_500_000));
        assert_eq!(progress.total_size, None);
        // Not a line of progress: no `=`, a key that is no word, a line too long.
        assert!(!progress.take(b"Press [q] to stop\n"));
        assert!(!progress.take(b"C:\\Films\\a.mp4: Invalid data found\n"));
        assert!(!progress.take(b"=5\n"));
        assert!(!progress.take(b"out time=5\n"));
        let long = format!("{}=1\n", "k".repeat(LONGEST_PROGRESS_LINE));
        assert!(!progress.take(long.as_bytes()));
        assert_eq!(progress.out_time_us, Some(2_500_000));
    }
}
