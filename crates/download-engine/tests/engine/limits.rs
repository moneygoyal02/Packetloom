//! The speed limits on real transfers (docs/download-engine.md, section 14;
//! docs/phase-6-plan.md, sections 4.4 and 5, subphase 6C): a download under a limit of its
//! own, under the engine's, under the three together; a limit changed in the middle; nothing
//! reserved and nothing waited without one; and the controller shedding the connections a
//! limit does not use. The measurements M1 and M2 of the plan are at the end, run by hand.
//!
//! A limited transfer is judged by its clock: a file of so many bytes under a limit of so many
//! bytes a second takes at least so many seconds, less one burst; and by the fastest second of
//! it, which the download's own numbers give: the highest rate over any window of a second or
//! more, never more than the limit plus a burst.

use std::time::{Duration, Instant};

use download_engine::{Download, EngineConfig, Mode, Outcome, Progress, SharedLimit};
use test_support::{Content, Limits, TestServer};

use crate::adaptive::{adaptive, limited_server};
use crate::common::{KIB, Lab, SPAN, assert_file_is, assert_private, file_server};

const MIB: u64 = 1024 * KIB;

/// A place for a download over `connections` connections, as the segmented tests give one, or
/// over as many as the controller decides (`None`).
fn lab_with(connections: Option<usize>) -> Lab {
    let mut lab = Lab::new();
    lab.config.fixed_connections = connections;
    lab.config.smallest_segment = SPAN;
    lab.config.watch_interval = Duration::from_millis(20);
    lab.config.pool_blocks = 24;
    lab
}

/// What a limited transfer showed: how long it took, and its fastest second, by the download's
/// own numbers, read whenever they changed.
struct Timed {
    finished: download_engine::Finished,
    elapsed: Duration,
    /// The highest rate over any window of a second or more, in bytes a second.
    fastest_second: u64,
}

/// Runs `download` to its end, reading its numbers on the way.
async fn time(mut download: Download) -> Timed {
    let started = Instant::now();
    let mut numbers = download.watch_progress();
    let mut samples: Vec<(Duration, u64)> = vec![(Duration::ZERO, 0)];
    loop {
        tokio::select! {
            event = download.next_event() => {
                if event.is_none() {
                    break;
                }
            }
            changed = numbers.changed() => {
                if changed.is_err() {
                    break;
                }
                let progress: Progress = *numbers.borrow_and_update();
                samples.push((started.elapsed(), progress.bytes));
            }
        }
    }
    let finished = download.finished().await;
    let elapsed = started.elapsed();
    samples.push((elapsed, finished.report.bytes));
    // The fastest second: for each sample, the rate since the last sample at least a second
    // before it. The numbers are published every so many milliseconds, so a window is a
    // second and a little more, and what came in it is spread over its length.
    let mut fastest_second = 0.0_f64;
    for (index, (at, bytes)) in samples.iter().enumerate() {
        let window = samples[..index]
            .iter()
            .rev()
            .find(|(earlier, _)| *at - *earlier >= Duration::from_secs(1));
        if let Some((earlier, earlier_bytes)) = window {
            let rate = bytes.saturating_sub(*earlier_bytes) as f64 / (*at - *earlier).as_secs_f64();
            fastest_second = fastest_second.max(rate);
        }
    }
    Timed {
        finished,
        elapsed,
        fastest_second: fastest_second as u64,
    }
}

/// What a file of `bytes` takes at `rate` bytes a second, at the least: the bytes over the
/// rate, less the burst the limiter allows and a little for the clock.
fn at_least(bytes: u64, rate: u64) -> Duration {
    Duration::from_secs_f64(bytes as f64 / rate as f64 - 0.25)
}

/// The fastest second a transfer under `rate` may have: the rate, the burst the limiter
/// allows, and the piece that was on its way when the second began or ended.
fn fastest_second_allowed(rate: u64) -> u64 {
    rate + rate / 10 + rate / 10
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_download_under_a_limit_of_its_own_takes_no_more_than_the_limit_allows() {
    // 384 KiB at 128 KiB/s: three seconds, on one connection and on eight alike.
    for connections in [1_usize, 8] {
        let content = Content::new(1401 + connections as u64, 384 * KIB);
        let server = file_server(content);
        let lab = lab_with(Some(connections));
        let engine = lab.engine();
        let mut request = lab.request(&server.url("/own.bin"));
        request.speed_limit = Some(128 * KIB);

        let timed = time(engine.start(request)).await;

        let Outcome::Completed(completed) = &timed.finished.outcome else {
            panic!("{:?}", timed.finished.outcome);
        };
        assert_file_is(&completed.path, content);
        assert!(
            timed.elapsed >= at_least(384 * KIB, 128 * KIB),
            "{connections} connections: {:?}",
            timed.elapsed
        );
        assert!(
            timed.elapsed < Duration::from_secs(6),
            "{connections} connections: {:?}",
            timed.elapsed
        );
        assert!(
            timed.fastest_second <= fastest_second_allowed(128 * KIB),
            "{connections} connections: {} bytes a second at the fastest",
            timed.fastest_second
        );
        // The connections waited for the limiter, and for nothing else of the limiter's doing.
        assert!(
            timed.finished.report.limiter_wait >= Duration::from_secs(1),
            "{connections} connections: waited {:?}",
            timed.finished.report.limiter_wait
        );
        assert_eq!(timed.finished.report.retries, 0);
        assert_private(&timed.finished.report, &[&server]);
        assert!(engine.activity().is_at_rest(), "{:?}", engine.activity());
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_limit_of_the_engine_holds_for_all_its_downloads_together() {
    // Two files of 256 KiB under 256 KiB/s for everything: two seconds together, where each
    // alone would take one.
    let first_content = Content::new(1411, 256 * KIB);
    let second_content = Content::new(1412, 256 * KIB);
    let first_server = file_server(first_content);
    let second_server = file_server(second_content);
    let mut lab = lab_with(Some(2));
    lab.config.speed_limit = Some(256 * KIB);
    let engine = lab.engine();
    assert_eq!(engine.speed_limit(), Some(256 * KIB));
    assert_eq!(engine.config().speed_limit, Some(256 * KIB));

    let started = Instant::now();
    let first = engine.start(lab.request(&first_server.url("/first.bin")));
    let second = engine.start(lab.request(&second_server.url("/second.bin")));
    let (first, second) = tokio::join!(time(first), time(second));
    let elapsed = started.elapsed();

    for (timed, content) in [(&first, first_content), (&second, second_content)] {
        let Outcome::Completed(completed) = &timed.finished.outcome else {
            panic!("{:?}", timed.finished.outcome);
        };
        assert_file_is(&completed.path, content);
    }
    assert!(elapsed >= at_least(512 * KIB, 256 * KIB), "{elapsed:?}");
    assert!(elapsed < Duration::from_secs(5), "{elapsed:?}");
    // Both waited: the one bucket paced them both.
    assert!(first.finished.report.limiter_wait > Duration::ZERO);
    assert!(second.finished.report.limiter_wait > Duration::ZERO);

    // Taken away: a third file of the same size comes as fast as the server sends it, and
    // nothing waits for anything.
    engine.set_speed_limit(None);
    assert_eq!(engine.speed_limit(), None);
    let third_content = Content::new(1413, 256 * KIB);
    let third_server = file_server(third_content);
    let third = time(engine.start(lab.request(&third_server.url("/third.bin")))).await;
    let Outcome::Completed(completed) = &third.finished.outcome else {
        panic!("{:?}", third.finished.outcome);
    };
    assert_file_is(&completed.path, third_content);
    assert_eq!(third.finished.report.limiter_wait, Duration::ZERO);
    assert!(third.elapsed < Duration::from_secs(1), "{:?}", third.elapsed);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_lowest_of_the_three_limits_holds() {
    // The engine allows 512 KiB/s, the queue 128 KiB/s, the download itself 256 KiB/s: the
    // queue's holds, and 256 KiB take two seconds.
    let content = Content::new(1421, 256 * KIB);
    let server = file_server(content);
    let mut lab = lab_with(Some(4));
    lab.config.speed_limit = Some(512 * KIB);
    let engine = lab.engine();
    let queue = SharedLimit::new(Some(128 * KIB));
    let mut request = lab.request(&server.url("/three.bin"));
    request.speed_limit = Some(256 * KIB);
    let download = engine.start(request);
    download.set_queue_limit(Some(queue.clone()));

    let timed = time(download).await;

    let Outcome::Completed(completed) = &timed.finished.outcome else {
        panic!("{:?}", timed.finished.outcome);
    };
    assert_file_is(&completed.path, content);
    assert!(
        timed.elapsed >= at_least(256 * KIB, 128 * KIB),
        "{:?}",
        timed.elapsed
    );
    assert!(timed.elapsed < Duration::from_secs(5), "{:?}", timed.elapsed);
    assert!(
        timed.fastest_second <= fastest_second_allowed(128 * KIB),
        "{} bytes a second at the fastest",
        timed.fastest_second
    );
    // The queue's limit is one thing shared: a change of it reaches the download.
    assert_eq!(queue.rate(), Some(128 * KIB));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_limit_changed_in_the_middle_holds_from_the_next_piece() {
    // Under 64 KiB/s a mebibyte would take sixteen seconds. After a second the limit is taken
    // away, and the rest comes at once.
    let content = Content::new(1431, MIB);
    let server = file_server(content);
    let lab = lab_with(Some(1));
    let engine = lab.engine();
    let mut request = lab.request(&server.url("/changed.bin"));
    request.speed_limit = Some(64 * KIB);
    let download = engine.start(request);
    let mut numbers = download.watch_progress();
    // The second is counted from the first bytes the download published, not from its start:
    // the first answer, and the claim of the file with its write of the record before the
    // numbers say `downloading`, can take most of a second on a loaded machine (the first run
    // of `stress` on a macOS runner, with a checkpoint every 25 ms beside three other tests,
    // read 0 bytes a second after the start). Of the mebibyte, a second at this limit is a
    // tenth, so the limit is changed with most of the file still to come.
    let first_bytes = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let bytes = numbers.borrow_and_update().bytes;
            if bytes > 0 {
                break bytes;
            }
            numbers
                .changed()
                .await
                .expect("the download publishes its numbers while it runs");
        }
    })
    .await
    .expect("the first bytes within ten seconds");
    let started = Instant::now();
    tokio::time::sleep(Duration::from_secs(1)).await;
    let after_a_second = numbers.borrow().bytes - first_bytes;
    // A second's worth, a burst, and the piece that was on its way, at the most.
    assert!(
        after_a_second <= 64 * KIB + 2 * 6 * KIB + 7 * KIB,
        "{after_a_second} bytes in the first second (from {first_bytes})"
    );
    assert!(
        after_a_second >= 32 * KIB,
        "{after_a_second} bytes in the first second (from {first_bytes})"
    );

    download.set_speed_limit(None);
    let timed = time(download).await;
    let elapsed = started.elapsed();
    let Outcome::Completed(completed) = &timed.finished.outcome else {
        panic!("{:?}", timed.finished.outcome);
    };
    assert_file_is(&completed.path, content);
    assert!(elapsed < Duration::from_secs(4), "{elapsed:?}");

    // Set while at work, a limit holds from the next piece: a second file under 128 KiB/s
    // from its second half on.
    let second_content = Content::new(1432, 512 * KIB);
    let second_server = file_server(second_content);
    let download = engine.start(lab.request(&second_server.url("/later.bin")));
    download.set_speed_limit(Some(128 * KIB));
    let timed = time(download).await;
    let Outcome::Completed(completed) = &timed.finished.outcome else {
        panic!("{:?}", timed.finished.outcome);
    };
    assert_file_is(&completed.path, second_content);
    assert!(
        timed.fastest_second <= fastest_second_allowed(128 * KIB) + 64 * KIB,
        "{} bytes a second at the fastest",
        timed.fastest_second
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn without_a_limit_nothing_is_reserved_and_nothing_waits() {
    let content = Content::new(1441, 2 * MIB);
    let server = file_server(content);
    let lab = lab_with(Some(4));
    let engine = lab.engine();
    assert_eq!(engine.speed_limit(), None);
    assert_eq!(engine.config().speed_limit, None);

    let timed = time(engine.start(lab.request(&server.url("/free.bin")))).await;

    let Outcome::Completed(completed) = &timed.finished.outcome else {
        panic!("{:?}", timed.finished.outcome);
    };
    assert_file_is(&completed.path, content);
    // Not a moment was spent on the limiter, and no task or timer of it is left: the engine is
    // at rest as it was.
    assert_eq!(timed.finished.report.limiter_wait, Duration::ZERO);
    assert!(engine.activity().is_at_rest(), "{:?}", engine.activity());
    // A mode put in force leaves the limit as it is: none.
    engine.set_mode(Mode::Economy);
    assert_eq!(engine.speed_limit(), None);
    assert_eq!(EngineConfig::for_mode(Mode::Performance).speed_limit, None);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_controller_sheds_the_connections_a_limit_does_not_use() {
    // The server would give 256 KiB/s to each connection, and without a limit the controller
    // would add connections up to the mode's eight (`adaptive.rs`). Under 192 KiB/s for the
    // download, the limit is the slow side: the connections wait for it most of the time, and
    // the controller takes the connections it tried back and adds no more.
    let content = Content::new(1451, 1536 * KIB);
    let server = limited_server(content, Limits::none().per_connection(256 * KIB));
    let lab = adaptive(Mode::Balanced);
    let engine = lab.engine();
    let mut request = lab.request(&server.url("/shed.bin"));
    request.speed_limit = Some(192 * KIB);

    let timed = time(engine.start(request)).await;

    let Outcome::Completed(completed) = &timed.finished.outcome else {
        panic!("{:?}", timed.finished.outcome);
    };
    assert_file_is(&completed.path, content);
    assert!(
        timed.elapsed >= at_least(1536 * KIB, 192 * KIB),
        "{:?}",
        timed.elapsed
    );
    // One connection was tried beside the first, at the most, and the download came down to
    // what serves the limit: never the eight the server would have given.
    assert!(
        timed.finished.report.most_connections <= 2,
        "{} connections under a limit",
        timed.finished.report.most_connections
    );
    assert!(server.peak_connections() <= 2, "{}", server.peak_connections());
    assert!(timed.finished.report.limiter_wait >= Duration::from_secs(3));
    assert_private(&timed.finished.report, &[&server]);
}

// ---------------------------------------------------------------------------------------------
// The measurements of the plan (docs/phase-6-plan.md, section 9), run by hand with
// `--release --ignored --nocapture`: the numbers go to docs/roadmap.md (6C).
// ---------------------------------------------------------------------------------------------

/// A download of `bytes` under `rate`, over `connections` connections, from a server that
/// sends as fast as it can: what rate it came at over the whole, and the most in any second.
async fn measured(rate: u64, connections: usize, bytes: u64, seed: u64) -> (f64, u64, Duration) {
    let content = Content::new(seed, bytes);
    let server = file_server(content);
    let mut lab = lab_with(Some(connections));
    lab.config.block_size = 256 * 1024;
    lab.config.pool_blocks = 64;
    lab.config.write_queue = 16;
    lab.config.spans.longest = 8 * MIB;
    lab.config.spans.shortest = 256 * KIB;
    // The numbers every fifty milliseconds, so that a second is measured as one.
    lab.config.progress_interval = Duration::from_millis(50);
    let engine = lab.engine();
    let mut request = lab.request(&server.url("/measured.bin"));
    request.speed_limit = Some(rate);
    let timed = time(engine.start(request)).await;
    let Outcome::Completed(completed) = &timed.finished.outcome else {
        panic!("{:?}", timed.finished.outcome);
    };
    assert_file_is(&completed.path, content);
    (
        bytes as f64 / timed.elapsed.as_secs_f64(),
        timed.fastest_second,
        timed.elapsed,
    )
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "a measurement, run by hand: thirty seconds for each of eighteen downloads"]
async fn m1_a_limit_holds_within_five_per_cent_over_thirty_seconds() {
    let runs: u64 = std::env::var("DLM_M1_RUNS")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(3);
    let seconds: u64 = std::env::var("DLM_M1_SECONDS")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(30);
    for rate in [MIB, 4 * MIB, 16 * MIB] {
        for connections in [1_usize, 8] {
            let mut rates = Vec::new();
            let mut peaks = Vec::new();
            for run in 0..runs {
                let (came_at, fastest, elapsed) =
                    measured(rate, connections, rate * seconds, 1500 + run).await;
                println!(
                    "M1 {} MiB/s, {connections} connection(s), run {}: {:.1} % of the limit over {:.1} s, the fastest second {:.1} % of the limit",
                    rate / MIB,
                    run + 1,
                    came_at / rate as f64 * 100.0,
                    elapsed.as_secs_f64(),
                    fastest as f64 / rate as f64 * 100.0
                );
                rates.push(came_at / rate as f64 * 100.0);
                peaks.push(fastest as f64 / rate as f64 * 100.0);
            }
            rates.sort_by(f64::total_cmp);
            peaks.sort_by(f64::total_cmp);
            println!(
                "M1 {} MiB/s, {connections} connection(s): median {:.1} % (range {:.1} to {:.1}); the fastest second: median {:.1} % (range {:.1} to {:.1})",
                rate / MIB,
                rates[rates.len() / 2],
                rates[0],
                rates[rates.len() - 1],
                peaks[peaks.len() / 2],
                peaks[0],
                peaks[peaks.len() - 1]
            );
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "a measurement, run by hand: thirty seconds for each of three rounds"]
async fn m2_four_downloads_under_one_limit_share_it_within_a_band() {
    let runs: u64 = std::env::var("DLM_M2_RUNS")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(3);
    let seconds: u64 = std::env::var("DLM_M2_SECONDS")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(30);
    let rate = 4 * MIB;
    for run in 0..runs {
        let mut lab = lab_with(Some(4));
        lab.config.block_size = 256 * 1024;
        lab.config.pool_blocks = 64;
        lab.config.write_queue = 16;
        lab.config.spans.longest = 8 * MIB;
        lab.config.spans.shortest = 256 * KIB;
        lab.config.speed_limit = Some(rate);
        let engine = lab.engine();
        // Four files, each large enough to outlast the window: what each had after the window
        // is its share.
        let contents: Vec<(Content, TestServer)> = (0..4)
            .map(|number| {
                let content = Content::new(1600 + run * 4 + number, rate * seconds);
                let server = file_server(content);
                (content, server)
            })
            .collect();
        let downloads: Vec<Download> = contents
            .iter()
            .enumerate()
            .map(|(number, (_, server))| {
                engine.start(lab.request(&server.url(&format!("/four-{number}.bin"))))
            })
            .collect();
        let started = Instant::now();
        tokio::time::sleep(Duration::from_secs(seconds)).await;
        let shares: Vec<u64> = downloads
            .iter()
            .map(|download| download.progress().bytes)
            .collect();
        let elapsed = started.elapsed();
        for download in &downloads {
            download.stop();
        }
        for download in downloads {
            let _ = download.finished().await;
        }
        let total: u64 = shares.iter().sum();
        let quarter = total as f64 / 4.0;
        let deviations: Vec<String> = shares
            .iter()
            .map(|share| format!("{:+.1} %", (*share as f64 / quarter - 1.0) * 100.0))
            .collect();
        println!(
            "M2 run {}: {:.1} % of the limit together over {:.1} s; each from a quarter: {}",
            run + 1,
            total as f64 / elapsed.as_secs_f64() / rate as f64 * 100.0,
            elapsed.as_secs_f64(),
            deviations.join(", ")
        );
    }
}
