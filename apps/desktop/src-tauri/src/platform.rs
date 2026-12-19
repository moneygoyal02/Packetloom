//! The differences between operating systems that need Tauri's types.
//!
//! Everything else that differs by platform lives in the `platform-services` crate. Conditions on
//! the operating system are allowed in that crate and in this module, and nowhere else.

use std::io;
use std::path::Path;

use platform_services::Taskbar;
use tauri::image::Image;
use tauri::{Manager, Runtime, Url, WebviewWindowBuilder};

/// Whether the shell opens the file of a download, or its folder, on this system
/// (`commands::shell_open`): on Windows so far, where `platform-services` has the call for it.
/// The page is told, and where it is not so it offers to open nothing.
pub const OPEN_SUPPORTED: bool = cfg!(windows);

/// The tray's icon for this system, and whether it is a template the system colours itself.
///
/// The two forms of the mark are embedded as raw pixels, 32 by 32, so that no image decoder is
/// needed: white for a dark taskbar, midnight navy for a light one, chosen by the system's theme
/// as it is when the tray is made (`platform_services::taskbar`; docs/roadmap.md, D121). On macOS
/// the navy form is handed over as a template, which the system draws in the colour of its menu
/// bar; elsewhere the form is drawn as it is.
pub fn tray_icon() -> (Image<'static>, bool) {
    const SIDE: u32 = 32;
    const WHITE: &[u8] = include_bytes!("../icons/tray-32-white.rgba");
    const NAVY: &[u8] = include_bytes!("../icons/tray-32-navy.rgba");
    if cfg!(target_os = "macos") {
        return (Image::new(NAVY, SIDE, SIDE), true);
    }
    let form = match platform_services::taskbar() {
        Taskbar::Light => NAVY,
        Taskbar::Dark => WHITE,
    };
    (Image::new(form, SIDE, SIDE), false)
}

/// Whether `url` is inside the address from which the system WebView serves the bundled interface.
///
/// WebView2 on Windows serves a custom scheme as `http://<scheme>.localhost`. WebKit on macOS and
/// Linux uses the scheme itself.
#[cfg(windows)]
pub fn is_bundled_interface(url: &Url) -> bool {
    url.scheme() == "http" && url.host_str() == Some("tauri.localhost") && url.port().is_none()
}

/// Whether `url` is inside the address from which the system WebView serves the bundled interface.
///
/// WebView2 on Windows serves a custom scheme as `http://<scheme>.localhost`. WebKit on macOS and
/// Linux uses the scheme itself.
#[cfg(not(windows))]
pub fn is_bundled_interface(url: &Url) -> bool {
    url.scheme() == "tauri" && url.host_str() == Some("localhost")
}

/// The address of the bundled interface on this system, for tests that send requests as the page.
#[cfg(all(test, windows))]
pub const BUNDLED_INTERFACE: &str = "http://tauri.localhost";

/// The address of the bundled interface on this system, for tests that send requests as the page.
#[cfg(all(test, not(windows)))]
pub const BUNDLED_INTERFACE: &str = "tauri://localhost";

/// Whether the shell has to tell the page that its window was minimised or brought back.
///
/// WebView2 lives in a child window, and a child window hears nothing when the window around it
/// is minimised: its page goes on reporting that it can be seen, and goes on with everything it
/// does for somebody who looks at it. Microsoft's description of the `IsVisible` property of a
/// WebView2 controller leaves it to the host to say so, and wry, which hosts the WebView here,
/// does not say it. Measured in step 3 of Phase 5B: the page of a minimised window was handed
/// the numbers of a download four times a second (`scripts/desktop-e2e.ps1`).
#[cfg(windows)]
pub const SHELL_TELLS_THE_PAGE_OF_MINIMISING: bool = true;

/// Whether the shell has to tell the page that its window was minimised or brought back.
///
/// On this system the WebView is left to notice for itself. Whether it does has not been
/// measured here: the end-to-end test of the window runs on Windows only so far
/// (docs/phase-5b-plan.md, Decision A).
#[cfg(not(windows))]
pub const SHELL_TELLS_THE_PAGE_OF_MINIMISING: bool = false;

/// Starts the system WebView without a route to the network, in a folder of its own.
///
/// The page's content-security policy and the refusal of navigations are not enough on WebView2. A
/// refused navigation, a connection hint and a peer connection each still made the WebView contact
/// the address it was given (measured with `scripts/isolation-test.ps1`; docs/reports/phase-3.md).
/// So the WebView itself is started with nowhere to go:
///
/// - every request is sent to a proxy address at which nothing can listen, loopback included;
/// - no name is looked up and no address resolves, so a request that avoided the proxy would still
///   have no destination, and nothing is ever asked of a name server;
/// - peer connections may not send UDP except through that proxy.
///
/// The bundled interface and the bridge are answered by the shell before a request reaches the
/// network, so they work as before. While developing, the development server on this machine is
/// the one exception.
///
/// The folder is `folder`, or the spare one below it while the WebView of a window that was
/// closed still holds `folder` (`webview2::folder_to_start_in`). Whichever it is, it is given
/// its restrictions before a WebView starts in it.
#[cfg(windows)]
pub fn isolate<'a, R: Runtime, M: Manager<R>>(
    builder: WebviewWindowBuilder<'a, R, M>,
    folder: &Path,
    development_server: Option<&Url>,
) -> io::Result<WebviewWindowBuilder<'a, R, M>> {
    let folder = webview2::folder_to_start_in(folder);
    webview2::restrict_peer_connections(&folder)?;
    Ok(builder
        .data_directory(folder)
        .additional_browser_args(&webview2::arguments(development_server)))
}

/// Starts the system WebView.
///
/// On this system the WebView is not yet cut off from the network. The measures used on Windows
/// belong to WebView2; their counterparts for WebKit have been neither built nor tested. Until the
/// isolation self-test passes here, this system is not supported (docs/roadmap.md).
#[cfg(not(windows))]
pub fn isolate<'a, R: Runtime, M: Manager<R>>(
    builder: WebviewWindowBuilder<'a, R, M>,
    _folder: &Path,
    _development_server: Option<&Url>,
) -> io::Result<WebviewWindowBuilder<'a, R, M>> {
    tracing::warn!("on this system the page is not yet cut off from the network");
    Ok(builder)
}

#[cfg(windows)]
mod webview2 {
    use std::io;
    use std::path::{Path, PathBuf};

    use serde_json::{Map, Value};
    use tauri::Url;

    /// What Tauri passes when it is given no arguments of its own. Giving any replaces these, so
    /// they are repeated here: no pop-up menus over selected text or over documents, and no
    /// address checks with Microsoft's service.
    const TAURI_DEFAULTS: &str = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection";

    /// A proxy that cannot exist: the unspecified address is not a destination.
    const NOWHERE: &str = "http://0.0.0.0:1";

    /// WebView2 keeps the settings of its one profile here, below the folder it is given.
    const PROFILE_SETTINGS: [&str; 3] = ["EBWebView", "Default", "Preferences"];
    const PEER_CONNECTIONS: &str = "webrtc";
    const UDP_RULE: &str = "ip_handling_policy";
    const ONLY_THROUGH_THE_PROXY: &str = "disable_non_proxied_udp";

    /// The file the browser of a WebView keeps below its folder for as long as the folder is its
    /// own: the system removes the file when the browser lets go of it, however the browser ends.
    const HELD_BY_A_BROWSER: [&str; 2] = ["EBWebView", "lockfile"];
    /// The folder, below the WebView's own, for a WebView that starts while the first is held.
    const SPARE: &str = "spare";

    /// The folder a WebView is started in: `folder`, or the spare one below it while the browser
    /// of a WebView that was closed still holds `folder`.
    ///
    /// A browser that is closing keeps its folder until it has stopped its own processes, and a
    /// WebView that is started in that folder meanwhile waits for it. On a machine at rest the
    /// folder is free half a second after the window was closed. With every processor busy with
    /// other programs it was held for 11 to 18 seconds, measured, and a window that was opened
    /// again within that time took 6 to 21 seconds to show its page (docs/roadmap.md, D93). A
    /// WebView in another folder has a browser of its own and waits for nobody.
    ///
    /// The two folders are the same to the program. The WebView keeps nothing of a session in
    /// either (`window::create`), and what it keeps there can be made again. Where both are
    /// held, the first is waited for, as it was before there was a spare one. That the browser
    /// keeps this file is how WebView2 is built and not something Microsoft promises: should it
    /// stop, no folder looks held, and every WebView starts in the first, as before.
    pub fn folder_to_start_in(folder: &Path) -> PathBuf {
        let spare = folder.join(SPARE);
        if is_held(folder) && !is_held(&spare) {
            tracing::info!(
                "the WebView that was closed still holds its folder, and the new one starts in the spare folder"
            );
            spare
        } else {
            folder.to_path_buf()
        }
    }

    fn is_held(folder: &Path) -> bool {
        HELD_BY_A_BROWSER
            .iter()
            .fold(folder.to_path_buf(), |path, part| path.join(part))
            .exists()
    }

    /// The arguments WebView2 is started with.
    pub fn arguments(development_server: Option<&Url>) -> String {
        // `<-loopback>` removes the built-in rule that lets addresses on this machine avoid a proxy.
        let mut past_the_proxy = String::from("<-loopback>");
        let mut names = String::from("MAP * ~NOTFOUND");
        if let Some(server) = development_server
            && let Some(host) = server.host_str()
        {
            if let Some(port) = server.port_or_known_default() {
                past_the_proxy.push_str(&format!(";{host}:{port}"));
            }
            names.push_str(&format!(" , EXCLUDE {host}"));
        }
        format!(
            "{TAURI_DEFAULTS} --proxy-server={NOWHERE} --proxy-bypass-list={past_the_proxy} \
             --host-resolver-rules=\"{names}\""
        )
    }

    /// Tells WebView2 that peer connections may send UDP only through the proxy, which leads
    /// nowhere.
    ///
    /// WebView2 has no argument and no function for this: Chromium's argument of that name is
    /// overridden by the profile's own setting. So the setting is written into the profile before
    /// the WebView starts. It is `webrtc.ip_handling_policy`, the setting behind the browser's
    /// policy for the same purpose. The isolation self-test fails if WebView2 ever stops
    /// honouring it.
    pub fn restrict_peer_connections(folder: &Path) -> io::Result<()> {
        let file = PROFILE_SETTINGS
            .iter()
            .fold(folder.to_path_buf(), |path, part| path.join(part));
        let mut settings = read_settings(&file)?;
        let mut section = match settings.remove(PEER_CONNECTIONS) {
            Some(Value::Object(section)) => section,
            _ => Map::new(),
        };
        if section.get(UDP_RULE).and_then(Value::as_str) == Some(ONLY_THROUGH_THE_PROXY) {
            return Ok(());
        }
        section.insert(UDP_RULE.to_owned(), Value::from(ONLY_THROUGH_THE_PROXY));
        settings.insert(PEER_CONNECTIONS.to_owned(), Value::Object(section));
        replace(&file, &serde_json::to_vec(&settings).map_err(io::Error::other)?)
    }

    fn read_settings(file: &Path) -> io::Result<Map<String, Value>> {
        match std::fs::read(file) {
            // WebView2 discards a settings file it cannot read, and so does this.
            Ok(contents) => Ok(serde_json::from_slice(&contents).unwrap_or_default()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Map::new()),
            Err(error) => Err(error),
        }
    }

    /// Writes the file whole or not at all.
    fn replace(file: &Path, contents: &[u8]) -> io::Result<()> {
        if let Some(folder) = file.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let unfinished = unfinished_name(file);
        std::fs::write(&unfinished, contents)?;
        std::fs::rename(&unfinished, file)
    }

    fn unfinished_name(file: &Path) -> PathBuf {
        let mut name = file.as_os_str().to_owned();
        name.push(".unfinished");
        PathBuf::from(name)
    }

    #[cfg(test)]
    mod tests {
        use serde_json::json;
        use tauri::Manager;
        use tauri::test::mock_builder;

        use super::*;
        use crate::arguments::Launch;
        use crate::diagnostics::Clock;
        use crate::shell::{self, ShellState};
        use crate::window;

        fn settings_file(folder: &Path) -> PathBuf {
            folder.join("EBWebView").join("Default").join("Preferences")
        }

        fn settings_in(folder: &Path) -> Value {
            serde_json::from_slice(&std::fs::read(settings_file(folder)).unwrap()).unwrap()
        }

        fn write_settings(folder: &Path, contents: &str) {
            let file = settings_file(folder);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, contents).unwrap();
        }

        /// Puts the file there that a browser keeps in a folder for as long as the folder is its
        /// own.
        fn hold(folder: &Path) {
            let file = folder.join("EBWebView").join("lockfile");
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, b"").unwrap();
        }

        /// A program on the mock runtime whose WebView would keep its files in `folder`.
        fn program(folder: &Path) -> tauri::App<tauri::test::MockRuntime> {
            let state = ShellState::new(
                None,
                &Launch::default(),
                Clock::start(),
                None,
                Some(folder.to_path_buf()),
            );
            mock_builder().manage(state).build(shell::context()).unwrap()
        }

        #[test]
        fn a_built_program_gives_the_webview_no_route_and_no_name_service() {
            assert_eq!(
                arguments(None),
                "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection \
                 --proxy-server=http://0.0.0.0:1 --proxy-bypass-list=<-loopback> \
                 --host-resolver-rules=\"MAP * ~NOTFOUND\""
            );
        }

        #[test]
        fn while_developing_only_the_development_server_is_reachable() {
            let server: Url = "http://127.0.0.1:1420".parse().unwrap();
            assert_eq!(
                arguments(Some(&server)),
                "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection \
                 --proxy-server=http://0.0.0.0:1 --proxy-bypass-list=<-loopback>;127.0.0.1:1420 \
                 --host-resolver-rules=\"MAP * ~NOTFOUND , EXCLUDE 127.0.0.1\""
            );
        }

        #[test]
        fn a_new_profile_starts_with_the_rule() {
            let scratch = test_support::scratch_dir();

            restrict_peer_connections(scratch.path()).unwrap();

            assert_eq!(
                settings_in(scratch.path()),
                json!({ "webrtc": { "ip_handling_policy": "disable_non_proxied_udp" } })
            );
        }

        #[test]
        fn an_existing_profile_gains_the_rule_and_keeps_everything_else() {
            let scratch = test_support::scratch_dir();
            write_settings(
                scratch.path(),
                r#"{"browser":{"has_seen_welcome_page":true},"webrtc":{"udp_port_range":"0-0"}}"#,
            );

            restrict_peer_connections(scratch.path()).unwrap();

            assert_eq!(
                settings_in(scratch.path()),
                json!({
                    "browser": { "has_seen_welcome_page": true },
                    "webrtc": {
                        "ip_handling_policy": "disable_non_proxied_udp",
                        "udp_port_range": "0-0"
                    }
                })
            );
        }

        #[test]
        fn a_weaker_rule_is_replaced() {
            let scratch = test_support::scratch_dir();
            write_settings(scratch.path(), r#"{"webrtc":{"ip_handling_policy":"default"}}"#);

            restrict_peer_connections(scratch.path()).unwrap();

            assert_eq!(
                settings_in(scratch.path())["webrtc"]["ip_handling_policy"],
                "disable_non_proxied_udp"
            );
        }

        #[test]
        fn a_profile_that_has_the_rule_is_left_untouched() {
            let scratch = test_support::scratch_dir();
            // Not the form this program writes: an untouched file keeps its spacing.
            let original = r#"{ "webrtc": { "ip_handling_policy": "disable_non_proxied_udp" } }"#;
            write_settings(scratch.path(), original);

            restrict_peer_connections(scratch.path()).unwrap();

            let after = std::fs::read_to_string(settings_file(scratch.path())).unwrap();
            assert_eq!(after, original);
        }

        #[test]
        fn settings_that_cannot_be_read_are_replaced() {
            for unreadable in ["", "not json", "[1, 2, 3]", r#"{"webrtc":"text"}"#] {
                let scratch = test_support::scratch_dir();
                write_settings(scratch.path(), unreadable);

                restrict_peer_connections(scratch.path()).unwrap();

                assert_eq!(
                    settings_in(scratch.path())["webrtc"]["ip_handling_policy"],
                    "disable_non_proxied_udp",
                    "{unreadable:?}"
                );
            }
        }

        #[test]
        fn showing_the_window_restricts_its_webview_first() {
            let scratch = test_support::scratch_dir();
            let folder = scratch.path().join("webview");
            let app = program(&folder);

            window::show(app.handle());

            assert!(app.get_webview_window(window::MAIN).is_some());
            assert_eq!(
                settings_in(&folder)["webrtc"]["ip_handling_policy"],
                "disable_non_proxied_udp"
            );
            // Nobody held the folder, so there was no call for the spare one.
            assert!(!folder.join("spare").exists());
        }

        #[test]
        fn a_webview_starts_in_its_own_folder_while_no_browser_holds_it() {
            let scratch = test_support::scratch_dir();
            let folder = scratch.path().join("webview");

            // A folder that is not there yet, as on the first start of all.
            assert_eq!(folder_to_start_in(&folder), folder);
            // And one a WebView has used and let go of: its files are there, the held file is not.
            write_settings(&folder, "{}");
            assert_eq!(folder_to_start_in(&folder), folder);
            // The spare one being held is no reason to leave the first.
            hold(&folder.join("spare"));
            assert_eq!(folder_to_start_in(&folder), folder);
        }

        #[test]
        fn while_a_closing_browser_holds_the_folder_a_webview_starts_in_the_spare_one() {
            let scratch = test_support::scratch_dir();
            let folder = scratch.path().join("webview");
            hold(&folder);

            assert_eq!(folder_to_start_in(&folder), folder.join("spare"));
        }

        #[test]
        fn where_both_folders_are_held_the_first_is_waited_for() {
            let scratch = test_support::scratch_dir();
            let folder = scratch.path().join("webview");
            hold(&folder);
            hold(&folder.join("spare"));

            assert_eq!(folder_to_start_in(&folder), folder);
        }

        #[test]
        fn a_window_shown_while_the_folder_is_held_has_its_restrictions_in_the_spare_folder() {
            let scratch = test_support::scratch_dir();
            let folder = scratch.path().join("webview");
            hold(&folder);
            let app = program(&folder);

            window::show(app.handle());

            assert!(app.get_webview_window(window::MAIN).is_some());
            assert_eq!(
                settings_in(&folder.join("spare"))["webrtc"]["ip_handling_policy"],
                "disable_non_proxied_udp"
            );
            // The folder that is held is left as it is: the browser that holds it is closing.
            assert!(!settings_file(&folder).exists());
        }

        #[test]
        fn nothing_unfinished_is_left_behind() {
            let scratch = test_support::scratch_dir();

            restrict_peer_connections(scratch.path()).unwrap();

            let profile = settings_file(scratch.path());
            let left: Vec<_> = std::fs::read_dir(profile.parent().unwrap())
                .unwrap()
                .map(|entry| entry.unwrap().file_name())
                .collect();
            assert_eq!(left, ["Preferences"]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bundled(address: &str) -> bool {
        is_bundled_interface(&address.parse().unwrap())
    }

    #[cfg(windows)]
    #[test]
    fn only_the_webview2_form_of_the_bundled_address_is_accepted() {
        assert!(bundled("http://tauri.localhost/"));
        assert!(bundled("http://tauri.localhost/index.html"));
        assert!(!bundled("https://tauri.localhost/"));
        assert!(!bundled("http://tauri.localhost:8080/"));
        assert!(!bundled("http://tauri.localhost.example.org/"));
        assert!(!bundled("tauri://localhost/"));
        assert!(!bundled("http://127.0.0.1/"));
        assert!(!bundled("http://ipc.localhost/"));
    }

    #[cfg(not(windows))]
    #[test]
    fn only_the_custom_scheme_form_of_the_bundled_address_is_accepted() {
        assert!(bundled("tauri://localhost/"));
        assert!(bundled("tauri://localhost/index.html"));
        assert!(!bundled("http://tauri.localhost/"));
        assert!(!bundled("tauri://example.org/"));
        assert!(!bundled("http://127.0.0.1/"));
    }
}
