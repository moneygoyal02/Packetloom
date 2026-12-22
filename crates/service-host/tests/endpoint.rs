//! The endpoint of the engine process, exercised with a host in a temporary folder: the two
//! doors, the sessions over them, the rate of the browser's door, and the engine's lifetime
//! (Phase 7, subphase 7B; docs/phase-7-plan.md, sections 4.2 and 4.3).

// Test helpers outside `#[test]` functions may unwrap: a failure there should fail the test.
#![allow(clippy::unwrap_used)]

use std::path::Path;
use std::sync::mpsc as std_mpsc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use ipc_protocol::{ErrorCode, EventEnvelope, RequestEnvelope, ResponseEnvelope, event, method};
use platform_services::endpoint::{EndpointNames, endpoint_names, run_suffix};
use platform_services::{AppIdentity, AppPaths, paths};
use serde_json::{Value, json};
use service_host::endpoint::{self, Doors, Ended, Policy, RemoteClient};
use service_host::{EngineClient, HostConfig, ServiceHost};
use tokio::sync::{mpsc, oneshot};

fn paths_in(folder: &Path) -> AppPaths {
    let identity = AppIdentity::new("test.app").unwrap();
    paths::layout_xdg(
        &folder.join("data"),
        &folder.join("state"),
        &folder.join("cache"),
        &identity,
    )
}

fn start_in(folder: &Path) -> ServiceHost {
    let mut config = HostConfig::new(paths_in(folder));
    config.cloud_sync_roots.clear();
    config.worker_threads = 2;
    ServiceHost::start(config).unwrap()
}

/// Names of this test's own, apart from any engine of the user.
fn names_for(folder: &Path) -> EndpointNames {
    endpoint_names("test.packetloom.endpoint", Some(&run_suffix(folder))).unwrap()
}

/// An engine served at its doors on a thread of its own, as the engine process serves it.
struct Served {
    names: EndpointNames,
    /// Completes the signal the serving waits for.
    signal: Option<oneshot::Sender<()>>,
    serving: Option<JoinHandle<Result<Ended, endpoint::ServeError>>>,
}

impl Served {
    fn start(folder: &Path, policy: Policy) -> Self {
        let host = start_in(folder);
        let names = names_for(folder);
        let (send_signal, signal) = oneshot::channel::<()>();
        let (bound, is_bound) = std_mpsc::channel();
        let door_names = names.clone();
        let serving = std::thread::spawn(move || {
            // The doors are bound on the runtime that drives them, as the engine process
            // binds them.
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            let how = runtime.block_on(async {
                let doors = Doors::bind(&door_names).unwrap();
                bound.send(()).unwrap();
                endpoint::serve(&host, doors, policy, async move {
                    let _ = signal.await;
                })
                .await
            });
            drop(runtime);
            host.shutdown();
            how
        });
        is_bound.recv_timeout(Duration::from_secs(10)).unwrap();
        Self {
            names,
            signal: Some(send_signal),
            serving: Some(serving),
        }
    }

    fn signal(&mut self) {
        if let Some(signal) = self.signal.take() {
            let _ = signal.send(());
        }
    }

    /// Waits for the serving to end, and says how it did.
    fn ended(&mut self) -> Ended {
        self.serving.take().unwrap().join().unwrap().unwrap()
    }

    /// Whether the engine still serves its doors, asked without a connection, which would
    /// count as a client.
    fn is_serving(&self) -> bool {
        self.serving
            .as_ref()
            .is_some_and(|serving| !serving.is_finished())
    }
}

/// Drives client futures on a runtime of the test's own, separate from the engine's.
fn client_runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
}

async fn call(client: &RemoteClient, id: u64, method_name: &str, params: Value) -> ResponseEnvelope {
    client
        .request(RequestEnvelope::new(id, method_name, params))
        .await
}

async fn hello_as(client: &RemoteClient, role: &str) -> ResponseEnvelope {
    let params = json!({ "protocols": [1], "client": { "role": role, "name": "test", "version": "0" } });
    call(client, 1, method::ENGINE_HELLO, params).await
}

fn error_code(response: &ResponseEnvelope) -> ErrorCode {
    assert!(!response.ok, "expected a failure, got {response:?}");
    response.error.as_ref().unwrap().code
}

async fn next_event(events: &mut mpsc::Receiver<EventEnvelope>) -> Option<EventEnvelope> {
    tokio::time::timeout(Duration::from_secs(5), events.recv())
        .await
        .ok()
        .flatten()
}

/// Connects to a door, trying again for a moment: the doors are bound before the serving
/// begins, so a client that comes at once is served, but a runtime that starts slowly is
/// given its time.
async fn connect_to(name: &str) -> RemoteClient {
    let patience = Instant::now() + Duration::from_secs(10);
    loop {
        match RemoteClient::connect(name).await {
            Ok(client) => return client,
            Err(error) => {
                assert!(Instant::now() < patience, "{name}: {error}");
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        }
    }
}

#[test]
fn the_main_door_serves_sessions_with_the_role_they_ask_for_and_events_between_them() {
    let folder = test_support::scratch_dir();
    let mut served = Served::start(folder.path(), Policy::default());
    let names = served.names.clone();
    let runtime = client_runtime();
    runtime.block_on(async {
        let first = connect_to(&names.main).await;
        let greeted = hello_as(&first, "ui").await;
        assert!(greeted.ok, "{greeted:?}");
        assert_eq!(greeted.result.as_ref().unwrap()["role"], "ui");
        // A second session of the same door, with the other role the door gives.
        let second = connect_to(&names.main).await;
        assert!(hello_as(&second, "cli").await.ok);
        // The role of the bridge is not had by asking at this door.
        let third = connect_to(&names.main).await;
        assert_eq!(
            error_code(&hello_as(&third, "browser").await),
            ErrorCode::BadRequest
        );

        // The engine answers what the shell asks it, with the paths of this folder.
        let info = call(&first, 2, method::ENGINE_INFO, Value::Null).await;
        assert!(info.ok, "{info:?}");
        assert_eq!(
            info.result.unwrap()["paths"]["data_dir"],
            paths_in(folder.path()).data_dir.to_str().unwrap()
        );

        // Events reach the session that subscribed: a change made by the other.
        let mut events = first.take_events().unwrap();
        assert!(first.take_events().is_none());
        let subscribed = call(
            &first,
            3,
            method::EVENTS_SUBSCRIBE,
            json!({ "topics": ["settings"] }),
        )
        .await;
        assert!(subscribed.ok, "{subscribed:?}");
        let changed = call(
            &second,
            2,
            method::SETTINGS_SET,
            json!({ "general": { "theme": "dark" } }),
        )
        .await;
        assert!(changed.ok, "{changed:?}");
        let announced = next_event(&mut events).await.unwrap();
        assert_eq!(announced.event, event::SETTINGS_CHANGED);
        assert_eq!(announced.data["general"]["theme"], "dark");

        // Many requests at once come back each with its own number.
        let second = std::sync::Arc::new(second);
        let mut asked = tokio::task::JoinSet::new();
        for id in 10..60 {
            let client = std::sync::Arc::clone(&second);
            asked.spawn(async move { call(&client, id, method::SETTINGS_GET, Value::Null).await });
        }
        let mut answered = Vec::new();
        while let Some(answer) = asked.join_next().await {
            let answer = answer.unwrap();
            assert!(answer.ok, "{answer:?}");
            answered.push(answer.id);
        }
        answered.sort_unstable();
        assert_eq!(answered, (10..60).collect::<Vec<u64>>());

        // A client that asks for the engine to shut down ends the serving; every session hears
        // that the engine has ended.
        let shut = call(&first, 4, method::ENGINE_SHUTDOWN, json!({ "mode": "pause_all" })).await;
        assert!(shut.ok, "{shut:?}");
        assert!(next_event(&mut events).await.is_none());
        let mut gone = first.gone();
        tokio::time::timeout(Duration::from_secs(10), gone.wait_for(|gone| *gone))
            .await
            .expect("the connection ends when the engine has")
            .unwrap();
        assert!(first.is_gone());
        assert_eq!(
            error_code(&call(&second, 99, method::SETTINGS_GET, Value::Null).await),
            ErrorCode::EngineUnavailable
        );
    });
    assert_eq!(served.ended(), Ended::ShutDown);
    // Nothing serves the names once the engine has ended.
    runtime.block_on(async {
        assert!(RemoteClient::connect(&names.main).await.is_err());
        assert!(RemoteClient::connect(&names.browser).await.is_err());
    });
}

#[test]
fn the_browsers_door_gives_the_role_browser_and_no_other_and_holds_its_rate_across_connections() {
    let folder = test_support::scratch_dir();
    let mut served = Served::start(folder.path(), Policy::default());
    let names = served.names.clone();
    let runtime = client_runtime();
    runtime.block_on(async {
        // The role comes by the way in: asking for another is refused, whichever it is.
        let shell = connect_to(&names.browser).await;
        for other in ["ui", "cli"] {
            let refused = hello_as(&shell, other).await;
            assert_eq!(error_code(&refused), ErrorCode::BadRequest, "{other}");
            assert_eq!(
                refused.error.unwrap().message,
                "client.role must be browser on this connection"
            );
        }
        let bridge = connect_to(&names.browser).await;
        let greeted = hello_as(&bridge, "browser").await;
        assert!(greeted.ok, "{greeted:?}");
        assert_eq!(greeted.result.unwrap()["role"], "browser");
        // What the bridge may not ask is refused by its role, as at every door.
        assert_eq!(
            error_code(&call(&bridge, 2, method::ENGINE_INFO, Value::Null).await),
            ErrorCode::ForbiddenForRole
        );

        // The rate: the burst is taken from every connection of the door together, one
        // message a connection as the bridge sends them. The handshake is not a message.
        let mut taken = 1;
        let mut refused_at = None;
        for attempt in 0..(endpoint::BROWSER_BURST + 5) {
            let one = connect_to(&names.browser).await;
            assert!(hello_as(&one, "browser").await.ok);
            let answer = call(&one, 2, method::ENGINE_INFO, Value::Null).await;
            match error_code(&answer) {
                // Refused by the role, which is judged after the rate: the message counted.
                ErrorCode::ForbiddenForRole => taken += 1,
                ErrorCode::BadRequest => {
                    assert!(
                        answer.error.as_ref().unwrap().message.contains("a minute"),
                        "{answer:?}"
                    );
                    // The connection is closed with the refusal.
                    assert_eq!(
                        error_code(&call(&one, 3, method::ENGINE_INFO, Value::Null).await),
                        ErrorCode::EngineUnavailable
                    );
                    refused_at = Some(attempt);
                    break;
                }
                other => panic!("{other:?}: {answer:?}"),
            }
        }
        assert_eq!(
            taken,
            endpoint::BROWSER_BURST,
            "messages taken before the rate refused one"
        );
        assert!(refused_at.is_some());
        // The first session of the door is still served: the refusal closed only its own
        // connection, and a message is let through again as the bucket fills.
        tokio::time::sleep(Duration::from_millis(250)).await;
        assert_eq!(
            error_code(&call(&bridge, 3, method::ENGINE_INFO, Value::Null).await),
            ErrorCode::ForbiddenForRole
        );
        drop(shell);
        drop(bridge);
    });
    served.signal();
    assert_eq!(served.ended(), Ended::Signalled);
}

#[test]
fn the_engine_ends_by_itself_when_nobody_is_connected_and_nothing_is_to_be_done_for_the_grace() {
    let folder = test_support::scratch_dir();
    let policy = Policy {
        grace: Duration::from_millis(600),
        ends_when_idle: true,
        ..Policy::default()
    };
    let began = Instant::now();
    let mut served = Served::start(folder.path(), policy);
    let names = served.names.clone();
    let runtime = client_runtime();
    runtime.block_on(async {
        // A client that is connected keeps the engine, however long, with nothing to do.
        let client = connect_to(&names.main).await;
        assert!(hello_as(&client, "ui").await.ok);
        tokio::time::sleep(Duration::from_millis(1500)).await;
        let still_there = call(&client, 2, method::ENGINE_INFO, Value::Null).await;
        assert!(still_there.ok, "{still_there:?}");
        // A client that leaves and comes back within the grace finds its engine.
        drop(client);
        tokio::time::sleep(Duration::from_millis(200)).await;
        let again = connect_to(&names.main).await;
        assert!(hello_as(&again, "ui").await.ok);
        tokio::time::sleep(Duration::from_millis(800)).await;
        assert!(call(&again, 2, method::ENGINE_INFO, Value::Null).await.ok);
        drop(again);
    });
    // A connection is closed when the runtime lets go of the task that reads it, which a
    // runtime that runs does at once; this one is not driven any more, and is let go of.
    drop(runtime);
    // With nobody connected, the engine ends after the grace, and not before. Meanwhile a
    // client whose handshake is refused, every fifth of a second for longer than the grace, as
    // the shell of another protocol asks again (docs/roadmap.md, D123): it counts as nobody,
    // and does not begin the grace anew. Once the engine has ended, nothing answers.
    let left_at = Instant::now();
    let runtime = client_runtime();
    let refused_count = runtime.block_on(async {
        let mut refused_count = 0;
        for _ in 0..10 {
            let Ok(refused) = RemoteClient::connect(&names.main).await else {
                break;
            };
            let of_another_protocol =
                json!({ "protocols": [999], "client": { "role": "ui", "name": "test", "version": "0" } });
            let answer = call(&refused, 1, method::ENGINE_HELLO, of_another_protocol).await;
            if answer.ok {
                panic!("a handshake of another protocol was taken: {answer:?}");
            }
            refused_count += 1;
            drop(refused);
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        refused_count
    });
    drop(runtime);
    assert_eq!(served.ended(), Ended::Idle);
    let waited = left_at.elapsed();
    assert!(waited >= Duration::from_millis(500), "{waited:?}");
    // The first refusal came while the engine was still there; the tenth, a fifth of a second
    // short of two seconds, found it gone. Had the refusals counted, every one of the ten
    // would have been answered, and the engine would have ended the grace after the last.
    assert!(refused_count >= 1, "{refused_count}");
    assert!(refused_count < 10, "{refused_count} refused, {waited:?}");
    assert!(
        waited < Duration::from_secs(4),
        "{waited:?}, {refused_count} refused"
    );
    assert!(began.elapsed() < Duration::from_secs(30), "{:?}", began.elapsed());
}

#[test]
fn a_download_at_work_keeps_the_engine_with_nobody_connected_and_it_ends_when_the_download_has() {
    use test_support::{Content, FileResource, Limits, Options, TestServer};

    let folder = test_support::scratch_dir();
    // A file of 2 MiB at 128 KiB/s a connection: seconds of work for the engine, however many
    // connections it opens, against a grace of a fifth of a second.
    let content = Content::new(7171, 2 * 1024 * 1024);
    let file = FileResource::new(content);
    let server = TestServer::start_with(
        Options::new().limits(Limits::none().per_connection(128 * 1024)),
        move |request| file.respond(request),
    );
    let destination = folder.path().join("downloads");
    std::fs::create_dir_all(&destination).unwrap();
    let policy = Policy {
        grace: Duration::from_millis(200),
        ends_when_idle: true,
        ..Policy::default()
    };
    let mut served = Served::start(folder.path(), policy);
    let names = served.names.clone();
    let runtime = client_runtime();
    runtime.block_on(async {
        let client = connect_to(&names.main).await;
        assert!(hello_as(&client, "ui").await.ok);
        let direct = json!({ "engine": { "proxy": { "kind": "none" } } });
        assert!(call(&client, 2, method::SETTINGS_SET, direct).await.ok);
        let added = call(
            &client,
            3,
            method::DOWNLOADS_ADD,
            json!({ "url": server.url("/slow.bin"), "options": { "folder": destination } }),
        )
        .await;
        assert!(added.ok, "{added:?}");
        drop(client);
    });
    drop(runtime);
    let left_at = Instant::now();
    // Nobody is connected, and the download is at work: the engine stays, for many a grace.
    let whole = destination.join("slow.bin");
    while !whole.exists() && left_at.elapsed() < Duration::from_millis(1200) {
        assert!(
            served.is_serving(),
            "the engine ended {:?} after the last client had left, with a download at work",
            left_at.elapsed()
        );
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(
        !whole.exists(),
        "the download was complete before the engine could be seen to keep it"
    );
    // The download completes without anybody, and the engine ends by itself after it.
    let patience = Instant::now() + Duration::from_secs(60);
    while !whole.exists() {
        assert!(Instant::now() < patience, "the download did not complete");
        assert!(served.is_serving(), "the engine ended before the download had");
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(std::fs::read(&whole).unwrap(), content.to_vec());
    assert_eq!(served.ended(), Ended::Idle);
}

#[test]
fn a_client_that_does_not_shake_hands_in_time_is_let_go_of_and_one_that_does_is_kept() {
    let folder = test_support::scratch_dir();
    let policy = Policy {
        grace: Duration::from_secs(60),
        ends_when_idle: false,
        handshake: Duration::from_millis(400),
    };
    let mut served = Served::start(folder.path(), policy);
    let names = served.names.clone();
    let runtime = client_runtime();
    runtime.block_on(async {
        // A client that connects and says nothing holds its session for the patience of the
        // handshake and no longer: a session that cannot ask for anything is not kept open.
        let silent = connect_to(&names.main).await;
        let mut gone = silent.gone();
        let let_go = tokio::time::timeout(Duration::from_secs(5), gone.wait_for(|gone| *gone)).await;
        assert!(let_go.is_ok(), "the silent client was not let go of");
        assert!(silent.is_gone());
        assert_eq!(
            error_code(&hello_as(&silent, "ui").await),
            ErrorCode::EngineUnavailable
        );
        // The same for one the engine refused that stays: a handshake of another protocol is
        // no handshake.
        let refused = connect_to(&names.main).await;
        let of_another_protocol =
            json!({ "protocols": [999], "client": { "role": "ui", "name": "test", "version": "0" } });
        assert_eq!(
            error_code(&call(&refused, 1, method::ENGINE_HELLO, of_another_protocol).await),
            ErrorCode::ProtocolUnsupported
        );
        let mut gone = refused.gone();
        assert!(
            tokio::time::timeout(Duration::from_secs(5), gone.wait_for(|gone| *gone))
                .await
                .is_ok(),
            "the refused client was not let go of"
        );
        // One that shook hands in time is kept beyond the patience, however quiet it is.
        let client = connect_to(&names.main).await;
        assert!(hello_as(&client, "ui").await.ok);
        tokio::time::sleep(Duration::from_millis(900)).await;
        assert!(!client.is_gone());
        assert!(call(&client, 2, method::ENGINE_INFO, Value::Null).await.ok);
        drop(client);
    });
    drop(runtime);
    served.signal();
    assert_eq!(served.ended(), Ended::Signalled);
}

#[test]
fn a_door_holds_so_many_clients_without_a_handshake_and_closes_the_next_as_it_comes() {
    let folder = test_support::scratch_dir();
    let policy = Policy {
        grace: Duration::from_secs(60),
        ends_when_idle: false,
        handshake: Duration::from_millis(1500),
    };
    let mut served = Served::start(folder.path(), policy);
    let names = served.names.clone();
    let runtime = client_runtime();
    runtime.block_on(async {
        // As many silent clients as the door holds, every one of them kept.
        let mut silent = Vec::new();
        for _ in 0..endpoint::WITHOUT_A_HANDSHAKE_MOST {
            silent.push(connect_to(&names.browser).await);
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert!(silent.iter().all(|client| !client.is_gone()));
        // The next is closed as it comes, long before the patience of the handshake; and the
        // other door is not touched by it.
        let one_too_many = connect_to(&names.browser).await;
        let mut gone = one_too_many.gone();
        let closed_at = Instant::now();
        assert!(
            tokio::time::timeout(Duration::from_millis(1000), gone.wait_for(|gone| *gone))
                .await
                .is_ok(),
            "the connection beyond the most was not closed"
        );
        assert!(closed_at.elapsed() < Duration::from_millis(1000));
        let at_the_other_door = connect_to(&names.main).await;
        assert!(hello_as(&at_the_other_door, "ui").await.ok);
        // Once the silent ones are let go of, by the patience of the handshake, the door takes
        // clients again, and one that shakes hands is kept.
        for client in &silent {
            let mut gone = client.gone();
            assert!(
                tokio::time::timeout(Duration::from_secs(5), gone.wait_for(|gone| *gone))
                    .await
                    .is_ok(),
                "a silent client was not let go of"
            );
        }
        let taken = connect_to(&names.browser).await;
        assert!(hello_as(&taken, "browser").await.ok);
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert!(!taken.is_gone());
        drop(taken);
        drop(at_the_other_door);
        drop(silent);
    });
    drop(runtime);
    served.signal();
    assert_eq!(served.ended(), Ended::Signalled);
}

#[test]
fn a_frame_that_is_no_request_is_answered_and_the_session_goes_on() {
    let folder = test_support::scratch_dir();
    let mut served = Served::start(folder.path(), Policy::default());
    let names = served.names.clone();
    let runtime = client_runtime();
    runtime.block_on(async {
        let connection = platform_services::endpoint::connect(&names.main).await.unwrap();
        connection.write_frame(b"not json").await.unwrap();
        let answer: Value = serde_json::from_slice(&connection.read_frame().await.unwrap().unwrap()).unwrap();
        assert_eq!(answer["id"], 0);
        assert_eq!(answer["error"]["code"], "bad_request");
        connection
            .write_frame(br#"{"v":1,"id":5,"method":"engine.info","extra":true}"#)
            .await
            .unwrap();
        let answer: Value = serde_json::from_slice(&connection.read_frame().await.unwrap().unwrap()).unwrap();
        assert_eq!(answer["id"], 5);
        assert_eq!(answer["error"]["code"], "bad_request");
        // The session is still served after both.
        connection
            .write_frame(br#"{"v":1,"id":6,"method":"engine.hello","params":{"protocols":[1],"client":{"role":"cli","name":"t","version":"0"}}}"#)
            .await
            .unwrap();
        let answer: Value = serde_json::from_slice(&connection.read_frame().await.unwrap().unwrap()).unwrap();
        assert_eq!(answer["id"], 6);
        assert_eq!(answer["ok"], true, "{answer}");
    });
    served.signal();
    assert_eq!(served.ended(), Ended::Signalled);
}

#[test]
fn a_second_engine_on_the_same_names_is_refused_at_the_door() {
    let folder = test_support::scratch_dir();
    let mut served = Served::start(folder.path(), Policy::default());
    let names = served.names.clone();
    let runtime = client_runtime();
    runtime.block_on(async {
        assert!(Doors::bind(&names).is_err());
    });
    served.signal();
    assert_eq!(served.ended(), Ended::Signalled);
    // The names are free again.
    runtime.block_on(async {
        let doors = Doors::bind(&names);
        assert!(doors.is_ok());
    });
}
