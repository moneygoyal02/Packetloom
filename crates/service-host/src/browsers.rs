//! The registration of the browser's bridge with the browsers of the user (Phase 7, subphase
//! 7F; docs/phase-7-plan.md, sections 4.9 and 16; docs/api.md, section 1.20): what
//! `browsers.list`, `browsers.register` and `browsers.unregister` answer.
//!
//! The work is `platform_services::browsers`': a manifest that names the bridge and the one
//! extension that may start it, and the place where a browser of the user's looks for it, in
//! the user's own hive of the registry or the user's own folders and nowhere else. What is
//! here says it in the words of the protocol. An engine that was given no bridge to register
//! (`HostConfig::browsers`: the harness, a test) lists no browser and registers nothing.

use std::path::PathBuf;

use ipc_protocol::{BrowserName, BrowserRegistration, BrowsersResult, ErrorBody};
use platform_services::browsers::{Browser, Registrar};

/// What an engine registers with the browsers, and what it says beside.
#[derive(Debug, Clone)]
pub struct Browsers {
    /// The host, the bridge it names, and the places of the user.
    pub registrar: Registrar,
    /// The folder that holds the unpacked packages of the extension, where the application
    /// has them beside it: said to the page, and used for nothing.
    pub extensions: Option<PathBuf>,
}

/// One of the three requests.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Asked {
    List,
    Register(BrowserName),
    Unregister(BrowserName),
}

/// Why a request was not carried out.
#[derive(Debug)]
pub(crate) enum NotDone {
    /// Refused, in words for the client.
    Refused(ErrorBody),
    /// The system failed: what, for the log.
    Failed(std::io::Error),
}

const fn name_of(browser: Browser) -> BrowserName {
    match browser {
        Browser::Chrome => BrowserName::Chrome,
        Browser::Edge => BrowserName::Edge,
        Browser::Brave => BrowserName::Brave,
        Browser::Firefox => BrowserName::Firefox,
    }
}

const fn browser_of(name: BrowserName) -> Option<Browser> {
    match name {
        BrowserName::Chrome => Some(Browser::Chrome),
        BrowserName::Edge => Some(Browser::Edge),
        BrowserName::Brave => Some(Browser::Brave),
        BrowserName::Firefox => Some(Browser::Firefox),
        BrowserName::Other => None,
    }
}

/// Carries out one request, and says how the four browsers stand after it.
pub(crate) fn answer(browsers: Option<&Browsers>, asked: Asked) -> Result<BrowsersResult, NotDone> {
    let Some(browsers) = browsers else {
        return match asked {
            Asked::List => Ok(BrowsersResult {
                browsers: Vec::new(),
                bridge: None,
                bridge_found: false,
                extensions: None,
            }),
            Asked::Register(_) | Asked::Unregister(_) => Err(NotDone::Refused(ErrorBody::conflict(
                "this engine registers with no browser: it was started without a bridge beside it",
            ))),
        };
    };
    let registrar = &browsers.registrar;
    match asked {
        Asked::List => {}
        Asked::Register(name) => {
            let browser = known(name)?;
            if !registrar.program().is_file() {
                return Err(NotDone::Refused(ErrorBody::conflict(
                    "the bridge is not beside the application: there is nothing a browser could be told to start",
                )));
            }
            if !registrar.is_installed(browser) {
                return Err(NotDone::Refused(ErrorBody::conflict(format!(
                    "{name} was not found for this user: nothing is written for a browser that is not there"
                ))));
            }
            registrar.register(browser).map_err(NotDone::Failed)?;
            tracing::info!(browser = %name, "the bridge was registered with a browser");
        }
        Asked::Unregister(name) => {
            registrar.unregister(known(name)?).map_err(NotDone::Failed)?;
            tracing::info!(browser = %name, "the registration with a browser was removed");
        }
    }
    let mut stand = Vec::with_capacity(Browser::ALL.len());
    for browser in Browser::ALL {
        let state = registrar.state(browser).map_err(NotDone::Failed)?;
        stand.push(BrowserRegistration {
            browser: name_of(browser),
            installed: state.installed,
            registered: state.registered,
            other: state.other,
        });
    }
    Ok(BrowsersResult {
        browsers: stand,
        bridge: Some(registrar.program().to_string_lossy().into_owned()),
        bridge_found: registrar.program().is_file(),
        extensions: browsers
            .extensions
            .as_ref()
            .map(|folder| folder.to_string_lossy().into_owned()),
    })
}

/// The browser a request names. The protocol has refused `other` before this is asked.
fn known(name: BrowserName) -> Result<Browser, NotDone> {
    browser_of(name).ok_or_else(|| {
        NotDone::Refused(ErrorBody::bad_request(
            "browser must be one of chrome, edge, brave and firefox",
        ))
    })
}
