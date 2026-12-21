//! Who started the bridge: the check of the caller the browser names on the command line
//! (docs/api.md, section 2.4).
//!
//! A Chromium browser (Chrome, Edge, Brave) starts a native-messaging host with the origin of
//! the extension as its first argument, `chrome-extension://<id>/`, and on Windows
//! `--parent-window=<number>` after it. Firefox starts it with the path of the host's manifest
//! first and the id of the add-on second. The bridge takes the first argument that names a
//! caller in either form and holds it to the ids compiled into it; with none, or with one it
//! does not know, it answers `caller_refused` and reads nothing.
//!
//! The browser's own manifest of the host names the same callers (`allowed_origins`,
//! `allowed_extensions`), and the browser lets nobody else start the host through it. This
//! check is the second of the two: a bridge started by hand, or by a manifest somebody else
//! wrote, is held to the same list.

use ipc_protocol::brand;

/// The origins of the extension in the Chromium browsers, `chrome-extension://<id>/`, as the
/// key of the extension determines them: one, since subphase 7E gave the extension its key
/// (`brand::EXTENSION_ORIGIN_CHROMIUM`), for Chrome, Edge and Brave alike, which load the same
/// key. A store that signs the extension with a key of its own gives it an id of its own,
/// which is added here when the owner publishes there. A caller of any other origin is refused.
pub const EXTENSION_ORIGINS_CHROMIUM: &[&str] = &[brand::EXTENSION_ORIGIN_CHROMIUM];

/// The id of the add-on in Firefox, from the one place the names are kept.
pub const EXTENSION_ID_FIREFOX: &str = brand::EXTENSION_ID_FIREFOX;

/// The reason the answer carries when the caller is refused.
pub const REFUSED: &str = "caller_refused";

/// Who started the bridge, as far as the command line says and the compiled list confirms.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Caller {
    /// A Chromium browser, on behalf of the extension at this origin.
    Chromium(String),
    /// Firefox, on behalf of the add-on.
    Firefox,
}

/// Checks the arguments the browser passed, after the program's name.
///
/// # Errors
///
/// [`REFUSED`] where no argument names a caller, or the caller named is not one the bridge
/// was built for.
pub fn check(arguments: &[String]) -> Result<Caller, &'static str> {
    for argument in arguments {
        if let Some(origin) = chromium_origin(argument) {
            return if EXTENSION_ORIGINS_CHROMIUM
                .iter()
                .any(|known| chromium_origin(known).as_deref() == Some(origin.as_str()))
            {
                Ok(Caller::Chromium(origin))
            } else {
                Err(REFUSED)
            };
        }
        if argument == EXTENSION_ID_FIREFOX {
            return Ok(Caller::Firefox);
        }
    }
    Err(REFUSED)
}

/// The origin an argument names, as `chrome-extension://<id>`, where it is of that form: the
/// scheme, then an id of 32 letters, with or without the slash the browsers write after it.
fn chromium_origin(argument: &str) -> Option<String> {
    const SCHEME: &str = "chrome-extension://";
    let id = argument.strip_prefix(SCHEME)?;
    let id = id.strip_suffix('/').unwrap_or(id);
    // An id of the Chromium browsers: 32 letters from `a` to `p`, the hash of the key.
    if id.len() == 32 && id.bytes().all(|byte| (b'a'..=b'p').contains(&byte)) {
        Some(format!("{SCHEME}{id}"))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(arguments: &[&str]) -> Vec<String> {
        arguments.iter().map(|word| (*word).to_owned()).collect()
    }

    #[test]
    fn firefox_names_the_add_on_after_the_manifest_and_is_let_in_by_its_id() {
        let firefox = words(&[
            "/home/somebody/.mozilla/native-messaging-hosts/in.moneygoyal.packetloom.json",
            EXTENSION_ID_FIREFOX,
        ]);
        assert_eq!(check(&firefox), Ok(Caller::Firefox));
        // The id alone is enough; another id is not; nor is nothing.
        assert_eq!(check(&words(&[EXTENSION_ID_FIREFOX])), Ok(Caller::Firefox));
        assert_eq!(check(&words(&["somebody-else@example.org"])), Err(REFUSED));
        assert_eq!(
            check(&words(&["manifest.json", "packetloom@example.org"])),
            Err(REFUSED)
        );
        assert_eq!(check(&[]), Err(REFUSED));
        assert_eq!(check(&words(&["--parent-window=1234"])), Err(REFUSED));
    }

    #[test]
    fn a_chromium_caller_is_let_in_by_the_origin_of_the_extensions_key_and_by_no_other() {
        // The one origin compiled in, as the browsers write it, with the window's number
        // behind it on Windows, and without the slash.
        let ours = brand::EXTENSION_ORIGIN_CHROMIUM;
        let known = Caller::Chromium(ours.trim_end_matches('/').to_owned());
        assert_eq!(EXTENSION_ORIGINS_CHROMIUM, [ours]);
        assert_eq!(check(&words(&[ours])), Ok(known.clone()));
        assert_eq!(check(&words(&[ours, "--parent-window=1234"])), Ok(known.clone()));
        assert_eq!(check(&words(&[ours.trim_end_matches('/')])), Ok(known));
        // Another extension's origin is refused, and an id in the add-on's place, after such
        // an origin, does not help it: the first argument that names a caller decides.
        let other = "chrome-extension://abcdefghijklmnopabcdefghijklmnop/";
        assert_eq!(check(&words(&[other])), Err(REFUSED));
        assert_eq!(check(&words(&[other, "--parent-window=1234"])), Err(REFUSED));
        assert_eq!(check(&words(&[other, EXTENSION_ID_FIREFOX])), Err(REFUSED));
        // Whatever the list holds is of the form the browsers write.
        for known in EXTENSION_ORIGINS_CHROMIUM {
            assert!(chromium_origin(known).is_some(), "{known}");
        }
    }

    #[test]
    fn an_origin_is_the_scheme_and_an_id_of_thirty_two_letters_with_or_without_the_slash() {
        let bare = "chrome-extension://abcdefghijklmnopabcdefghijklmnop";
        assert_eq!(chromium_origin(bare).as_deref(), Some(bare));
        assert_eq!(chromium_origin(&format!("{bare}/")).as_deref(), Some(bare));
        for wrong in [
            "chrome-extension://",
            "chrome-extension://short/",
            "chrome-extension://abcdefghijklmnopabcdefghijklmnoq/",
            "chrome-extension://ABCDEFGHIJKLMNOPABCDEFGHIJKLMNOP/",
            "chrome-extension://abcdefghijklmnopabcdefghijklmnop/path",
            "moz-extension://abcdefghijklmnopabcdefghijklmnop/",
            "https://example.org/",
        ] {
            assert_eq!(chromium_origin(wrong), None, "{wrong}");
        }
    }
}
