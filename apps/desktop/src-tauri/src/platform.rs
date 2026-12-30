//! The differences between operating systems that need Tauri's types.
//!
//! Everything else that differs by platform lives in the `platform-services` crate. Conditions on
//! the operating system are allowed in that crate and in this module, and nowhere else.

use std::io;
use std::path::{Path, PathBuf};

use platform_services::Taskbar;
use tauri::image::Image;
use tauri::{Manager, Runtime, Url, WebviewWindow, WebviewWindowBuilder};

use crate::shell::LetGo;

/// Whether the names of the environment are read whatever their case on this system: on
/// Windows they are, so `webview2_user_data_folder` is the variable WebView2 reads; on Linux
/// and macOS the case is part of the name (`environment.rs`; the audit of subphase 11B, M-2).
pub const ENVIRONMENT_NAMES_IGNORE_CASE: bool = cfg!(windows);

/// Whether the shell opens the file of a download, or its folder, on this system
/// (`commands::shell_open`): on Windows since step 8 of Phase 5B, where `platform-services` has
/// the call for it, and on Linux and macOS since Phase 11, subphase 11C, where it starts the
/// system's own opener (`platform_services::opening`). The page is told, and where it is not so
/// it offers to open nothing.
pub const OPEN_SUPPORTED: bool = platform_services::opening::is_built();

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
/// On Windows, WebView2 lives in a child window, and a child window hears nothing when the window
/// around it is minimised: its page goes on reporting that it can be seen, and goes on with
/// everything it does for somebody who looks at it. Microsoft's description of the `IsVisible`
/// property of a WebView2 controller leaves it to the host to say so, and wry, which hosts the
/// WebView here, does not say it. Measured in step 3 of Phase 5B: the page of a minimised window
/// was handed the numbers of a download four times a second (`scripts/desktop-e2e.ps1`).
///
/// On macOS and Linux the shell says the same since Phase 11, subphase 11B (docs/roadmap.md,
/// section 2.1, row 16), and says it once: a page that has heard it already is told nothing
/// (`window::follow_minimising`). WebKit on macOS follows the window's own state by itself, by
/// its design, so the shell's word there repeats what the page knows, which costs nothing; the
/// measurement on a real Mac, and on the runner by the self-driven run of 11E, is pending (the
/// owner's checklist). On Linux, GTK reports a minimised window on X11, and the shell's word
/// follows it; on Wayland the system tells a program nothing of its window being minimised, so
/// neither the WebView nor the shell has anything to say there.
pub const SHELL_TELLS_THE_PAGE_OF_MINIMISING: bool = true;

/// The proxy the WebView is told to send everything through, at which nothing can listen: the
/// unspecified address is not a destination on Windows, and on Linux a connection to it reaches
/// the loopback at port 1, which nobody but the root user may serve (and the isolation self-test
/// shows that nobody does). The same address on every system, so that the scripts know it.
pub const NOWHERE: &str = "http://0.0.0.0:1";

/// What this system's WebView was given to cut it off from the network, by name, for the report
/// of the isolation self-test (`diagnostics::IsolationTest`): the self-driven run of 11E reads
/// it beside what the page found, so that a system whose measures are fewer is judged for what
/// it has. A run a WebDriver drives has no ephemeral session (`window.rs`); no such run writes
/// this report.
#[cfg(not(target_os = "macos"))]
pub fn isolation_measures() -> &'static [&'static str] {
    if cfg!(windows) {
        &[
            "proxy-to-nowhere",
            "no-name-resolution",
            "peer-connections-through-the-proxy",
            "private-session",
            "page-policy",
            "navigation-refused",
        ]
    } else {
        &[
            "proxy-to-nowhere",
            "no-dns-prefetching",
            "no-hyperlink-auditing",
            "no-peer-connections",
            "no-media-streams",
            "ephemeral-session",
            "page-policy",
            "navigation-refused",
        ]
    }
}

/// What this system's WebView was given to cut it off from the network, by name, for the report
/// of the isolation self-test (`diagnostics::IsolationTest`; see the other form of this function).
/// On macOS the proxy is named where it was given ([`isolate`]): on macOS 14 and later, in a
/// build without a development server.
#[cfg(target_os = "macos")]
pub fn isolation_measures() -> &'static [&'static str] {
    wkwebview::measures()
}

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
/// closed still holds `folder` (`webview2::folder_to_start_in`, which weighs `let_go` where both
/// are held). Whichever it is, it is given its restrictions before a WebView starts in it, and it
/// is returned, so that the shell knows which one the window took.
#[cfg(windows)]
pub fn isolate<'a, R: Runtime, M: Manager<R>>(
    builder: WebviewWindowBuilder<'a, R, M>,
    folder: &Path,
    development_server: Option<&Url>,
    let_go: &LetGo,
) -> io::Result<(WebviewWindowBuilder<'a, R, M>, PathBuf)> {
    let folder = webview2::folder_to_start_in(folder, let_go);
    webview2::restrict_peer_connections(&folder)?;
    let builder = builder
        .data_directory(folder.clone())
        .additional_browser_args(&webview2::arguments(development_server));
    Ok((builder, folder))
}

/// Starts the system WebView without a route to the network (Phase 11, subphase 11B;
/// docs/phase-11-plan.md, section 4.2; docs/roadmap.md, section 2.1, row 6).
///
/// WebKitGTK: every request of the WebView's network session goes to a proxy address at which
/// nothing listens ([`NOWHERE`]), with no exception, which wry sets on the session's data manager
/// before the WebView exists; the session is ephemeral, since the window asks for the private mode
/// (`window.rs`; a run a WebDriver drives is the one exception, and keeps the session in the
/// folder named below), so nothing of it is on the disk; and once the WebView exists it is told the
/// rest, which its settings hold ([`after_start`]): no name looked up ahead of a link, no
/// hyperlink audited, no peer connection and no media stream, and no inspector. The bundled
/// interface and the bridge are served by WebKit's own scheme handlers inside the program, and
/// never reach the session. While developing, the development server on this machine is the one
/// exception, made after the start, since the proxy wry sets takes none.
///
/// The folder is named to the WebView all the same, although the ephemeral session keeps
/// nothing of the page in it: a builder that names none has Tauri name the application's
/// local data folder of the user in its place (`~/.local/share/<identifier>`, `tauri`,
/// `manager/webview.rs`, for Linux and Windows alike) and make it, and the persistent website
/// data manager wry builds for that folder, which the ephemeral session then leaves aside, has
/// WebKit write a few files of its own there (a salt, the cookie jar's file). The first run of
/// the self-driven smoke test on the Linux job found four such files in the user's folder of a
/// run that was told to keep to a folder of its own (Phase 11, subphase 11E, the
/// hundred-and-twenty-fourth run). So the folder of the run is named, below its cache as on
/// Windows, and the user's folders are left alone; what WebKit writes there is WebKit's, not
/// the page's, and goes with the run.
#[cfg(target_os = "linux")]
pub fn isolate<'a, R: Runtime, M: Manager<R>>(
    builder: WebviewWindowBuilder<'a, R, M>,
    folder: &Path,
    _development_server: Option<&Url>,
    _let_go: &LetGo,
) -> io::Result<(WebviewWindowBuilder<'a, R, M>, PathBuf)> {
    let nowhere: Url = NOWHERE
        .parse()
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidInput, format!("{error}")))?;
    Ok((
        builder.proxy_url(nowhere).data_directory(folder.to_path_buf()),
        folder.to_path_buf(),
    ))
}

/// Starts the system WebView without a route to the network (Phase 11, subphase 11B.1;
/// docs/roadmap.md, D167, built against the sixth dispatch's reading of what the page's own
/// measures leave open on WKWebView, D166).
///
/// WKWebView: every request of the WebView's data store goes to the proxy at which nothing
/// listens ([`NOWHERE`]), an HTTP CONNECT proxy that wry sets on the store before the WebView
/// exists, through the Network framework (`proxyConfigurations`; macOS 14 and later, which wry
/// does not guard, so the system's version is read here first, and an older macOS keeps the
/// page's own measures and says so in the log); the session is ephemeral, since the window asks
/// for the private mode (`window.rs`), and a non-persistent data store holds no folder; and the
/// page's world is given no peer connection and no WebTransport, which send datagrams that no
/// proxy of the session carries (`wkwebview::NO_DATAGRAMS_FROM_THE_PAGE`, run in every frame
/// before any script of the page: a measure of the page and not of the system, named as one in
/// the report of the isolation self-test). The bundled interface and the bridge are served by
/// WebKit's scheme handlers inside the program and never reach the store. While developing, the
/// development server on this machine cannot be let past the proxy here, since wry's proxy takes
/// no exception on this system: a development build with a development server is given no
/// proxy, the log says so, and such a build is not measured for isolation. No folder is named:
/// Tauri names the user's local data folder for a WebView without one on Linux and Windows
/// alone; the self-driven smoke test of 11E checks the user's places of this system untouched
/// all the same.
#[cfg(target_os = "macos")]
pub fn isolate<'a, R: Runtime, M: Manager<R>>(
    builder: WebviewWindowBuilder<'a, R, M>,
    folder: &Path,
    development_server: Option<&Url>,
    _let_go: &LetGo,
) -> io::Result<(WebviewWindowBuilder<'a, R, M>, PathBuf)> {
    let nowhere: Url = NOWHERE
        .parse()
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidInput, format!("{error}")))?;
    let builder = builder.initialization_script_for_all_frames(wkwebview::NO_DATAGRAMS_FROM_THE_PAGE);
    let builder = match (wkwebview::takes_a_proxy(), development_server) {
        (true, None) => {
            wkwebview::proxy_given();
            tracing::info!(
                proxy = NOWHERE,
                "the WebView's session is sent to the proxy at which nothing listens, and its page has no peer connection and no WebTransport"
            );
            builder.proxy_url(nowhere)
        }
        (true, Some(server)) => {
            tracing::warn!(
                host = server.host_str(),
                port = server.port_or_known_default(),
                "while developing, the WebView is given no proxy on this system, whose proxy takes no exception, so that the page reaches the development server: this build is not measured for isolation"
            );
            builder
        }
        (false, _) => {
            tracing::warn!(
                proxy_elsewhere = NOWHERE,
                "this macOS is older than 14, whose WebView is the first to take a proxy: the page is held by its own policy, the refusal of navigations, the ephemeral session and the absence of peer connections in its world (D167)"
            );
            builder
        }
    };
    Ok((builder, folder.to_path_buf()))
}

/// What the WebView is told once it exists, on WebKitGTK: the settings that the builder has no
/// word for, and, while developing, the one exception to the proxy that leads nowhere.
///
/// Each setting is one WebKit keeps for the WebView alone, through the bindings wry itself is
/// built on, in safe code: no name is looked up ahead of a link (`enable-dns-prefetching`, off by
/// WebKit's default and held off here), no `<a ping>` is audited (`enable-hyperlink-auditing`,
/// on by default: a request the policy does not govern), no peer connection and no media stream
/// (`enable-webrtc` and `enable-media-stream`, off by default and held off: a peer connection
/// sends UDP the proxy never sees), and no inspector beyond a development build
/// (`enable-developer-extras`). The settings are told on the main thread, where the WebView
/// lives, a moment after it was made: the page the WebView loads first is the bundled one, which
/// asks for nothing of the network, and the proxy stood before the WebView did.
#[cfg(target_os = "linux")]
pub fn after_start<R: Runtime>(window: &WebviewWindow<R>, development_server: Option<&Url>) {
    let development_server = development_server.cloned();
    let told = window.with_webview(move |webview| {
        webkitgtk::hold(&webview.inner(), development_server.as_ref());
    });
    if let Err(error) = told {
        tracing::error!(%error, "the WebView could not be given its settings");
    }
}

/// What the WebView is told once it exists: nothing on this system (see [`isolate`]).
#[cfg(not(target_os = "linux"))]
pub fn after_start<R: Runtime>(_window: &WebviewWindow<R>, _development_server: Option<&Url>) {}

#[cfg(target_os = "macos")]
mod wkwebview {
    use std::sync::atomic::{AtomicBool, Ordering};

    use objc2_foundation::{NSOperatingSystemVersion, NSProcessInfo};

    /// The script the WebView runs in every frame before any script of the page (Phase 11,
    /// subphase 11B.1; docs/roadmap.md, D167, point 3): the page's world is left without a peer
    /// connection and without WebTransport, each of which sends datagrams that no proxy of the
    /// WebView's session carries (the sixth dispatch of the macOS job found WebKit's STUN
    /// requests at the self-test's listeners, by UDP and by TCP, with the page's policy, the
    /// refusal of navigations and the ephemeral session in place). WKWebView has no public
    /// setting for peer connections: `WKPreferences` carries none, WebKit does not implement the
    /// `webrtc` directive of a content security policy, and the one public switch that reaches
    /// the setting, Lockdown Mode, takes the JavaScript JIT and much else with it. So the three
    /// constructors are taken from the page's world, as properties that cannot be written or
    /// configured again: the page uses none of them, and whatever runs in the page finds none
    /// (`typeof RTCPeerConnection === "undefined"`, which the self-test reports as it does on
    /// WebKitGTK). A measure of the page, not a wall of the system, and named as one in the
    /// report (`no-peer-connections-in-the-page`, `no-webtransport-in-the-page`).
    pub const NO_DATAGRAMS_FROM_THE_PAGE: &str = r#"
// Packetloom: the page's world has no peer connection and no WebTransport on this system
// (docs/security.md, section 10; docs/roadmap.md, D167). Nothing of the page uses either.
(() => {
  for (const name of ["RTCPeerConnection", "webkitRTCPeerConnection", "WebTransport"]) {
    try {
      Object.defineProperty(globalThis, name, {
        value: undefined,
        writable: false,
        configurable: false,
        enumerable: false,
      });
    } catch {
      // A property that cannot be redefined was taken already.
    }
  }
})();
"#;

    /// macOS 14, the first whose WebView takes a proxy for its data store
    /// (`WKWebsiteDataStore.proxyConfigurations`, through the Network framework).
    const FIRST_WITH_A_PROXY: NSOperatingSystemVersion = NSOperatingSystemVersion {
        majorVersion: 14,
        minorVersion: 0,
        patchVersion: 0,
    };

    /// Whether the WebView of this run was given the proxy that leads nowhere ([`super::isolate`]):
    /// the report of the isolation self-test names the proxy only where it was.
    static PROXY_GIVEN: AtomicBool = AtomicBool::new(false);

    const WITH_THE_PROXY: &[&str] = &[
        "proxy-to-nowhere",
        "no-peer-connections-in-the-page",
        "no-webtransport-in-the-page",
        "ephemeral-session",
        "page-policy",
        "navigation-refused",
    ];

    const WITHOUT_THE_PROXY: &[&str] = &[
        "no-peer-connections-in-the-page",
        "no-webtransport-in-the-page",
        "ephemeral-session",
        "page-policy",
        "navigation-refused",
    ];

    /// Whether this macOS's WebView takes a proxy for its data store: macOS 14 and later. Read
    /// here because wry does not read it, and a build whose feature is on would set the
    /// configuration on any version; a program built with the feature imports three functions
    /// of the Network framework that macOS 14 was the first to have, and may not start on an
    /// older macOS at all (D167, point 2).
    pub fn takes_a_proxy() -> bool {
        NSProcessInfo::processInfo().isOperatingSystemAtLeastVersion(FIRST_WITH_A_PROXY)
    }

    /// The WebView of this run was given the proxy.
    pub fn proxy_given() {
        PROXY_GIVEN.store(true, Ordering::SeqCst);
    }

    /// The measures of this system, with the proxy where it was given.
    pub fn measures() -> &'static [&'static str] {
        if PROXY_GIVEN.load(Ordering::SeqCst) {
            WITH_THE_PROXY
        } else {
            WITHOUT_THE_PROXY
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn the_page_is_left_without_the_three_constructors_that_send_datagrams() {
            for name in ["RTCPeerConnection", "webkitRTCPeerConnection", "WebTransport"] {
                assert!(
                    NO_DATAGRAMS_FROM_THE_PAGE.contains(&format!("\"{name}\"")),
                    "{name}"
                );
            }
            assert!(NO_DATAGRAMS_FROM_THE_PAGE.contains("configurable: false"));
            assert!(NO_DATAGRAMS_FROM_THE_PAGE.contains("writable: false"));
        }

        #[test]
        fn the_measures_name_the_proxy_only_where_it_was_given() {
            assert!(!WITHOUT_THE_PROXY.contains(&"proxy-to-nowhere"));
            assert!(WITH_THE_PROXY.contains(&"proxy-to-nowhere"));
            for measures in [WITH_THE_PROXY, WITHOUT_THE_PROXY] {
                for named in [
                    "no-peer-connections-in-the-page",
                    "no-webtransport-in-the-page",
                    "ephemeral-session",
                    "page-policy",
                    "navigation-refused",
                ] {
                    assert!(measures.contains(&named), "{named}");
                }
            }
        }
    }
}

#[cfg(target_os = "linux")]
mod webkitgtk {
    use tauri::Url;
    use webkit2gtk::{
        NetworkProxyMode, NetworkProxySettings, SettingsExt, WebContextExt, WebView, WebViewExt,
        WebsiteDataManagerExt,
    };

    /// Tells `view` what [`super::after_start`] says.
    pub fn hold(view: &WebView, development_server: Option<&Url>) {
        match WebViewExt::settings(view) {
            Some(settings) => {
                settings.set_enable_dns_prefetching(false);
                settings.set_enable_hyperlink_auditing(false);
                settings.set_enable_webrtc(false);
                settings.set_enable_media_stream(false);
                settings.set_enable_developer_extras(tauri::is_dev());
            }
            None => tracing::error!("the WebView has no settings to be told"),
        }
        if let Some(server) = development_server {
            // While developing, the page comes from the development server on this machine:
            // the proxy that leads nowhere is told to let that one address past, and no other.
            let past_the_proxy = match (server.host_str(), server.port_or_known_default()) {
                (Some(host), Some(port)) => format!("{host}:{port}"),
                _ => {
                    tracing::warn!("the development server has no host and port to let past the proxy");
                    return;
                }
            };
            let Some(manager) = view.context().and_then(|context| context.website_data_manager()) else {
                tracing::error!("the WebView has no network session to tell of the development server");
                return;
            };
            let mut settings = NetworkProxySettings::new(Some(super::NOWHERE), &[past_the_proxy.as_str()]);
            manager.set_network_proxy_settings(NetworkProxyMode::Custom, Some(&mut settings));
            tracing::info!(server = %past_the_proxy, "while developing, the development server alone is let past the proxy");
        }
    }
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

    use super::{LetGo, NOWHERE};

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
    /// held, the one whose window was closed longer ago is taken, since its browser has had the
    /// longer to finish (`let_go`; Phase 11, subphase 11B, docs/roadmap.md, section 2.1, row
    /// 24); where this run closed no window in one of them, the first is waited for, as it was
    /// before there was a spare one. That the browser keeps this file is how WebView2 is built
    /// and not something Microsoft promises: should it stop, no folder looks held, and every
    /// WebView starts in the first, as before.
    pub fn folder_to_start_in(folder: &Path, let_go: &LetGo) -> PathBuf {
        let spare = folder.join(SPARE);
        match (is_held(folder), is_held(&spare)) {
            (false, _) => folder.to_path_buf(),
            (true, false) => {
                tracing::info!(
                    "the WebView that was closed still holds its folder, and the new one starts in the spare folder"
                );
                spare
            }
            (true, true) => match (let_go.at(folder), let_go.at(&spare)) {
                (Some(first), Some(second)) if second < first => {
                    tracing::info!(
                        "both folders of the WebView are held, and the new one starts in the spare folder, whose window was closed longer ago"
                    );
                    spare
                }
                (Some(_), Some(_)) => {
                    tracing::info!(
                        "both folders of the WebView are held, and the new one starts in the first, whose window was closed longer ago"
                    );
                    folder.to_path_buf()
                }
                _ => {
                    tracing::info!(
                        "both folders of the WebView are held, and the new one waits for the first"
                    );
                    folder.to_path_buf()
                }
            },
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
            assert_eq!(folder_to_start_in(&folder, &LetGo::nothing()), folder);
            // And one a WebView has used and let go of: its files are there, the held file is not.
            write_settings(&folder, "{}");
            assert_eq!(folder_to_start_in(&folder, &LetGo::nothing()), folder);
            // The spare one being held is no reason to leave the first.
            hold(&folder.join("spare"));
            assert_eq!(folder_to_start_in(&folder, &LetGo::nothing()), folder);
        }

        #[test]
        fn while_a_closing_browser_holds_the_folder_a_webview_starts_in_the_spare_one() {
            let scratch = test_support::scratch_dir();
            let folder = scratch.path().join("webview");
            hold(&folder);

            assert_eq!(
                folder_to_start_in(&folder, &LetGo::nothing()),
                folder.join("spare")
            );
        }

        #[test]
        fn where_both_folders_are_held_the_one_whose_window_was_closed_longer_ago_is_taken() {
            let scratch = test_support::scratch_dir();
            let folder = scratch.path().join("webview");
            let spare = folder.join("spare");
            hold(&folder);
            hold(&spare);
            let second = std::time::Duration::from_secs(1);

            // Nothing known of either: the first is waited for, as before there was a spare one.
            assert_eq!(folder_to_start_in(&folder, &LetGo::nothing()), folder);
            // Known of one alone: the same, since the other may be the older by any amount.
            assert_eq!(
                folder_to_start_in(&folder, &LetGo::nothing().with(&spare, 20 * second)),
                folder
            );
            // Known of both: the one let go of longer ago, whichever it is.
            let spare_first = LetGo::nothing()
                .with(&spare, 20 * second)
                .with(&folder, 2 * second);
            assert_eq!(folder_to_start_in(&folder, &spare_first), spare);
            let first_first = LetGo::nothing()
                .with(&folder, 20 * second)
                .with(&spare, 2 * second);
            assert_eq!(folder_to_start_in(&folder, &first_first), folder);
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
