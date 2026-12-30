//! What this process costs, and what the system has left
//! (docs/download-engine.md, section 13).
//!
//! The controller that decides how many connections a download has may not add one while the
//! engine itself is using too much processor time, or while the system is short of memory. Both
//! readings come from here. They are two numbers each, read when the controller asks, a few times
//! a minute: nothing here measures in the background.
//!
//! On Windows the readings come from the system (`windows.rs`); on Linux and macOS, since
//! Phase 11, subphase 11G (Decision J; docs/phase-11-plan.md, section 4.10), from the C library
//! and the system's own files and calls (`unix.rs` for what has no safe form), so that the
//! controller has its veto on every system.
//!
//! Since Phase 10 (subphase 10A; docs/phase-10-plan.md, section 4.1) two readings more are
//! here for the resource monitor, taken once a second while a session follows it and never
//! otherwise: the private memory of this process, and the bytes it has read and written.
//!
//! Where each reading comes from (docs/api.md, section 1.30):
//!
//! | Reading | Windows | Linux | macOS |
//! |---|---|---|---|
//! | The processor time of this process | `GetProcessTimes` | `getrusage(RUSAGE_SELF)` | `getrusage(RUSAGE_SELF)` |
//! | The memory of the machine, and what is available | `GlobalMemoryStatusEx` | `/proc/meminfo`, `MemTotal` and `MemAvailable` | `hw.memsize`, and the free, inactive and speculative pages of `host_statistics64` at `hw.pagesize` |
//! | The private memory of this process, and the most | `PrivateUsage`, `PeakPagefileUsage` | `RssAnon` of `/proc/self/status`, the most this process read of it | the physical footprint of `proc_pid_rusage`, and the most the system kept |
//! | The bytes read and written | `GetProcessIoCounters`, every I/O | `rchar` and `wchar` of `/proc/self/io`, every I/O | `proc_pid_rusage`, the disk's traffic alone |

use std::io;
use std::time::Duration;

/// The processor time a process has used since it started.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ProcessorTime {
    /// In the program's own code.
    pub user: Duration,
    /// In the system's code, on the program's behalf: reading sockets and writing files is here.
    pub kernel: Duration,
}

impl ProcessorTime {
    pub fn total(&self) -> Duration {
        self.user + self.kernel
    }

    /// The share of one processor that was used between an earlier reading and this one, which
    /// were `elapsed` apart: 1.0 is one processor kept busy the whole time, and a program with
    /// several threads can exceed it.
    pub fn share_since(&self, earlier: &Self, elapsed: Duration) -> f64 {
        if elapsed.is_zero() {
            return 0.0;
        }
        self.total().saturating_sub(earlier.total()).as_secs_f64() / elapsed.as_secs_f64()
    }
}

/// The processor time this process has used so far. `None` where the system is not asked yet.
///
/// # Errors
///
/// If the system refuses to answer.
pub fn processor_time() -> io::Result<Option<ProcessorTime>> {
    processor_time_now()
}

#[cfg(windows)]
fn processor_time_now() -> io::Result<Option<ProcessorTime>> {
    let (user, kernel) = crate::windows::process_times()?;
    Ok(Some(ProcessorTime { user, kernel }))
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn processor_time_now() -> io::Result<Option<ProcessorTime>> {
    let (user, kernel) = crate::unix::own_processor_time()?;
    Ok(Some(ProcessorTime { user, kernel }))
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
fn processor_time_now() -> io::Result<Option<ProcessorTime>> {
    Ok(None)
}

/// The physical memory of the system, in bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SystemMemory {
    pub total: u64,
    /// What can be given to a program now without anything being written out to make room.
    pub available: u64,
}

impl SystemMemory {
    /// The part of the memory that is available, between 0 and 1.
    pub fn available_share(&self) -> f64 {
        if self.total == 0 {
            return 0.0;
        }
        self.available.min(self.total) as f64 / self.total as f64
    }
}

/// The memory of the system at this moment. `None` where the system is not asked yet.
///
/// # Errors
///
/// If the system refuses to answer.
pub fn system_memory() -> io::Result<Option<SystemMemory>> {
    system_memory_now()
}

#[cfg(windows)]
fn system_memory_now() -> io::Result<Option<SystemMemory>> {
    let (total, available) = crate::windows::memory_status()?;
    Ok(Some(SystemMemory { total, available }))
}

#[cfg(target_os = "linux")]
fn system_memory_now() -> io::Result<Option<SystemMemory>> {
    let text = std::fs::read_to_string("/proc/meminfo")?;
    let total = kibibytes_of(&text, "MemTotal:")?;
    let available = kibibytes_of(&text, "MemAvailable:")?;
    Ok(Some(SystemMemory { total, available }))
}

#[cfg(target_os = "macos")]
fn system_memory_now() -> io::Result<Option<SystemMemory>> {
    let total = crate::unix::system_number("hw.memsize")?;
    let page = crate::unix::system_number("hw.pagesize")?;
    let pages = crate::unix::host_pages()?;
    // What can be given to a program now without anything being written out to make room:
    // the pages that are free, the inactive ones, which the system takes back first, and the
    // speculative ones, which it read ahead and gives up as readily.
    let available = (pages.free + pages.inactive + pages.speculative).saturating_mul(page);
    Ok(Some(SystemMemory {
        total,
        available: available.min(total),
    }))
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
fn system_memory_now() -> io::Result<Option<SystemMemory>> {
    Ok(None)
}

/// The number of a line `<name> <n> kB` of a file of `/proc`, in bytes.
#[cfg(target_os = "linux")]
fn kibibytes_of(text: &str, name: &str) -> io::Result<u64> {
    let line = text
        .lines()
        .find(|line| line.starts_with(name))
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, format!("no line {name}")))?;
    let number = line[name.len()..]
        .split_whitespace()
        .next()
        .and_then(|digits| digits.parse::<u64>().ok())
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, format!("no number in {line}")))?;
    Ok(number.saturating_mul(1024))
}

/// The number of a line `<name>: <n>` of a file of `/proc`.
#[cfg(target_os = "linux")]
fn count_of(text: &str, name: &str) -> io::Result<u64> {
    let line = text
        .lines()
        .find(|line| line.starts_with(name))
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, format!("no line {name}")))?;
    line[name.len()..]
        .trim()
        .parse::<u64>()
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, format!("no number in {line}")))
}

/// The memory of this process, in bytes (Phase 10, subphase 10A): what it holds privately,
/// as its commit (`PrivateUsage` on Windows: what the process alone has committed, which no
/// other process shares and the working set does not say), and the most it held.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProcessMemory {
    pub private: u64,
    pub private_peak: u64,
}

/// The private memory of this process at this moment. `None` where the system is not asked yet.
///
/// # Errors
///
/// If the system refuses to answer.
pub fn process_memory() -> io::Result<Option<ProcessMemory>> {
    process_memory_now()
}

#[cfg(windows)]
fn process_memory_now() -> io::Result<Option<ProcessMemory>> {
    let (private, private_peak) = crate::windows::process_memory()?;
    Ok(Some(ProcessMemory {
        private,
        private_peak,
    }))
}

#[cfg(target_os = "linux")]
fn process_memory_now() -> io::Result<Option<ProcessMemory>> {
    use std::sync::atomic::{AtomicU64, Ordering};

    // Linux keeps no peak of the private part of the resident set (`VmHWM` is the peak of the
    // whole of it, shared pages included): the most this process has read of it stands for
    // the peak, as the plan has it (docs/phase-11-plan.md, section 4.10).
    static MOST: AtomicU64 = AtomicU64::new(0);
    let text = std::fs::read_to_string("/proc/self/status")?;
    let private = kibibytes_of(&text, "RssAnon:")?;
    let private_peak = MOST.fetch_max(private, Ordering::Relaxed).max(private);
    Ok(Some(ProcessMemory {
        private,
        private_peak,
    }))
}

#[cfg(target_os = "macos")]
fn process_memory_now() -> io::Result<Option<ProcessMemory>> {
    let usage = crate::unix::own_usage()?;
    Ok(Some(ProcessMemory {
        private: usage.footprint,
        private_peak: usage.footprint_most.max(usage.footprint),
    }))
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
fn process_memory_now() -> io::Result<Option<ProcessMemory>> {
    Ok(None)
}

/// The bytes this process has read and written since it started (Phase 10, subphase 10A):
/// every I/O of it, the sockets, the files and the database alike, as the system counts them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ProcessIo {
    pub read: u64,
    pub written: u64,
}

/// The bytes this process has read and written so far. `None` where the system is not asked
/// yet.
///
/// # Errors
///
/// If the system refuses to answer.
pub fn process_io() -> io::Result<Option<ProcessIo>> {
    process_io_now()
}

#[cfg(windows)]
fn process_io_now() -> io::Result<Option<ProcessIo>> {
    let (read, written) = crate::windows::process_io()?;
    Ok(Some(ProcessIo { read, written }))
}

#[cfg(target_os = "linux")]
fn process_io_now() -> io::Result<Option<ProcessIo>> {
    let text = std::fs::read_to_string("/proc/self/io")?;
    Ok(Some(ProcessIo {
        read: count_of(&text, "rchar:")?,
        written: count_of(&text, "wchar:")?,
    }))
}

#[cfg(target_os = "macos")]
fn process_io_now() -> io::Result<Option<ProcessIo>> {
    let usage = crate::unix::own_usage()?;
    Ok(Some(ProcessIo {
        read: usage.disk_read,
        written: usage.disk_written,
    }))
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
fn process_io_now() -> io::Result<Option<ProcessIo>> {
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_share_of_a_processor_is_time_used_over_time_passed() {
        let earlier = ProcessorTime {
            user: Duration::from_millis(100),
            kernel: Duration::from_millis(50),
        };
        let later = ProcessorTime {
            user: Duration::from_millis(400),
            kernel: Duration::from_millis(250),
        };
        assert_eq!(later.total(), Duration::from_millis(650));
        // Half a second of processor time in one second.
        assert!((later.share_since(&earlier, Duration::from_secs(1)) - 0.5).abs() < 1e-9);
        // Two processors busy for a quarter of a second.
        assert!((later.share_since(&earlier, Duration::from_millis(250)) - 2.0).abs() < 1e-9);
        // No time passed, or the readings are the wrong way round: nothing is claimed.
        assert_eq!(later.share_since(&earlier, Duration::ZERO), 0.0);
        assert_eq!(earlier.share_since(&later, Duration::from_secs(1)), 0.0);
    }

    #[test]
    fn the_available_share_of_memory_stays_between_nothing_and_all() {
        let half = SystemMemory {
            total: 16_000,
            available: 8_000,
        };
        assert!((half.available_share() - 0.5).abs() < 1e-9);
        let none = SystemMemory {
            total: 0,
            available: 0,
        };
        assert_eq!(none.available_share(), 0.0);
        let more_than_all = SystemMemory {
            total: 100,
            available: 500,
        };
        assert_eq!(more_than_all.available_share(), 1.0);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn the_lines_of_proc_are_read_as_numbers_and_a_line_that_is_not_there_is_an_error() {
        let meminfo = "MemTotal:       16318296 kB\nMemFree:         1234 kB\nMemAvailable:   9876543 kB\n";
        assert_eq!(kibibytes_of(meminfo, "MemTotal:").unwrap(), 16_318_296 * 1024);
        assert_eq!(kibibytes_of(meminfo, "MemAvailable:").unwrap(), 9_876_543 * 1024);
        assert!(kibibytes_of(meminfo, "MemNothing:").is_err());
        assert!(kibibytes_of("MemTotal: many kB\n", "MemTotal:").is_err());
        let io = "rchar: 123456\nwchar: 7890\nsyscr: 1\n";
        assert_eq!(count_of(io, "rchar:").unwrap(), 123_456);
        assert_eq!(count_of(io, "wchar:").unwrap(), 7_890);
        assert!(count_of(io, "read_bytes:").is_err());
    }

    /// The readings as the system gives them, on the three systems the program runs on
    /// (Windows since Phases 4B and 10A; Linux and macOS since Phase 11, subphase 11G).
    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    mod where_the_system_is_asked {
        use std::time::Instant;

        use super::*;

        #[test]
        fn processor_time_grows_with_work_and_not_with_waiting() {
            let before = processor_time().unwrap().unwrap();

            // Work: this thread computes for a third of a second.
            let started = Instant::now();
            let mut value = 0x9E37_79B9_7F4A_7C15_u64;
            while started.elapsed() < Duration::from_millis(350) {
                for _ in 0..10_000 {
                    value = value.rotate_left(7) ^ value.wrapping_mul(0xBF58_476D_1CE4_E5B9);
                }
            }
            std::hint::black_box(value);
            let worked = started.elapsed();
            let after_work = processor_time().unwrap().unwrap();
            let used = after_work.total().saturating_sub(before.total());
            // Windows counts in steps of about 16 ms, and other tests of this program run on other
            // threads at the same time: at least most of the third of a second, and no upper
            // bound that could be relied on.
            assert!(used >= Duration::from_millis(200), "{used:?} in {worked:?}");
            assert!(after_work.user >= before.user && after_work.kernel >= before.kernel);
            assert!(after_work.share_since(&before, worked) > 0.5);
        }

        #[test]
        fn the_system_has_memory_and_some_of_it_is_free() {
            let memory = system_memory().unwrap().unwrap();
            assert!(memory.total >= 1024 * 1024 * 1024, "{memory:?}");
            assert!(
                memory.available > 0 && memory.available <= memory.total,
                "{memory:?}"
            );
            let share = memory.available_share();
            assert!(share > 0.0 && share <= 1.0, "{share}");
        }

        /// The private memory of this process grows with what it allocates and holds, and the
        /// peak keeps the most (Phase 10, subphase 10A).
        #[test]
        fn the_private_memory_of_this_process_grows_with_what_it_holds() {
            let before = process_memory().unwrap().unwrap();
            assert!(
                before.private > 0 && before.private_peak >= before.private,
                "{before:?}"
            );
            // A hundred and twenty-eight mebibytes, touched so that they are committed and not
            // merely reserved; half of them are asked for in the reading, since the other
            // tests of this program free memory of their own between the two readings (the
            // reading once came 82 KB short of a floor of 48 MiB on 64 held; Phase 10,
            // subphase 10B).
            let mut held = vec![0u8; 128 * 1024 * 1024];
            for (index, byte) in held.iter_mut().enumerate().step_by(4096) {
                *byte = (index % 251) as u8;
            }
            std::hint::black_box(&held);
            let holding = process_memory().unwrap().unwrap();
            assert!(
                holding.private >= before.private + 64 * 1024 * 1024,
                "{before:?} then {holding:?}"
            );
            assert!(holding.private_peak >= holding.private, "{holding:?}");
            drop(held);
            let after = process_memory().unwrap().unwrap();
            assert!(
                after.private_peak >= holding.private,
                "{holding:?} then {after:?}"
            );
        }

        /// The bytes read and written grow with a write and a read, and not with a wait, in the
        /// form of `processor_time_grows_with_work_and_not_with_waiting`. On Windows and Linux
        /// the counters are of every I/O the process asks for, so both grow by the file; on
        /// macOS they are the disk's own traffic (Phase 11, subphase 11G): the write reaches
        /// the disk when the file is synced, and the read is answered from the cache, so the
        /// bytes written grow and the bytes read do not fall.
        #[test]
        fn the_bytes_read_and_written_grow_with_a_write_and_a_read_and_not_with_a_wait() {
            let before = process_io().unwrap().unwrap();
            std::thread::sleep(Duration::from_millis(100));
            let waited = process_io().unwrap().unwrap();
            // Other tests of this program write and read on other threads at the same time: a
            // wait adds nothing of this thread's, and what the others add is below what the
            // next step adds.
            let folder = test_support::scratch_dir();
            let file = folder.path().join("counted.bin");
            let bytes = vec![7u8; 8 * 1024 * 1024];
            std::fs::write(&file, &bytes).unwrap();
            std::fs::OpenOptions::new()
                .write(true)
                .open(&file)
                .unwrap()
                .sync_all()
                .unwrap();
            let read_back = std::fs::read(&file).unwrap();
            assert_eq!(read_back.len(), bytes.len());
            let after = process_io().unwrap().unwrap();
            if cfg!(target_os = "macos") {
                assert!(after.written > waited.written, "{waited:?} then {after:?}");
                assert!(after.read >= waited.read, "{waited:?} then {after:?}");
            } else {
                assert!(
                    after.written >= waited.written + bytes.len() as u64,
                    "{waited:?} then {after:?}"
                );
                assert!(
                    after.read >= waited.read + bytes.len() as u64,
                    "{waited:?} then {after:?}"
                );
            }
            assert!(waited.read >= before.read && waited.written >= before.written);
        }
    }
}
