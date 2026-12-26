//! The resource monitor (Phase 10, subphase 10A; docs/phase-10-plan.md, section 4.1;
//! docs/architecture.md, section 12): one sample of what the engine's process costs and what
//! the engine is busy with, sent once a second to the sessions that follow the topic `stats`,
//! and answered once to `stats.get`.
//!
//! The sampler of the topic keeps the snapshot its rates are over (the processor time, the
//! bytes read and written, the moment) and nothing else touches it: a `stats.get` takes its
//! sample against no snapshot, with no interval and no rate, so that a poll cannot shorten or
//! lengthen a subscriber's second. Nothing here runs while nobody listens: the service's loop
//! ticks the timer of the samples only while the sampler is wanted, as it ticks the numbers'
//! (docs/download-engine.md, section 17), and the readings of the system are taken at a tick
//! and at a `stats.get` and at no other time.

use std::time::Instant;

use ipc_protocol::{GpuUse, StatsSample};
use platform_services::system::{self, ProcessIo, ProcessorTime};

/// What the engine itself says of the moment, read by the service from its engine, its line
/// of jobs, its queues and its runtime.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Readings {
    /// Bytes a second arriving over the downloads at work, as the engine measures them for
    /// their rows, summed.
    pub(crate) network_bytes_per_second: u64,
    pub(crate) pool_blocks_in_use: usize,
    pub(crate) pool_blocks_most: usize,
    pub(crate) pool_blocks_capacity: usize,
    pub(crate) pool_bytes_in_use: usize,
    pub(crate) pool_bytes_capacity: usize,
    pub(crate) connections: usize,
    pub(crate) downloads_active: usize,
    pub(crate) downloads_waiting: usize,
    pub(crate) jobs_active: usize,
    pub(crate) worker_threads: usize,
    pub(crate) tasks_alive: usize,
}

/// The snapshot the rates of the topic's samples are over.
#[derive(Debug, Clone, Copy)]
struct Snapshot {
    at: Instant,
    processor: Option<ProcessorTime>,
    io: Option<ProcessIo>,
}

impl Snapshot {
    fn now() -> Self {
        Self {
            at: Instant::now(),
            processor: system::processor_time().ok().flatten(),
            io: system::process_io().ok().flatten(),
        }
    }
}

/// The sampler of the topic.
#[derive(Debug, Default)]
pub(crate) struct Sampler {
    wanted: bool,
    /// The snapshot the next sample's rates are over: taken when the topic is first wanted,
    /// and then at every sample. `None` while nobody listens.
    previous: Option<Snapshot>,
}

impl Sampler {
    /// Whether any session wants the samples. One that begins to want them has the snapshot
    /// taken now, so that the first sample, a second later, has its rates over that second;
    /// when the last leaves, the snapshot is let go of, and nothing is read until the next.
    pub(crate) fn subscribe(&mut self, wanted: bool) {
        if wanted && !self.wanted {
            self.previous = Some(Snapshot::now());
        }
        if !wanted {
            self.previous = None;
        }
        self.wanted = wanted;
    }

    pub(crate) const fn is_wanted(&self) -> bool {
        self.wanted
    }

    /// One sample for the topic: its rates over the time since the snapshot before, which
    /// this one replaces.
    pub(crate) fn sample(&mut self, readings: &Readings, at: u64) -> StatsSample {
        let now = Snapshot::now();
        let sample = build(readings, at, self.previous.as_ref(), &now);
        self.previous = Some(now);
        sample
    }

    /// A one-shot sample for `stats.get`: against no snapshot, with no interval and no rate,
    /// and the sampler's own snapshot untouched.
    pub(crate) fn one_shot(readings: &Readings, at: u64) -> StatsSample {
        build(readings, at, None, &Snapshot::now())
    }
}

/// The sample, from the readings of the engine and those of the system at `now`, with the
/// rates over the time since `previous` where there is one.
fn build(readings: &Readings, at: u64, previous: Option<&Snapshot>, now: &Snapshot) -> StatsSample {
    let interval = previous.map(|earlier| now.at.saturating_duration_since(earlier.at));
    let interval_ms = interval.map(|interval| u64::try_from(interval.as_millis()).unwrap_or(u64::MAX));
    let logical_processors = std::thread::available_parallelism()
        .map(|count| u32::try_from(count.get()).unwrap_or(u32::MAX))
        .unwrap_or(1);
    let processor_tenths = match (
        interval,
        previous.and_then(|earlier| earlier.processor),
        now.processor,
    ) {
        (Some(interval), Some(earlier), Some(later)) if !interval.is_zero() => {
            let share = later.share_since(&earlier, interval);
            // A share of one processor in tenths of a per cent, whole, and no more than every
            // processor of the machine used the whole interval: the system's clock of the
            // process and the sampler's of the interval are not read at one instant, so a
            // process busy on every processor can be measured a little over, and a sample
            // may not say what no machine can do (`StatsSample::is_well_formed`).
            let most = logical_processors.max(1).saturating_mul(1_000);
            Some(saturated((share * 1_000.0).round()).min(most))
        }
        _ => None,
    };
    let (read_bytes_per_second, written_bytes_per_second) =
        match (interval_ms, previous.and_then(|earlier| earlier.io), now.io) {
            (Some(interval_ms), Some(earlier), Some(later)) if interval_ms > 0 => (
                Some(rate(later.read.saturating_sub(earlier.read), interval_ms)),
                Some(rate(later.written.saturating_sub(earlier.written), interval_ms)),
            ),
            _ => (None, None),
        };
    let memory = system::process_memory().ok().flatten();
    let system_memory = system::system_memory().ok().flatten();
    StatsSample {
        at,
        interval_ms,
        processor_ms: now
            .processor
            .map(|time| u64::try_from(time.total().as_millis()).unwrap_or(u64::MAX))
            .unwrap_or(0),
        processor_tenths,
        logical_processors,
        private_bytes: memory.map(|memory| memory.private),
        private_peak_bytes: memory.map(|memory| memory.private_peak),
        system_memory_bytes: system_memory.map(|memory| memory.total),
        system_memory_free_bytes: system_memory.map(|memory| memory.available),
        read_bytes: now.io.map(|io| io.read),
        written_bytes: now.io.map(|io| io.written),
        read_bytes_per_second,
        written_bytes_per_second,
        network_bytes_per_second: readings.network_bytes_per_second,
        pool_blocks_in_use: counted(readings.pool_blocks_in_use),
        pool_blocks_most: counted(readings.pool_blocks_most),
        pool_blocks_capacity: counted(readings.pool_blocks_capacity),
        pool_bytes_in_use: readings.pool_bytes_in_use as u64,
        pool_bytes_capacity: readings.pool_bytes_capacity as u64,
        connections: counted(readings.connections),
        downloads_active: counted(readings.downloads_active),
        downloads_waiting: counted(readings.downloads_waiting),
        jobs_active: counted(readings.jobs_active),
        worker_threads: counted(readings.worker_threads),
        tasks_alive: counted(readings.tasks_alive),
        gpu: GpuUse::Unavailable,
    }
}

/// Bytes over an interval as bytes a second, whole.
fn rate(bytes: u64, interval_ms: u64) -> u64 {
    u64::try_from(u128::from(bytes) * 1_000 / u128::from(interval_ms.max(1))).unwrap_or(u64::MAX)
}

fn counted(count: usize) -> u32 {
    u32::try_from(count).unwrap_or(u32::MAX)
}

/// A rounded, non-negative number as a `u32`, the largest where it is beyond one.
fn saturated(value: f64) -> u32 {
    if value.is_finite() && value >= 0.0 {
        if value >= f64::from(u32::MAX) {
            u32::MAX
        } else {
            // Rounded and within the range above: the conversion loses nothing of a whole.
            value as u32
        }
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn readings() -> Readings {
        Readings {
            network_bytes_per_second: 2_048,
            pool_blocks_in_use: 2,
            pool_blocks_most: 5,
            pool_blocks_capacity: 16,
            pool_bytes_in_use: 2_097_152,
            pool_bytes_capacity: 16_777_216,
            connections: 3,
            downloads_active: 1,
            downloads_waiting: 2,
            jobs_active: 0,
            worker_threads: 4,
            tasks_alive: 7,
        }
    }

    #[test]
    fn a_one_shot_sample_has_the_readings_and_no_rate() {
        let sample = Sampler::one_shot(&readings(), 1_798_000_000_000);
        assert_eq!(sample.at, 1_798_000_000_000);
        assert_eq!(sample.interval_ms, None);
        assert_eq!(sample.processor_tenths, None);
        assert_eq!(sample.read_bytes_per_second, None);
        assert_eq!(sample.written_bytes_per_second, None);
        assert_eq!(sample.network_bytes_per_second, 2_048);
        assert_eq!(sample.pool_blocks_in_use, 2);
        assert_eq!(sample.pool_bytes_capacity, 16_777_216);
        assert_eq!(sample.downloads_waiting, 2);
        assert_eq!(sample.gpu, GpuUse::Unavailable);
        assert!(sample.logical_processors >= 1);
        assert!(sample.is_well_formed());
    }

    #[test]
    fn the_rates_of_the_topic_are_over_the_time_since_the_sample_before() {
        let mut sampler = Sampler::default();
        assert!(!sampler.is_wanted());
        sampler.subscribe(true);
        assert!(sampler.is_wanted());
        // The snapshot is taken at the subscription, so that the first sample has an interval.
        std::thread::sleep(Duration::from_millis(30));
        let first = sampler.sample(&readings(), 1);
        assert!(first.interval_ms.is_some_and(|ms| ms >= 25), "{first:?}");
        assert!(first.is_well_formed());
        // A one-shot read between two samples touches the sampler's snapshot not at all: the
        // next sample's interval is still the time since the sample before.
        std::thread::sleep(Duration::from_millis(30));
        let _ = Sampler::one_shot(&readings(), 2);
        std::thread::sleep(Duration::from_millis(30));
        let second = sampler.sample(&readings(), 3);
        assert!(second.interval_ms.is_some_and(|ms| ms >= 55), "{second:?}");
        sampler.subscribe(false);
        assert!(!sampler.is_wanted());
        assert!(sampler.previous.is_none());
    }

    #[test]
    fn the_rates_are_bytes_a_second_and_tenths_of_a_processor() {
        assert_eq!(rate(1_000, 1_000), 1_000);
        assert_eq!(rate(500, 250), 2_000);
        assert_eq!(rate(0, 0), 0);
        assert_eq!(saturated(123.0), 123);
        assert_eq!(saturated(-1.0), 0);
        assert_eq!(saturated(f64::NAN), 0);
        assert_eq!(saturated(1e12), u32::MAX);
        let earlier = Snapshot {
            at: Instant::now(),
            processor: Some(ProcessorTime {
                user: Duration::from_millis(100),
                kernel: Duration::ZERO,
            }),
            io: Some(ProcessIo {
                read: 1_000,
                written: 500,
            }),
        };
        let later = Snapshot {
            at: earlier.at + Duration::from_secs(2),
            processor: Some(ProcessorTime {
                user: Duration::from_millis(600),
                kernel: Duration::from_millis(100),
            }),
            io: Some(ProcessIo {
                read: 5_000,
                written: 2_500,
            }),
        };
        let sample = build(&readings(), 9, Some(&earlier), &later);
        assert_eq!(sample.interval_ms, Some(2_000));
        // 600 ms of processor time over 2 s: 30.0 % of one processor.
        assert_eq!(sample.processor_tenths, Some(300));
        assert_eq!(sample.read_bytes_per_second, Some(2_000));
        assert_eq!(sample.written_bytes_per_second, Some(1_000));
        assert_eq!(sample.processor_ms, 700);
        assert!(sample.is_well_formed());
    }

    #[test]
    fn a_share_beyond_every_processor_of_the_machine_is_said_as_every_processor() {
        // The system's clock of the process and the sampler's of the interval are read a
        // moment apart: a process busy on every processor can come out a little over the
        // machine, and is said as the machine, so that the sample stays well formed.
        let earlier = Snapshot {
            at: Instant::now(),
            processor: Some(ProcessorTime::default()),
            io: None,
        };
        let later = Snapshot {
            at: earlier.at + Duration::from_millis(1_000),
            processor: Some(ProcessorTime {
                user: Duration::from_secs(100_000),
                kernel: Duration::ZERO,
            }),
            io: None,
        };
        let sample = build(&readings(), 9, Some(&earlier), &later);
        let most = sample.logical_processors.max(1) * 1_000;
        assert_eq!(sample.processor_tenths, Some(most), "{sample:?}");
        assert_eq!(sample.read_bytes_per_second, None);
        assert!(sample.is_well_formed(), "{sample:?}");
    }
}
