//! The name of the product and the names of its programs, decided by the owner on 2026-12-19
//! (docs/roadmap.md, D2 and D114), in the one place every program reads them from. The shell's
//! configuration file names the first two as well, and `cargo xtask check-architecture` holds the
//! two definitions equal. The crates keep their own names; these are the names of what is built.

/// What the program is called wherever a user sees it: the window, the tray, the pages.
pub const PRODUCT_NAME: &str = "Packetloom";

/// The identifier of the application, in reverse domain form: the bundle's, the data folder's,
/// and the stem of the names of the local endpoint (Phase 7).
pub const IDENTIFIER: &str = "in.moneygoyal.packetloom";

/// The name of the native-messaging host the browser extension speaks to (Phase 7).
pub const HOST_NAME: &str = "in.moneygoyal.packetloom";

/// The program of the desktop shell, as built and as shipped.
pub const SHELL_PROGRAM: &str = "packetloom";

/// The program of the engine: the harness, and from Phase 7 the engine behind the endpoint.
pub const ENGINE_PROGRAM: &str = "packetloom-engine";

/// The native-messaging host, started by the browser (Phase 7).
pub const BRIDGE_PROGRAM: &str = "packetloom-bridge";

/// The command-line client (Phase 7).
pub const CLI_PROGRAM: &str = "packetloom-cli";

/// The id of the browser extension as Firefox knows it (`browser_specific_settings.gecko.id`
/// of its manifest; docs/roadmap.md, D114), which Firefox passes to the bridge on its command
/// line and the bridge holds the caller to (Phase 7, subphase 7D).
pub const EXTENSION_ID_FIREFOX: &str = "packetloom@moneygoyal.in";

/// The id of the browser extension in the Chromium browsers, Chrome, Edge and Brave: the hash
/// of the public key in the `key` of its manifests (`apps/browser-extension/chrome` and
/// `edge`; Phase 7, subphase 7E), which gives the extension the same id wherever it is loaded.
/// The private key of the pair is the owner's and is in no file of this repository. A store
/// that signs the extension with a key of its own gives it another id, which is added to the
/// bridge's list when the owner publishes there (docs/api.md, section 2.4).
pub const EXTENSION_ID_CHROMIUM: &str = "fgjcnmflifiimjdbalikfhmbafimdcbf";

/// The origin of that extension, as a Chromium browser passes it to the bridge on its command
/// line: the scheme, the id and a slash.
pub const EXTENSION_ORIGIN_CHROMIUM: &str = "chrome-extension://fgjcnmflifiimjdbalikfhmbafimdcbf/";

#[cfg(test)]
mod tests {
    use super::*;

    /// The identifier and the host name are held to what a bundle identifier, a data folder and
    /// a native-messaging host name may be made of: lower-case letters, digits and dots, no dot
    /// at either end and no two together (the browsers' rule for a host name is the strictest).
    #[test]
    fn the_identifier_and_the_host_name_are_of_the_form_the_browsers_and_the_bundle_allow() {
        for name in [IDENTIFIER, HOST_NAME] {
            assert!(
                !name.starts_with('.') && !name.ends_with('.') && !name.contains(".."),
                "{name}"
            );
            assert!(
                name.chars().all(|character| character.is_ascii_lowercase()
                    || character.is_ascii_digit()
                    || character == '.'),
                "{name}"
            );
        }
    }

    /// The programs' names are the slug and its derivations: lower-case, hyphens, no spaces.
    #[test]
    fn the_programs_are_named_by_the_slug() {
        for program in [SHELL_PROGRAM, ENGINE_PROGRAM, BRIDGE_PROGRAM, CLI_PROGRAM] {
            assert!(program.starts_with("packetloom"), "{program}");
            assert!(
                program
                    .chars()
                    .all(|character| character.is_ascii_lowercase() || character == '-'),
                "{program}"
            );
        }
        assert_eq!(PRODUCT_NAME.to_ascii_lowercase(), SHELL_PROGRAM);
    }

    /// The add-on id is of the form Firefox asks for, an e-mail-like name, and is the slug at
    /// the owner's domain.
    #[test]
    fn the_add_on_id_is_the_slug_at_the_owners_domain() {
        let (name, domain) = EXTENSION_ID_FIREFOX.split_once('@').unwrap();
        assert_eq!(name, SHELL_PROGRAM);
        assert!(domain.contains('.') && !domain.starts_with('.') && !domain.ends_with('.'));
        assert!(
            EXTENSION_ID_FIREFOX
                .chars()
                .all(|character| character.is_ascii_alphanumeric() || matches!(character, '@' | '.' | '-'))
        );
    }

    /// The id of the Chromium browsers is 32 letters from `a` to `p`, the form in which they
    /// write the hash of a key, and the origin is that id behind its scheme. That the id is the
    /// hash of the key in the manifests is held by the extension's own tests.
    #[test]
    fn the_chromium_id_is_of_the_form_the_browsers_write_and_the_origin_is_made_of_it() {
        assert_eq!(EXTENSION_ID_CHROMIUM.len(), 32);
        assert!(
            EXTENSION_ID_CHROMIUM
                .bytes()
                .all(|byte| (b'a'..=b'p').contains(&byte))
        );
        assert_eq!(
            EXTENSION_ORIGIN_CHROMIUM,
            format!("chrome-extension://{EXTENSION_ID_CHROMIUM}/")
        );
    }
}
