//! `packetloom-engine run`: the engine of the desktop program as a process of its own, the
//! download service on the program's own folders, served at the local endpoint (Phase 7,
//! subphase 7B; docs/phase-7-plan.md, section 4.3; docs/api.md, section 1.2; docs/roadmap.md,
//! D116 and D117).
//!
//! What `serve` does on two streams of lines for the program that started it, this does at the
//! endpoint for every program of the user's: the shell, the command-line client and the
//! browser's bridge. Its folders are the desktop program's, laid out by the same rule, so that
//! the shell and the engine it starts agree on them without a word: with `--folders`, as a
//! run of the tests is given it, everything below that folder, and the endpoint named for it;
//! without, the folders the system keeps for the application, and the user's endpoint. Its
//! log is `logs/engine.log`, beside the shell's own.
//!
//! It holds the lock of the data folder for as long as it lives: a second engine on the same
//! folder ends at once, as does one whose endpoint is served already. It ends in order when a
//! client asks it to, when a signal of the session says so, and by itself when nobody is
//! connected and nothing is to be done ([`service_host::endpoint`]).

use std::path::{Path, PathBuf};

use ipc_protocol::brand;
use platform_services::browsers::{Host, Places, Registrar};
use platform_services::endpoint::{EndpointNames, endpoint_names, run_suffix};
use platform_services::{AppIdentity, AppPaths, cloud, paths};
use service_host::browsers::Browsers;
use service_host::endpoint::{self, Doors, Policy};
use service_host::{HostConfig, ServiceHost, logging};

use crate::run::{EXIT_COMPLETED, EXIT_FAILED};

/// The file of the engine's log in the folder of the logs, beside the shell's.
const LOG_FILE_NAME: &str = "engine.log";

/// The folder for downloads below a folder that a run was given, as the desktop program lays
/// it out (`apps/desktop/src-tauri/src/folders.rs`).
const DOWNLOADS_BELOW_A_GIVEN_FOLDER: &str = "downloads";

/// The folders of one engine process, and the names of its doors.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layout {
    pub paths: AppPaths,
    /// The folder the interface proposes for downloads, said in `engine.info`.
    pub downloads: Option<PathBuf>,
    pub names: EndpointNames,
    /// Whether the folders are the user's own, where a first start from a place registers the
    /// bridge with the browsers (`registering::register_at_first_start`; Phase 12, subphase
    /// 12D): a run that keeps to a folder of its own registers nothing.
    pub of_the_user: bool,
}

/// The layout of a run that keeps to `folders`, or of an ordinary run of the user's, exactly
/// as the desktop program lays its own out.
///
/// # Errors
///
/// If the system names no folders for the user, or the endpoint cannot be named.
pub fn layout(folders: Option<&Path>) -> Result<Layout, String> {
    match folders {
        Some(root) => {
            // Named in full: the engine says where its folders are, and a folder that a cloud
            // client synchronises is told by its whole path. The suffix of the endpoint is of
            // the folder as it was given, which is how the shell names it too.
            let names = endpoint_names(brand::IDENTIFIER, Some(&run_suffix(root)))
                .map_err(|error| format!("the endpoint could not be named: {error}"))?;
            let root = std::path::absolute(root).unwrap_or_else(|_| root.to_path_buf());
            Ok(Layout {
                paths: paths::layout_below(&root),
                downloads: Some(root.join(DOWNLOADS_BELOW_A_GIVEN_FOLDER)),
                names,
                of_the_user: false,
            })
        }
        None => {
            let identity = AppIdentity::new(brand::IDENTIFIER)
                .map_err(|error| format!("the application identifier is not usable: {error}"))?;
            let paths = AppPaths::resolve(&identity)
                .map_err(|error| format!("the application folders could not be found: {error}"))?;
            let names = endpoint_names(brand::IDENTIFIER, None)
                .map_err(|error| format!("the endpoint could not be named: {error}"))?;
            Ok(Layout {
                paths,
                downloads: platform_services::user_downloads_dir(),
                names,
                of_the_user: true,
            })
        }
    }
}

/// The folder of the application's data in which the host manifests of the browsers are kept
/// on Windows (docs/phase-7-plan.md, section 4.9).
const MANIFESTS_FOLDER: &str = "browsers";

/// The folder that holds the unpacked packages of the extension, where a copy of the application
/// has them: beside the programs, or where a bundle keeps its resources (`extensions_folder`).
const EXTENSIONS_FOLDER: &str = "extensions";

/// Where the unpacked packages of the extension are, for the programs in `program_folder`
/// (Phase 12, subphase 12B; docs/phase-12-plan.md, section 4.2): beside the programs, as a build
/// and the installer of Windows leave them; in `Contents/Resources` of a bundle of macOS, whose
/// programs sit in `Contents/MacOS`; in `lib/Packetloom` beside the `bin` of a package of Linux,
/// named by the product as Tauri's `.deb` and AppImage name it (`/usr/lib/Packetloom/extensions`
/// for programs in `/usr/bin`, and the same below the `usr` of an AppImage; Linux tells the two
/// cases apart), or in `lib/packetloom`, named by the program as a package of another maker may
/// name it. The first of them that is a folder; none, and the page is told of none.
pub fn extensions_folder(program_folder: &Path) -> Option<PathBuf> {
    extensions_candidates(program_folder)
        .into_iter()
        .find(|folder| folder.is_dir())
}

/// The places `extensions_folder` looks, in their order, for programs in `program_folder`.
fn extensions_candidates(program_folder: &Path) -> Vec<PathBuf> {
    let name_of = |folder: &Path| {
        folder
            .file_name()
            .and_then(|name| name.to_str())
            .map(str::to_owned)
    };
    let mut candidates = vec![program_folder.join(EXTENSIONS_FOLDER)];
    let last = name_of(program_folder);
    if let Some(parent) = program_folder.parent() {
        if last.as_deref() == Some("MacOS") && name_of(parent).as_deref() == Some("Contents") {
            candidates.push(parent.join("Resources").join(EXTENSIONS_FOLDER));
        }
        if last.as_deref() == Some("bin") {
            for name in [brand::PRODUCT_NAME, brand::SHELL_PROGRAM] {
                candidates.push(parent.join("lib").join(name).join(EXTENSIONS_FOLDER));
            }
        }
    }
    candidates
}

/// What an engine whose program is `program` registers with the browsers of the user, on
/// request (Phase 7, subphase 7F): the bridge beside it, for the extension the bridge itself
/// was built for and for no other, with its manifests below `data_dir`. Whether the bridge is
/// there is asked when a registration is: an engine that has none beside it says so.
pub fn browsers_beside(program: &Path, data_dir: &Path) -> Option<Browsers> {
    let folder = program.parent()?;
    let bridge = folder.join(format!(
        "{}{}",
        brand::BRIDGE_PROGRAM,
        std::env::consts::EXE_SUFFIX
    ));
    let host = Host {
        name: brand::HOST_NAME.to_owned(),
        description: format!(
            "{}: takes the downloads a browser hands over",
            brand::PRODUCT_NAME
        ),
        program: bridge,
        chromium_origins: vec![brand::EXTENSION_ORIGIN_CHROMIUM.to_owned()],
        firefox_ids: vec![brand::EXTENSION_ID_FIREFOX.to_owned()],
    };
    let registrar = Registrar::new(host, Places::of_the_user(data_dir.join(MANIFESTS_FOLDER))).ok()?;
    Some(Browsers {
        registrar,
        extensions: extensions_folder(folder),
    })
}

/// Runs the engine process on the folders of `folders`, or of the user, until it ends.
/// Returns the exit code of the program.
///
/// It blocks the thread that calls it, which must not be one of a runtime: the service has its
/// own, and the endpoint is driven on one of this function's.
pub fn run(folders: Option<&Path>) -> u8 {
    let layout = match layout(folders) {
        Ok(layout) => layout,
        Err(why) => {
            eprintln!("packetloom-engine: {why}");
            return EXIT_FAILED;
        }
    };
    run_on(layout, cloud::cloud_sync_roots(), Policy::default())
}

/// [`run`] on a layout, told which folders a cloud client synchronises and how its lifetime
/// is decided.
pub fn run_on(layout: Layout, cloud_sync_roots: Vec<PathBuf>, policy: Policy) -> u8 {
    let Layout {
        paths,
        downloads,
        names,
        of_the_user,
    } = layout;
    // Asked here as well as by the host, which asks before it makes anything: the log is begun
    // before the host is, and nothing is to be made in a folder that is refused.
    if cloud::is_inside_any(&paths.data_dir, &cloud_sync_roots) {
        eprintln!(
            "packetloom-engine: {}",
            service_host::HostError::DataFolderIsSynchronised(paths.data_dir)
        );
        return EXIT_FAILED;
    }
    // The log of the engine, beside the shell's and under a name of its own: two programs do
    // not write one file. It is begun first, so that it holds what the start finds. Where it
    // cannot be begun, the engine runs without.
    let _log = match logging::init_as(&paths.logs_dir, LOG_FILE_NAME) {
        Ok(log) => Some(log),
        Err(error) => {
            eprintln!("packetloom-engine: the log could not be begun: {error}");
            None
        }
    };
    tracing::info!(
        version = env!("CARGO_PKG_VERSION"),
        process = std::process::id(),
        "the engine process starts"
    );
    let mut config = HostConfig::new(paths);
    config.cloud_sync_roots = cloud_sync_roots;
    config.downloads_dir = downloads;
    config.browsers = std::env::current_exe()
        .ok()
        .and_then(|program| browsers_beside(&program, &config.paths.data_dir));
    // The registrar of the first start, kept aside: the host takes the configuration.
    let first_start = of_the_user
        .then(|| {
            config
                .browsers
                .as_ref()
                .map(|browsers| browsers.registrar.clone())
        })
        .flatten();
    let data_dir = config.paths.data_dir.clone();
    let host = match ServiceHost::start(config) {
        Ok(host) => host,
        Err(error) => {
            // Another engine holds the folder, or the folder or its database cannot be used.
            tracing::error!(%error, "the engine could not start");
            eprintln!("packetloom-engine: the service could not be started: {error}");
            return EXIT_FAILED;
        }
    };
    // The first start from this place on the user's own folders registers the bridge with the
    // browsers it finds (Phase 12, subphase 12D; D174): once per data folder and bridge, after
    // the host made the folder and holds it, so that a second engine on the same folder, which
    // ends at once above, registers nothing.
    if let Some(registrar) = first_start {
        let first = crate::registering::register_at_first_start(&registrar, &data_dir);
        if !first.done_before {
            tracing::info!(
                registered = ?first.registered,
                skipped = ?first.skipped,
                failed = ?first.failed,
                bridge = %registrar.program().display(),
                "the first start from this place: the bridge registered with the browsers found"
            );
        }
    }
    // The endpoint is driven on a runtime of this thread's: one thread serves the doors, and
    // what is heavy is the engine's own runtime's.
    let runtime = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
        Ok(runtime) => runtime,
        Err(error) => {
            tracing::error!(%error, "the runtime of the endpoint could not be started");
            eprintln!("packetloom-engine: the runtime could not be started: {error}");
            host.shutdown();
            return EXIT_FAILED;
        }
    };
    let served = runtime.block_on(async {
        let doors = match Doors::bind(&names) {
            Ok(doors) => doors,
            Err(error) => {
                tracing::error!(%error, "the endpoint could not be bound");
                eprintln!("packetloom-engine: the endpoint could not be bound: {error}");
                return None;
            }
        };
        tracing::info!("the engine serves at its endpoint");
        Some(endpoint::serve(&host, doors, policy, platform_services::signals::session_ends()).await)
    });
    drop(runtime);
    // The engine has ended, or could not serve. This ends its runtime, and lets go of the
    // data folder.
    host.shutdown();
    match served {
        Some(Ok(how)) => {
            tracing::info!(?how, "the engine process ends");
            EXIT_COMPLETED
        }
        Some(Err(error)) => {
            tracing::error!(%error, "the engine process ends");
            eprintln!("packetloom-engine: {error}");
            EXIT_FAILED
        }
        None => EXIT_FAILED,
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use ipc_protocol::{RequestEnvelope, method};
    use serde_json::{Value, json};
    use service_host::EngineClient;
    use service_host::endpoint::RemoteClient;
    use test_support::scratch_dir;

    use super::*;

    #[test]
    fn a_run_that_is_given_a_folder_lays_everything_out_below_it_as_the_desktop_program_does() {
        let scratch = scratch_dir();
        let root = scratch.path().join("a run");
        let layout = layout(Some(&root)).unwrap();
        assert_eq!(layout.paths, paths::layout_below(&root));
        assert_eq!(layout.downloads, Some(root.join("downloads")));
        assert!(layout.paths.logs_dir.starts_with(&root));
        // The endpoint is the run's own, by the folder as it was given.
        let expected = endpoint_names(brand::IDENTIFIER, Some(&run_suffix(&root))).unwrap();
        assert_eq!(layout.names, expected);
        assert_ne!(layout.names, endpoint_names(brand::IDENTIFIER, None).unwrap());
        // Naming the folders makes none of them.
        assert!(!root.exists());
    }

    #[test]
    fn the_extensions_are_looked_for_beside_the_programs_then_where_a_bundle_keeps_its_resources() {
        let beside = |folder: &Path| folder.join("extensions");
        // A build, a portable copy, the installer of Windows: beside the programs, and nowhere else.
        let programs = Path::new("somewhere").join("Packetloom");
        assert_eq!(extensions_candidates(&programs), vec![beside(&programs)]);
        // A bundle of macOS: the programs in Contents/MacOS, the resources in Contents/Resources.
        let bundle = Path::new("Packetloom.app").join("Contents");
        assert_eq!(
            extensions_candidates(&bundle.join("MacOS")),
            vec![
                beside(&bundle.join("MacOS")),
                bundle.join("Resources").join("extensions")
            ]
        );
        // A package of Linux and an AppImage: the programs in a `bin`, the resources in
        // `lib/Packetloom` beside it as Tauri names the folder, or in `lib/packetloom`.
        let usr = Path::new("/usr");
        assert_eq!(
            extensions_candidates(&usr.join("bin")),
            vec![
                beside(&usr.join("bin")),
                usr.join("lib").join("Packetloom").join("extensions"),
                usr.join("lib").join("packetloom").join("extensions")
            ]
        );
        // A `MacOS` folder that is nobody's `Contents`: beside alone.
        assert_eq!(
            extensions_candidates(Path::new("MacOS")),
            vec![beside(Path::new("MacOS"))]
        );
    }

    #[test]
    fn the_extensions_folder_is_the_first_candidate_that_is_a_folder_and_none_where_there_is_none() {
        let scratch = scratch_dir();
        let macos = scratch
            .path()
            .join("Packetloom.app")
            .join("Contents")
            .join("MacOS");
        let resources = scratch
            .path()
            .join("Packetloom.app")
            .join("Contents")
            .join("Resources");
        std::fs::create_dir_all(&macos).unwrap();
        assert_eq!(extensions_folder(&macos), None);
        std::fs::create_dir_all(resources.join("extensions")).unwrap();
        assert_eq!(extensions_folder(&macos), Some(resources.join("extensions")));
        // Beside the programs wins where both are there.
        std::fs::create_dir_all(macos.join("extensions")).unwrap();
        assert_eq!(extensions_folder(&macos), Some(macos.join("extensions")));

        let bin = scratch.path().join("usr").join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        assert_eq!(extensions_folder(&bin), None);
        let lib = scratch
            .path()
            .join("usr")
            .join("lib")
            .join("Packetloom")
            .join("extensions");
        std::fs::create_dir_all(&lib).unwrap();
        assert_eq!(extensions_folder(&bin), Some(lib.clone()));
        // The product's name first, where a folder of each name is there (on a file system that
        // tells them apart; on one that does not, the two are one folder).
        let by_program = scratch
            .path()
            .join("usr")
            .join("lib")
            .join("packetloom")
            .join("extensions");
        std::fs::create_dir_all(&by_program).unwrap();
        assert_eq!(extensions_folder(&bin), Some(lib));
        // A file of that name is not the folder.
        let plain = scratch.path().join("plain");
        std::fs::create_dir_all(&plain).unwrap();
        std::fs::write(plain.join("extensions"), b"").unwrap();
        assert_eq!(extensions_folder(&plain), None);
    }

    #[test]
    fn an_ordinary_run_has_the_folders_of_the_user_and_the_users_endpoint() {
        let layout = layout(None).unwrap();
        let identity = AppIdentity::new(brand::IDENTIFIER).unwrap();
        assert_eq!(layout.paths, AppPaths::resolve(&identity).unwrap());
        assert_eq!(layout.downloads, platform_services::user_downloads_dir());
        assert_eq!(layout.names, endpoint_names(brand::IDENTIFIER, None).unwrap());
    }

    /// A layout of a test's own, with the doors named apart from any engine of the user: the
    /// identifier of the tests and the suffix of a folder that is this test's alone.
    fn test_layout(root: &Path) -> Layout {
        let mut layout = layout(Some(root)).unwrap();
        layout.names = endpoint_names("test.packetloom.run", Some(&run_suffix(root))).unwrap();
        layout
    }

    fn client_runtime() -> tokio::runtime::Runtime {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
    }

    async fn connect_to(name: &str) -> RemoteClient {
        let patience = Instant::now() + Duration::from_secs(20);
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

    async fn call(client: &RemoteClient, id: u64, method_name: &str, params: Value) -> Value {
        let response = client
            .request(RequestEnvelope::new(id, method_name, params))
            .await;
        serde_json::to_value(response).unwrap()
    }

    #[test]
    fn the_engine_process_serves_its_endpoint_and_ends_in_order_when_asked_to() {
        let scratch = scratch_dir();
        let root = scratch.path().join("run");
        let layout = test_layout(&root);
        let names = layout.names.clone();
        let paths = layout.paths.clone();
        let running = std::thread::spawn(move || run_on(layout, Vec::new(), Policy::default()));

        let runtime = client_runtime();
        runtime.block_on(async {
            let client = connect_to(&names.main).await;
            let hello =
                json!({ "protocols": [1], "client": { "role": "ui", "name": "test", "version": "0" } });
            assert_eq!(call(&client, 1, method::ENGINE_HELLO, hello).await["ok"], true);
            let info = call(&client, 2, method::ENGINE_INFO, Value::Null).await;
            assert_eq!(info["ok"], true, "{info}");
            assert_eq!(
                info["result"]["paths"]["data_dir"],
                paths.data_dir.to_str().unwrap()
            );
            assert_eq!(
                info["result"]["paths"]["logs_dir"],
                paths.logs_dir.to_str().unwrap()
            );
            assert_eq!(
                info["result"]["paths"]["downloads_dir"],
                root.join("downloads").to_str().unwrap()
            );
            let shut = call(
                &client,
                3,
                method::ENGINE_SHUTDOWN,
                json!({ "mode": "pause_all" }),
            )
            .await;
            assert_eq!(shut["ok"], true, "{shut}");
        });
        drop(runtime);
        assert_eq!(running.join().unwrap(), EXIT_COMPLETED);

        // The log is the engine's own, beside where the shell's would be, under a name of its
        // own. A process has one log: the test that begins it first in this process has it,
        // and only that one can read what it says (the end-to-end script reads the file of a
        // real run).
        assert!(!paths.logs_dir.join("dlm.log").exists());
        let log = std::fs::read_to_string(paths.logs_dir.join(LOG_FILE_NAME)).unwrap();
        if !log.is_empty() {
            assert!(log.contains("the engine process starts"), "{log}");
            assert!(log.contains("the engine serves at its endpoint"), "{log}");
            assert!(log.contains("the engine process ends"), "{log}");
        }
        // The database is there and was closed: the lock is free.
        assert!(paths.database_file().is_file());
        drop(platform_services::FolderLock::acquire(&paths.data_dir).unwrap());
    }

    #[test]
    fn a_folder_that_another_engine_holds_ends_the_process_at_once_with_one() {
        let scratch = scratch_dir();
        let root = scratch.path().join("held");
        let layout = test_layout(&root);
        std::fs::create_dir_all(&layout.paths.data_dir).unwrap();
        let held = platform_services::FolderLock::acquire(&layout.paths.data_dir).unwrap();
        let began = Instant::now();
        assert_eq!(run_on(layout, Vec::new(), Policy::default()), EXIT_FAILED);
        assert!(began.elapsed() < Duration::from_secs(5), "{:?}", began.elapsed());
        drop(held);
    }

    #[test]
    fn a_folder_that_a_cloud_client_synchronises_is_refused_and_nothing_is_made_in_it() {
        let scratch = scratch_dir();
        let synchronised = scratch.path().join("Cloud");
        std::fs::create_dir_all(&synchronised).unwrap();
        let layout = test_layout(&synchronised.join("run"));
        assert_eq!(
            run_on(layout, vec![synchronised.clone()], Policy::default()),
            EXIT_FAILED
        );
        assert_eq!(std::fs::read_dir(&synchronised).unwrap().count(), 0);
    }

    #[test]
    fn the_engine_process_ends_by_itself_with_nobody_and_nothing() {
        let scratch = scratch_dir();
        let root = scratch.path().join("idle");
        let layout = test_layout(&root);
        let policy = Policy {
            grace: Duration::from_millis(300),
            ends_when_idle: true,
            ..Policy::default()
        };
        let began = Instant::now();
        assert_eq!(run_on(layout, Vec::new(), policy), EXIT_COMPLETED);
        assert!(began.elapsed() < Duration::from_secs(30), "{:?}", began.elapsed());
    }
}
