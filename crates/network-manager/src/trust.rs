//! Which certificate authorities the engine trusts, and how certificates are checked
//! (docs/roadmap.md, decision D19).
//!
//! rustls checks every certificate itself, against two lists joined together: the operating
//! system's, read from its store, and Mozilla's, compiled into the program. The operating system is
//! not asked to judge a certificate, because on Windows that makes it contact certificate
//! authorities and Microsoft on its own. Nothing is contacted here: no revocation lookup, and no
//! fetching of a certificate the server left out.
//!
//! There is no way to switch the check off, and none to lower the TLS version.
//!
//! Since Phase 10, subphase 10B, the list is set up once for an engine and kept for ten minutes
//! (docs/roadmap.md, D78; docs/phase-10-plan.md, section 4.3): the first download sets it up,
//! every download that starts within the ten minutes shares it, and the first that starts
//! after them reads the store again. Two downloads that start at once read the store once
//! between them: the one reads while the others wait for its list. A read that did not come
//! whole is not kept, and the next download reads again; its own download goes on with what
//! was read, as it did before.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use ipc_protocol::ErrorCode;
use rustls::pki_types::CertificateDer;

use crate::error::NetworkError;

/// How long a list is kept: a download that starts later than this after the list was read
/// reads the store again (D78).
pub const TRUST_LIST_LIFETIME: Duration = Duration::from_secs(10 * 60);

/// The list of trusted authorities of an engine, as the sessions of its downloads share it.
pub struct TrustList {
    kept: Mutex<Option<Kept>>,
    lifetime: Duration,
    clock: Arc<dyn Fn() -> Instant + Send + Sync>,
    /// The reading of the system's store: the system's, or a test's.
    read_system: Arc<dyn Fn() -> SystemRead + Send + Sync>,
    /// How many times the store was read.
    reads: AtomicU64,
}

/// A list as it was read, with what it was read for.
struct Kept {
    configuration: Arc<rustls::ClientConfig>,
    summary: TrustSummary,
    read_at: Instant,
    /// The authorities a test added, which are part of the list: a session that adds others
    /// gets a list of its own.
    test_roots: Vec<Vec<u8>>,
}

impl Default for TrustList {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Debug for TrustList {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("TrustList")
            .field("reads", &self.reads.load(Ordering::Relaxed))
            .finish_non_exhaustive()
    }
}

impl TrustList {
    /// A list kept for ten minutes by the system's clock.
    pub fn new() -> Self {
        Self::with_clock(TRUST_LIST_LIFETIME, Arc::new(Instant::now))
    }

    /// A list kept for `lifetime` by `clock`, which a test moves.
    pub fn with_clock(lifetime: Duration, clock: Arc<dyn Fn() -> Instant + Send + Sync>) -> Self {
        Self {
            kept: Mutex::new(None),
            lifetime,
            clock,
            read_system: Arc::new(system_certificates),
            reads: AtomicU64::new(0),
        }
    }

    /// The same, with the system's store read by `read_system`: for the tests.
    #[cfg(test)]
    fn reading_with(mut self, read_system: Arc<dyn Fn() -> SystemRead + Send + Sync>) -> Self {
        self.read_system = read_system;
        self
    }

    /// How many times the store was read so far.
    pub fn reads(&self) -> u64 {
        self.reads.load(Ordering::Relaxed)
    }

    /// The TLS set-up of a session: the list as kept, where it was read within its lifetime
    /// for the same added authorities; read now otherwise. The lock is held while the store
    /// is read, so that sessions set up at once read it once between them and share the
    /// list. A read that did not come whole (`system_problem`) is given to the session that
    /// read it and kept for no other.
    ///
    /// # Errors
    ///
    /// As [`client_configuration`]: nothing of a failure is kept.
    pub(crate) fn configuration(
        &self,
        test_roots: &[Vec<u8>],
    ) -> Result<(Arc<rustls::ClientConfig>, TrustSummary), NetworkError> {
        let mut kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        let now = (self.clock)();
        if let Some(list) = kept.as_ref()
            && now.saturating_duration_since(list.read_at) < self.lifetime
            && list.test_roots == test_roots
        {
            return Ok((Arc::clone(&list.configuration), list.summary.clone()));
        }
        *kept = None;
        let system = (self.read_system)();
        self.reads.fetch_add(1, Ordering::Relaxed);
        let (configuration, summary) = configuration_from(test_roots, system)?;
        let configuration = Arc::new(configuration);
        if summary.system_problem.is_none() {
            *kept = Some(Kept {
                configuration: Arc::clone(&configuration),
                summary: summary.clone(),
                read_at: now,
                test_roots: test_roots.to_vec(),
            });
        }
        Ok((configuration, summary))
    }
}

/// Where the trusted authorities of a session came from.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TrustSummary {
    /// Authorities compiled into the program.
    pub built_in: usize,
    /// Authorities read from the operating system's store and accepted.
    pub from_system: usize,
    /// Entries of the system's store that could not be used as authorities.
    pub system_ignored: usize,
    /// Why the system's store could not be read, if it could not. The built-in list still applies.
    pub system_problem: Option<String>,
    /// Authorities a test added. Always zero in a product build.
    pub added_by_test: usize,
}

/// What a reading of the system's store comes to: its certificates and a note where some
/// could not be read, or why nothing could be.
type SystemRead = Result<(Vec<CertificateDer<'static>>, Option<String>), String>;

/// The TLS set-up of the HTTP client: TLS 1.3 and 1.2, HTTP/1.1, and the trusted authorities,
/// the system's store read now. The sessions take theirs from a [`TrustList`]; this is the
/// one reading, for the tests of what a reading comes to.
#[cfg(test)]
fn client_configuration(
    test_roots: &[Vec<u8>],
) -> Result<(rustls::ClientConfig, TrustSummary), NetworkError> {
    configuration_from(test_roots, system_certificates())
}

/// The TLS set-up from a reading of the system's store, `system`.
fn configuration_from(
    test_roots: &[Vec<u8>],
    system: SystemRead,
) -> Result<(rustls::ClientConfig, TrustSummary), NetworkError> {
    let mut summary = TrustSummary::default();
    let mut roots = rustls::RootCertStore::empty();

    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    summary.built_in = roots.len();

    match system {
        Ok((certificates, problem)) => {
            let (added, ignored) = roots.add_parsable_certificates(certificates);
            summary.from_system = added;
            summary.system_ignored = ignored;
            summary.system_problem = problem;
        }
        Err(problem) => summary.system_problem = Some(problem),
    }
    if let Some(problem) = &summary.system_problem {
        tracing::warn!(
            problem,
            "the system's list of certificate authorities was not read completely"
        );
    }

    for certificate in test_roots {
        roots
            .add(CertificateDer::from(certificate.clone()))
            .map_err(|error| internal(format!("a test certificate authority was refused: {error}")))?;
        summary.added_by_test += 1;
    }

    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let mut configuration = rustls::ClientConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13, &rustls::version::TLS12])
        .map_err(|error| internal(format!("the TLS versions were refused: {error}")))?
        .with_root_certificates(roots)
        .with_no_client_auth();
    configuration.alpn_protocols = vec![b"http/1.1".to_vec()];
    Ok((configuration, summary))
}

fn internal(detail: String) -> NetworkError {
    NetworkError::permanent(ErrorCode::Internal, detail)
}

/// The certificates in the operating system's store, and a note if some could not be read.
///
/// The library that reads the store can panic on an entry it does not understand. A damaged store
/// must not take the engine down, so a panic is turned into an error; the built-in list remains.
fn system_certificates() -> SystemRead {
    let loaded = std::panic::catch_unwind(rustls_native_certs::load_native_certs)
        .map_err(|_| "reading the system's certificate store failed unexpectedly".to_owned())?;
    let problem = if loaded.errors.is_empty() {
        None
    } else {
        let first = loaded.errors.first().map(ToString::to_string).unwrap_or_default();
        Some(format!("{} problems, the first: {first}", loaded.errors.len()))
    };
    Ok((loaded.certs, problem))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_built_in_list_is_always_there_and_the_system_list_is_added_to_it() {
        let (configuration, summary) = client_configuration(&[]).unwrap();
        assert!(summary.built_in > 100, "{summary:?}");
        assert_eq!(summary.added_by_test, 0);
        // The store of the machine the tests run on differs; it must at least have been read.
        assert!(
            summary.from_system > 0 || summary.system_problem.is_some(),
            "{summary:?}"
        );
        assert_eq!(configuration.alpn_protocols, vec![b"http/1.1".to_vec()]);
    }

    #[test]
    fn a_test_can_add_an_authority_and_garbage_is_refused() {
        let authority = test_support::TestAuthority::new("Trust Test Authority");
        let (_, summary) = client_configuration(&[authority.certificate_der()]).unwrap();
        assert_eq!(summary.added_by_test, 1);

        let error = client_configuration(&[b"not a certificate".to_vec()]).unwrap_err();
        assert_eq!(error.code, ErrorCode::Internal);
    }

    fn moving_clock() -> (Arc<Mutex<Instant>>, Arc<dyn Fn() -> Instant + Send + Sync>) {
        let now = Arc::new(Mutex::new(Instant::now()));
        let read = Arc::clone(&now);
        (now, Arc::new(move || *read.lock().unwrap()))
    }

    /// The list is set up once and shared for ten minutes, read again by the first session
    /// that starts after them, and not by one that starts within them (D78).
    #[test]
    fn the_list_is_read_once_and_again_after_ten_minutes_by_a_clock_the_test_moves() {
        let (clock, read) = moving_clock();
        let list = TrustList::with_clock(Duration::from_secs(600), read);
        assert_eq!(list.reads(), 0);
        let (first, summary) = list.configuration(&[]).unwrap();
        assert_eq!(list.reads(), 1);
        assert!(summary.built_in > 100);
        // Within the ten minutes: the same list, read no second time.
        *clock.lock().unwrap() += Duration::from_secs(599);
        let (second, _) = list.configuration(&[]).unwrap();
        assert_eq!(list.reads(), 1);
        assert!(Arc::ptr_eq(&first, &second));
        // After them: read again, a list of its own.
        *clock.lock().unwrap() += Duration::from_secs(2);
        let (third, _) = list.configuration(&[]).unwrap();
        assert_eq!(list.reads(), 2);
        assert!(!Arc::ptr_eq(&first, &third));
        // And shared again from there.
        let (fourth, _) = list.configuration(&[]).unwrap();
        assert_eq!(list.reads(), 2);
        assert!(Arc::ptr_eq(&third, &fourth));
        // A session that adds an authority of a test gets a list of its own, kept for the
        // sessions that add the same.
        let authority = test_support::TestAuthority::new("Trust List Test Authority");
        let roots = vec![authority.certificate_der()];
        let (own, own_summary) = list.configuration(&roots).unwrap();
        assert_eq!(own_summary.added_by_test, 1);
        assert_eq!(list.reads(), 3);
        let (again, _) = list.configuration(&roots).unwrap();
        assert!(Arc::ptr_eq(&own, &again));
        assert_eq!(list.reads(), 3);
        // Garbage is refused after the store was read for it, and nothing of the refusal
        // is kept: the next session reads again.
        assert!(list.configuration(&[b"not a certificate".to_vec()]).is_err());
        assert_eq!(list.reads(), 4);
        let _ = list.configuration(&[]).unwrap();
        assert_eq!(list.reads(), 5);
    }

    /// A reading of the store that did not come whole is given to the session that read it
    /// and kept for no other: the next session reads again, and keeps a whole reading.
    #[test]
    fn a_reading_that_did_not_come_whole_is_not_kept() {
        let failures = Arc::new(Mutex::new(2));
        let counted = Arc::clone(&failures);
        let read_system: Arc<dyn Fn() -> SystemRead + Send + Sync> = Arc::new(move || {
            let mut left = counted.lock().unwrap();
            if *left > 0 {
                *left -= 1;
                if *left == 1 {
                    return Err("the store could not be opened".to_owned());
                }
                return Ok((Vec::new(), Some("1 problems, the first: an entry".to_owned())));
            }
            system_certificates()
        });
        let list = TrustList::new().reading_with(read_system);
        // The first session: the store could not be read at all; the session goes on with
        // the built-in list, as before, and nothing is kept.
        let (first, summary) = list.configuration(&[]).unwrap();
        assert_eq!(summary.from_system, 0);
        assert!(summary.system_problem.is_some(), "{summary:?}");
        assert_eq!(list.reads(), 1);
        // The second: read again, and what was read had a problem: not kept either.
        let (second, summary) = list.configuration(&[]).unwrap();
        assert!(summary.system_problem.is_some(), "{summary:?}");
        assert_eq!(list.reads(), 2);
        assert!(!Arc::ptr_eq(&first, &second));
        // The third reads the store whole, and the fourth shares it.
        let (third, summary) = list.configuration(&[]).unwrap();
        assert_eq!(list.reads(), 3);
        let (fourth, _) = list.configuration(&[]).unwrap();
        if summary.system_problem.is_none() {
            assert_eq!(list.reads(), 3);
            assert!(Arc::ptr_eq(&third, &fourth));
        } else {
            // The store of the machine the tests run on has a problem of its own: read again.
            assert_eq!(list.reads(), 4);
        }
    }

    /// Sessions set up at once on a cold start read the store once between them and share
    /// the one list: the lock is held while the store is read.
    #[test]
    fn sessions_set_up_at_once_read_the_store_once_between_them() {
        let list = Arc::new(TrustList::new());
        let threads: Vec<_> = (0..8)
            .map(|_| {
                let list = Arc::clone(&list);
                std::thread::spawn(move || list.configuration(&[]).unwrap().0)
            })
            .collect();
        let lists: Vec<Arc<rustls::ClientConfig>> =
            threads.into_iter().map(|thread| thread.join().unwrap()).collect();
        assert_eq!(list.reads(), 1, "{list:?}");
        assert!(lists.iter().all(|other| Arc::ptr_eq(&lists[0], other)));
    }

    /// What setting up the trust of one session costs on the machine this runs on, and how
    /// much of it is the reading of the system's store: every download sets it up for itself
    /// (docs/reports/phase-5a.md, the measurement of a thousand small files). A measurement: it
    /// asserts nothing.
    #[test]
    #[ignore = "times the set-up of the trusted authorities; run it alone, with --release"]
    fn how_long_the_trust_of_a_session_takes_to_set_up() {
        const TIMES: u32 = 50;
        let each = |started: std::time::Instant| started.elapsed().as_secs_f64() * 1_000.0 / f64::from(TIMES);

        let started = std::time::Instant::now();
        let mut summary = TrustSummary::default();
        for _ in 0..TIMES {
            summary = client_configuration(&[]).unwrap().1;
        }
        let whole = each(started);

        let started = std::time::Instant::now();
        let mut read = 0;
        for _ in 0..TIMES {
            read = system_certificates().unwrap().0.len();
        }
        let of_the_system = each(started);

        println!(
            "--- trust: set up {TIMES} times, {whole:.2} ms each, with {} authorities built in and {} of the {read} \
             entries of the system's store; reading that store alone took {of_the_system:.2} ms each",
            summary.built_in, summary.from_system
        );
    }
}
