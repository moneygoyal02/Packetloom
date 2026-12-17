//! The bandwidth limiter (docs/download-engine.md, section 14; docs/phase-6-plan.md, section
//! 4.4): three levels of bucket, one for everything, one for a queue and one for a download,
//! each a limit on bytes a second that whoever is under it shares.
//!
//! A bucket keeps no tokens and no timer. It keeps one moment, the theoretical arrival time of
//! the next byte: taking `n` bytes at time `t` under a rate `r` with a burst `b` moves it to
//! `max(tat, t - b/r) + n/r`, and the caller sleeps until it where it lies in the future. The
//! burst is a tenth of a second of the rate, so that a connection which has been quiet passes
//! a tenth of a second's worth at once and no more; and a worker takes bytes in pieces no
//! larger than that, so that a low limit stays smooth: at 64 KiB/s, pieces of 6.4 KiB, ten a
//! second. Every connection of a download reserves from the same buckets, in the order in
//! which they ask, so the sum stays at the limit whatever the connection count.
//!
//! While no limit is set, an atomic flag on each bucket says so, and a reservation costs three
//! reads of it and nothing else: nothing is taken, nothing waits, and no task or timer exists
//! for it. A limit that is set, taken away or changed holds from the next reservation.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// The burst a bucket allows and the largest piece a worker takes at once, as a share of one
/// second of the rate.
const BURST: f64 = 0.1;

/// The state of one limit.
#[derive(Debug)]
struct State {
    /// Bytes a second. 0: no limit.
    rate: u64,
    /// The theoretical arrival time of the next byte. `None` before the first reservation
    /// under this rate: the bucket begins with its burst.
    tat: Option<Instant>,
}

/// One bucket: a limit on bytes a second, and when the next byte may pass under it.
#[derive(Debug)]
struct Bucket {
    /// Whether a limit is set: read without the lock by every reservation, so that a transfer
    /// under no limit never takes the lock.
    on: AtomicBool,
    state: Mutex<State>,
}

impl Bucket {
    fn new(rate: Option<u64>) -> Self {
        let rate = rate.unwrap_or(0);
        Self {
            on: AtomicBool::new(rate > 0),
            state: Mutex::new(State { rate, tat: None }),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn is_on(&self) -> bool {
        self.on.load(Ordering::Acquire)
    }

    /// Sets, changes or takes away (`None`, or 0) the limit. It holds from the next
    /// reservation; what was reserved under the rate before is not waited out again.
    fn set(&self, rate: Option<u64>) {
        let rate = rate.unwrap_or(0);
        let mut state = self.state();
        state.rate = rate;
        state.tat = None;
        self.on.store(rate > 0, Ordering::Release);
    }

    fn rate(&self) -> Option<u64> {
        let state = self.state();
        (state.rate > 0).then_some(state.rate)
    }

    /// Reserves `bytes` at `now`: the moment they may pass, where that is after `now`. `None`
    /// where they may pass at once, and where no limit is set.
    fn reserve(&self, bytes: u64, now: Instant) -> Option<Instant> {
        if !self.is_on() {
            return None;
        }
        let mut state = self.state();
        if state.rate == 0 {
            return None;
        }
        let floor = now.checked_sub(Duration::from_secs_f64(BURST)).unwrap_or(now);
        let base = state.tat.map_or(floor, |tat| tat.max(floor));
        let tat = base + Duration::from_secs_f64(bytes as f64 / state.rate as f64);
        state.tat = Some(tat);
        (tat > now).then_some(tat)
    }

    /// Gives back bytes that were reserved and did not pass: the next reservation is that much
    /// earlier.
    fn give_back(&self, bytes: u64) {
        if bytes == 0 || !self.is_on() {
            return;
        }
        let mut state = self.state();
        if state.rate == 0 {
            return;
        }
        let taken_for = Duration::from_secs_f64(bytes as f64 / state.rate as f64);
        state.tat = state.tat.map(|tat| tat.checked_sub(taken_for).unwrap_or(tat));
    }

    /// The largest piece a worker takes at once under this bucket, in bytes: a tenth of a
    /// second of the rate, and never less than a byte. `None` where no limit is set.
    fn piece(&self) -> Option<u64> {
        if !self.is_on() {
            return None;
        }
        let state = self.state();
        (state.rate > 0).then(|| ((state.rate as f64 * BURST) as u64).max(1))
    }
}

/// A limit on bytes a second that downloads share: the engine's, for everything it transfers,
/// or a queue's, for the downloads of the queue (docs/download-engine.md, section 14). Set,
/// changed or taken away at any time, which holds from the next reservation of everyone under
/// it. Copies are the same limit.
#[derive(Debug, Clone)]
pub struct SharedLimit(Arc<Bucket>);

impl SharedLimit {
    /// A limit of `rate` bytes a second; `None` for none.
    pub fn new(rate: Option<u64>) -> Self {
        Self(Arc::new(Bucket::new(rate)))
    }

    /// Sets, changes or takes away (`None`) the limit.
    pub fn set(&self, rate: Option<u64>) {
        self.0.set(rate);
    }

    /// The limit, if one is set.
    pub fn rate(&self) -> Option<u64> {
        self.0.rate()
    }

    /// Whether this is the same limit as `other`.
    pub fn is(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Default for SharedLimit {
    fn default() -> Self {
        Self::new(None)
    }
}

/// Two shared limits are equal where they are the same limit, whatever their rates.
impl PartialEq for SharedLimit {
    fn eq(&self, other: &Self) -> bool {
        self.is(other)
    }
}

impl Eq for SharedLimit {}

/// What a connection reserved: how many bytes it may take, and the moment it may take them,
/// where that is still to come.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Reservation {
    pub(crate) bytes: usize,
    pub(crate) until: Option<Instant>,
}

/// The limits a download's connections reserve from: the engine's, its queue's where it has
/// one, and its own. The download and every one of its connections hold copies, and whoever
/// holds the download can give it another queue's limit, or another of its own, while it runs.
#[derive(Debug, Clone, Default)]
pub struct Limits {
    engine: SharedLimit,
    /// The limit of the download's queue. Taken under a lock for the moment of a reservation:
    /// the download can move to another queue while it runs.
    queue: Arc<Mutex<Option<SharedLimit>>>,
    own: SharedLimit,
}

impl Limits {
    /// The limits of a download: the engine's, its queue's, and one of its own at `own` bytes
    /// a second.
    pub(crate) fn new(engine: SharedLimit, queue: Option<SharedLimit>, own: Option<u64>) -> Self {
        Self {
            engine,
            queue: Arc::new(Mutex::new(queue)),
            own: SharedLimit::new(own),
        }
    }

    fn queue(&self) -> Option<SharedLimit> {
        self.queue.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// Gives the download the limit of another queue, or none.
    pub fn set_queue_limit(&self, limit: Option<SharedLimit>) {
        *self.queue.lock().unwrap_or_else(PoisonError::into_inner) = limit;
    }

    /// Gives the download another limit of its own, or none.
    pub fn set_own_limit(&self, rate: Option<u64>) {
        self.own.set(rate);
    }

    /// The download's own limit, if one is set.
    pub fn own_limit(&self) -> Option<u64> {
        self.own.rate()
    }

    /// Whether any limit is set at this moment.
    pub fn is_on(&self) -> bool {
        self.engine.0.is_on() || self.own.0.is_on() || self.queue().is_some_and(|queue| queue.0.is_on())
    }

    /// The buckets that apply at this moment: those with a limit set.
    fn applying(&self) -> Vec<Arc<Bucket>> {
        let mut buckets = Vec::with_capacity(3);
        for bucket in [Some(self.engine.clone()), self.queue(), Some(self.own.clone())]
            .into_iter()
            .flatten()
        {
            if bucket.0.is_on() {
                buckets.push(bucket.0);
            }
        }
        buckets
    }

    /// Reserves up to `wanted` bytes at `now` from every limit that applies: the piece that may
    /// be taken, no larger than a tenth of a second of the lowest rate, and the moment it may
    /// pass, which is the latest of the buckets' moments. Where no limit is set, `wanted` at
    /// once.
    pub(crate) fn reserve(&self, wanted: usize, now: Instant) -> Reservation {
        let buckets = self.applying();
        if buckets.is_empty() || wanted == 0 {
            return Reservation {
                bytes: wanted,
                until: None,
            };
        }
        let piece = buckets
            .iter()
            .filter_map(|bucket| bucket.piece())
            .min()
            .unwrap_or(u64::MAX);
        let bytes = usize::try_from(piece).map_or(wanted, |piece| piece.min(wanted));
        let until = buckets
            .iter()
            .filter_map(|bucket| bucket.reserve(bytes as u64, now))
            .max();
        Reservation { bytes, until }
    }

    /// Gives back bytes of a reservation that did not pass.
    pub(crate) fn give_back(&self, bytes: usize) {
        if bytes == 0 {
            return;
        }
        for bucket in self.applying() {
            bucket.give_back(bytes as u64);
        }
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    const KIB: u64 = 1024;

    fn moment(origin: Instant, milliseconds: u64) -> Instant {
        origin + Duration::from_millis(milliseconds)
    }

    fn millis_after(origin: Instant, until: Option<Instant>) -> Option<u128> {
        until.map(|until| until.saturating_duration_since(origin).as_millis())
    }

    #[test]
    fn a_bucket_passes_its_burst_at_once_and_spaces_what_follows_by_the_rate() {
        // 64 KiB/s: a piece of a tenth of a second is 6,553 bytes.
        let bucket = Bucket::new(Some(64 * KIB));
        assert_eq!(bucket.piece(), Some(6553));
        let origin = Instant::now() + Duration::from_secs(1);
        // The first piece passes at once: the bucket begins with its burst.
        assert_eq!(bucket.reserve(6553, origin), None);
        // The second waits a tenth of a second, the third two tenths.
        assert_eq!(millis_after(origin, bucket.reserve(6553, origin)), Some(99));
        assert_eq!(millis_after(origin, bucket.reserve(6553, origin)), Some(199));
        // After a quiet second, the burst is back: a piece passes at once, and no more than
        // the burst does.
        let later = moment(origin, 1000);
        assert_eq!(bucket.reserve(6553, later), None);
        assert_eq!(millis_after(later, bucket.reserve(6553, later)), Some(99));
        // Bytes given back make the next reservation earlier by their time.
        bucket.give_back(6553);
        assert_eq!(millis_after(later, bucket.reserve(6553, later)), Some(99));
    }

    #[test]
    fn a_bucket_without_a_limit_reserves_nothing_and_a_changed_limit_holds_from_the_next() {
        let bucket = Bucket::new(None);
        assert!(!bucket.is_on());
        assert_eq!(bucket.piece(), None);
        let origin = Instant::now() + Duration::from_secs(1);
        assert_eq!(bucket.reserve(1 << 20, origin), None);
        bucket.set(Some(8 * KIB));
        assert!(bucket.is_on());
        assert_eq!(bucket.piece(), Some(819));
        assert_eq!(bucket.reserve(819, origin), None);
        assert_eq!(millis_after(origin, bucket.reserve(819, origin)), Some(99));
        // Changed: what was reserved under the rate before is not waited out again.
        bucket.set(Some(1024 * KIB));
        assert_eq!(bucket.reserve(1000, origin), None);
        bucket.set(None);
        assert!(!bucket.is_on());
        assert_eq!(bucket.rate(), None);
        assert_eq!(bucket.reserve(1 << 20, origin), None);
    }

    #[test]
    fn the_lowest_of_the_limits_holds_and_the_piece_is_of_the_lowest_rate() {
        let engine = SharedLimit::new(Some(1024 * KIB));
        let queue = SharedLimit::new(Some(256 * KIB));
        let limits = Limits::new(engine.clone(), Some(queue.clone()), Some(512 * KIB));
        assert!(limits.is_on());
        let origin = Instant::now() + Duration::from_secs(1);
        // The piece is a tenth of a second of the queue's rate, the lowest: 26,214 bytes.
        let first = limits.reserve(1 << 20, origin);
        assert_eq!(
            first,
            Reservation {
                bytes: 26214,
                until: None
            }
        );
        // The second piece waits for the queue's bucket, a tenth of a second; the others have
        // room for it.
        let second = limits.reserve(1 << 20, origin);
        assert_eq!(second.bytes, 26214);
        assert_eq!(millis_after(origin, second.until), Some(99));
        // The queue's limit taken away: the engine's and the download's own hold, the lowest
        // of them the download's.
        limits.set_queue_limit(None);
        let third = limits.reserve(1 << 20, origin);
        assert_eq!(third.bytes, 52428);
        // Given back in full: the next reservation stands where this one stood.
        limits.give_back(third.bytes);
        let again = limits.reserve(1 << 20, origin);
        assert_eq!(again, third);
        // Everything taken away: nothing is reserved, and whatever is wanted passes.
        engine.set(None);
        limits.set_own_limit(None);
        assert!(!limits.is_on());
        assert_eq!(
            limits.reserve(1 << 20, origin),
            Reservation {
                bytes: 1 << 20,
                until: None
            }
        );
    }

    #[test]
    fn copies_of_a_shared_limit_are_one_limit() {
        let limit = SharedLimit::new(Some(64 * KIB));
        let copy = limit.clone();
        assert!(limit.is(&copy));
        copy.set(Some(128 * KIB));
        assert_eq!(limit.rate(), Some(128 * KIB));
        assert!(!limit.is(&SharedLimit::new(Some(128 * KIB))));
    }

    /// Reservations against one bucket, each of some bytes after some milliseconds.
    fn askings() -> impl Strategy<Value = Vec<(u64, u64)>> {
        proptest::collection::vec((1_u64..=8192, 0_u64..=300), 1..60)
    }

    proptest! {
        /// Whatever is asked, the bytes that may pass by any moment are at most the rate
        /// times the time since the first asking, plus one burst; and every reservation is
        /// told a moment that is not before the one told before it.
        #[test]
        fn a_bucket_never_passes_more_than_the_rate_plus_one_burst(
            rate in 8_192_u64..=4_194_304,
            askings in askings(),
        ) {
            let bucket = Bucket::new(Some(rate));
            let origin = Instant::now() + Duration::from_secs(1);
            let mut clock = 0_u64;
            // When each piece may pass, in milliseconds after the origin, with its bytes.
            let mut passes: Vec<(u128, u64)> = Vec::new();
            let mut last_until = 0_u128;
            for (bytes, gap) in askings {
                clock += gap;
                let now = moment(origin, clock);
                let bytes = bytes.min(bucket.piece().unwrap());
                let until = bucket.reserve(bytes, now);
                let at = millis_after(origin, until).unwrap_or(u128::from(clock));
                prop_assert!(at >= u128::from(clock));
                prop_assert!(at >= last_until, "{at} before {last_until}");
                last_until = at;
                passes.push((at, bytes));
            }
            // By any moment, what passed is at most the rate times the window since the first
            // pass plus two bursts: one that the bucket allows, and one for the first piece,
            // whose own moment is up to a burst after the asking. The moments are in whole
            // milliseconds, which is worth a thousandth of the rate.
            let first = passes[0].0;
            for (at, _) in &passes {
                let passed: u64 = passes.iter().filter(|(when, _)| when <= at).map(|(_, bytes)| *bytes).sum();
                let window = (*at - first) as f64 / 1000.0;
                let allowed = rate as f64 * (window + 2.0 * BURST) + rate as f64 / 1000.0 + 1.0;
                prop_assert!(
                    passed as f64 <= allowed,
                    "{passed} bytes by {at} ms at {rate} B/s"
                );
            }
        }
    }
}
