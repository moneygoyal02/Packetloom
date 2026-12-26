//! The words of the resource monitor (Phase 10, subphase 10A; docs/phase-10-plan.md, section
//! 4.1; docs/architecture.md, section 12): one sample of what the engine's process costs and
//! what the engine is busy with, answered to `stats.get` and sent as `engine.stats` once a
//! second to a session that follows the topic `stats`.
//!
//! A sample carries numbers alone: no path, no address, no name of a download. Every number
//! is bounded by what it counts; a rate that needs an interval is left out of a one-shot read, as every `Option` here is left out where it is `None`.

use serde::{Deserialize, Serialize};

/// What is said of the graphics processor. In Phase 10 it is `unavailable` on every system
/// (docs/phase-10-plan.md, Decision A): no counter of the GPU is read, and no library for one
/// is linked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum GpuUse {
    Unavailable,
}

/// One sample of the resource monitor.
///
/// The totals (`processor_ms`, `read_bytes`, `written_bytes`) count since the engine started;
/// the readings of the moment (the memory, the pool, the connections, the downloads, the jobs,
/// the threads and the tasks) are as they stand; the rates are over `interval_ms`, the time
/// since the sample before, which the sampler of the topic keeps for itself: a one-shot
/// `stats.get` has no interval and no rate (`None`), since a reading of the moment can say
/// nothing of a second. `network_bytes_per_second` is the engine's own measure over its
/// downloads at work, which it keeps for its rows, and is given on both.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct StatsSample {
    /// When the sample was taken, in milliseconds since 1970.
    pub at: u64,
    /// The time the rates are over, in milliseconds; `None` for a one-shot read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interval_ms: Option<u64>,
    /// The processor time of the engine's process since it started, in milliseconds: in its
    /// own code and in the system's on its behalf together; `None` where the system does not
    /// say (Linux and macOS, which the engine does not ask for it yet; Phase 10, subphase 10B).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub processor_ms: Option<u64>,
    /// The engine's share of one logical processor over the interval, in tenths of a per cent
    /// (123 is 12.3 %; a whole number, as every number of the protocol is); `None` for a
    /// one-shot read, or where the system does not say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub processor_tenths: Option<u32>,
    /// The logical processors of the machine.
    pub logical_processors: u32,
    /// The private memory of the engine's process in bytes (its private commit, `PrivateUsage`
    /// on Windows), and the most it was; `None` where the system does not say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub private_bytes: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub private_peak_bytes: Option<u64>,
    /// The physical memory of the machine in bytes, and what is free to be used now; `None`
    /// where the system does not say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub system_memory_bytes: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub system_memory_free_bytes: Option<u64>,
    /// The bytes the engine's process has read and written since it started, every I/O of it
    /// (the sockets, the files, the database), and their rates over the interval; `None` where
    /// the system does not say, the rates also for a one-shot read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read_bytes: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub written_bytes: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read_bytes_per_second: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub written_bytes_per_second: Option<u64>,
    /// Bytes a second arriving over the downloads at work, as the engine measures them for
    /// their rows, summed.
    pub network_bytes_per_second: u64,
    /// The buffer pool: the blocks out at this moment, the most that were ever out at once, and
    /// the most that may be out together; the bytes of the blocks out and the bytes the pool
    /// may hold.
    pub pool_blocks_in_use: u32,
    pub pool_blocks_most: u32,
    pub pool_blocks_capacity: u32,
    pub pool_bytes_in_use: u64,
    pub pool_bytes_capacity: u64,
    /// Connections open, or about to be, over every download.
    pub connections: u32,
    /// Downloads at work in the engine, and downloads waiting for a place in their queue.
    pub downloads_active: u32,
    pub downloads_waiting: u32,
    /// Jobs of FFmpeg running at this moment.
    pub jobs_active: u32,
    /// The worker threads of the engine's runtime, and the tasks alive on it.
    pub worker_threads: u32,
    pub tasks_alive: u32,
    /// What is said of the graphics processor.
    pub gpu: GpuUse,
}

impl StatsSample {
    /// The most of one logical processor a share can be said to be: a process on every
    /// processor of a machine of `logical_processors`.
    pub fn is_well_formed(&self) -> bool {
        let share_bounded = self
            .processor_tenths
            .is_none_or(|tenths| tenths <= 1_000 * self.logical_processors.max(1));
        let interval_and_rates_agree = self.interval_ms.is_some()
            || (self.processor_tenths.is_none()
                && self.read_bytes_per_second.is_none()
                && self.written_bytes_per_second.is_none());
        share_bounded
            && interval_and_rates_agree
            && self.pool_blocks_in_use <= self.pool_blocks_most.max(self.pool_blocks_in_use)
            && self.pool_bytes_in_use <= self.pool_bytes_capacity.max(self.pool_bytes_in_use)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> StatsSample {
        StatsSample {
            at: 1_798_000_000_000,
            interval_ms: Some(1_000),
            processor_ms: Some(1_234),
            processor_tenths: Some(13),
            logical_processors: 16,
            private_bytes: Some(9_000_000),
            private_peak_bytes: Some(11_000_000),
            system_memory_bytes: Some(34_000_000_000),
            system_memory_free_bytes: Some(20_000_000_000),
            read_bytes: Some(5_000),
            written_bytes: Some(4_000),
            read_bytes_per_second: Some(100),
            written_bytes_per_second: Some(80),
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
            gpu: GpuUse::Unavailable,
        }
    }

    #[test]
    fn a_sample_is_written_with_its_words_and_read_back() {
        let json = serde_json::to_value(sample()).unwrap();
        assert_eq!(json["gpu"], "unavailable");
        assert_eq!(json["interval_ms"], 1_000);
        assert_eq!(json["processor_tenths"], 13);
        assert_eq!(json["processor_ms"], 1_234);
        let back: StatsSample = serde_json::from_value(json).unwrap();
        assert_eq!(back, sample());
        assert!(back.is_well_formed());
        // A system that says no processor time of the process (Linux and macOS, as yet) has
        // the total left out, not written as nothing.
        let mut unsaid = sample();
        unsaid.processor_ms = None;
        let json = serde_json::to_value(&unsaid).unwrap();
        assert!(json.get("processor_ms").is_none());
        assert_eq!(serde_json::from_value::<StatsSample>(json).unwrap(), unsaid);
    }

    #[test]
    fn a_one_shot_sample_has_no_interval_and_no_rate() {
        let mut one_shot = sample();
        one_shot.interval_ms = None;
        one_shot.processor_tenths = None;
        one_shot.read_bytes_per_second = None;
        one_shot.written_bytes_per_second = None;
        assert!(one_shot.is_well_formed());
        let json = serde_json::to_value(&one_shot).unwrap();
        assert!(json.get("interval_ms").is_none());
        assert!(json.get("processor_tenths").is_none());
        // A rate without an interval is no sample of this protocol.
        let mut odd = one_shot;
        odd.processor_tenths = Some(20);
        assert!(!odd.is_well_formed());
    }

    #[test]
    fn a_share_is_held_to_the_machine() {
        let mut too_much = sample();
        too_much.processor_tenths = Some(17_000);
        assert!(!too_much.is_well_formed());
        let mut every_processor = sample();
        every_processor.processor_tenths = Some(16_000);
        assert!(every_processor.is_well_formed());
    }
}
