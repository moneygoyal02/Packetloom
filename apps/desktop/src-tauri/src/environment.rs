//! What the system WebView would read from the environment of this program, and what this
//! program does about it (Phase 11, subphase 11B; docs/roadmap.md, section 2.1, row 26;
//! docs/security.md, section 10).
//!
//! WebView2 reads variables of its own from the environment of the program that starts it:
//! further arguments for its browser, where its browser's executable is, where its user data
//! goes, which release channel to prefer, a pipe for a script debugger. WebKit reads its own: an
//! inspector server to open, where its auxiliary programs and its injected bundle are, whether to
//! run without its sandbox. Each changes what the WebView is, loads or talks to, past everything
//! `window.rs` and `platform.rs` tell it. Whoever can set the environment of this program can
//! start programs as its user already, so none of this opens a way in that was closed; what it
//! would open is a way to run a WebView that is not the one this program starts on its own,
//! unnoticed.
//!
//! Removing a variable from the environment of a running program is, since the 2024 edition of
//! Rust, a call with no safe form (`std::env::remove_var`), and `unsafe` code is confined to one
//! file of `platform-services` by rule 10 of `docs/architecture.md`, each call by a decision of
//! the owner. So a launch that finds such a variable set is refused before anything starts, and
//! says which one (`arguments::Refusal::WebViewEnvironment`), unless it was told in so many words
//! to keep it (`--webview-environment <NAME>`, a diagnostic argument: the isolation self-test
//! sets WebView2's argument for its network log that way, and names it). Two variables of WebKit
//! that change how a page is drawn and nothing of what it loads pass, since a user on Linux may
//! need one of them to see the window at all.

/// The variables WebView2 reads begin with this.
const WEBVIEW2_PREFIX: &str = "WEBVIEW2_";

/// The variables WebKit reads begin with this, on Linux (WebKitGTK) and on macOS.
const WEBKIT_PREFIX: &str = "WEBKIT_";

/// Variables of WebKit that pass: each changes how a page is drawn, not what is loaded or from
/// where, and either is the known remedy for a window that stays blank on some graphics
/// drivers of Linux (WebKitGTK's own advice, and Tauri's).
const PASSED: &[&str] = &[
    "WEBKIT_DISABLE_COMPOSITING_MODE",
    "WEBKIT_DISABLE_DMABUF_RENDERER",
];

/// What a launch found in the environment of the program, of the WebView's variables: the names
/// and nothing of the values, which are never written anywhere.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Judgement {
    /// Set, and not named by the launch: the first of them refuses the launch.
    pub refused: Vec<String>,
    /// Set, and named by the launch to be kept for this run.
    pub kept: Vec<String>,
    /// Set, and of the kind that passes.
    pub passed: Vec<String>,
}

/// A name as it is compared: on Windows the names of the environment are read whatever their
/// case, so `webview2_additional_browser_arguments` is the variable WebView2 reads, and is
/// compared in capitals (the audit of subphase 11B, M-2); on Linux and macOS the case is the
/// name, and is kept.
fn comparable(name: &str) -> std::borrow::Cow<'_, str> {
    if crate::platform::ENVIRONMENT_NAMES_IGNORE_CASE {
        std::borrow::Cow::Owned(name.to_ascii_uppercase())
    } else {
        std::borrow::Cow::Borrowed(name)
    }
}

/// Whether `name` is a variable of a WebView's own.
pub fn is_of_a_webview(name: &str) -> bool {
    let name = comparable(name);
    name.starts_with(WEBVIEW2_PREFIX) || name.starts_with(WEBKIT_PREFIX)
}

/// Judges the names of the variables that are set, against the ones the launch keeps. The
/// names come sorted in the judgement, as they were set, so that what is said of them is the
/// same every time.
pub fn judge<'names>(set: impl IntoIterator<Item = &'names str>, kept: &[String]) -> Judgement {
    let mut judgement = Judgement::default();
    for name in set {
        if !is_of_a_webview(name) {
            continue;
        }
        let compared = comparable(name);
        if kept.iter().any(|wanted| comparable(wanted) == compared) {
            judgement.kept.push(name.to_owned());
        } else if PASSED.contains(&compared.as_ref()) {
            judgement.passed.push(name.to_owned());
        } else {
            judgement.refused.push(name.to_owned());
        }
    }
    judgement.refused.sort();
    judgement.kept.sort();
    judgement.passed.sort();
    judgement
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| (*name).to_owned()).collect()
    }

    #[test]
    fn the_variables_of_the_two_webviews_are_known_by_their_prefix() {
        for name in [
            "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS",
            "WEBVIEW2_BROWSER_EXECUTABLE_FOLDER",
            "WEBVIEW2_USER_DATA_FOLDER",
            "WEBVIEW2_RELEASE_CHANNEL_PREFERENCE",
            "WEBVIEW2_PIPE_FOR_SCRIPT_DEBUGGER",
            "WEBKIT_INSPECTOR_SERVER",
            "WEBKIT_INSPECTOR_HTTP_SERVER",
            "WEBKIT_EXEC_PATH",
            "WEBKIT_INJECTED_BUNDLE_PATH",
            "WEBKIT_DISABLE_SANDBOX_THIS_IS_DANGEROUS",
            "WEBKIT_DISABLE_COMPOSITING_MODE",
        ] {
            assert!(is_of_a_webview(name), "{name}");
        }
        for name in ["PATH", "HOME", "DLM_DIAGNOSTICS", "GDK_BACKEND", "XWEBKIT_"] {
            assert!(!is_of_a_webview(name), "{name}");
        }
        // A name in small letters is the variable on Windows, where the names of the
        // environment are read whatever their case, and another name on Linux and macOS.
        assert_eq!(
            is_of_a_webview("webkit_lower"),
            crate::platform::ENVIRONMENT_NAMES_IGNORE_CASE
        );
        assert_eq!(
            is_of_a_webview("webview2_additional_browser_arguments"),
            crate::platform::ENVIRONMENT_NAMES_IGNORE_CASE
        );
    }

    #[test]
    fn on_windows_the_case_of_a_name_does_not_tell_it_apart_and_elsewhere_it_does() {
        let judgement = judge(
            [
                "webview2_additional_browser_arguments",
                "Webkit_Disable_Compositing_Mode",
            ],
            &names(&["WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS"]),
        );
        if crate::platform::ENVIRONMENT_NAMES_IGNORE_CASE {
            // Kept under the name the launch gave, in capitals; passed as the knob it is; and
            // said as they were set.
            assert_eq!(judgement.kept, names(&["webview2_additional_browser_arguments"]));
            assert_eq!(judgement.passed, names(&["Webkit_Disable_Compositing_Mode"]));
            assert!(judgement.refused.is_empty(), "{judgement:?}");
        } else {
            assert_eq!(judgement, Judgement::default());
        }
    }

    #[test]
    fn an_environment_without_them_refuses_nothing() {
        let judgement = judge(["PATH", "HOME", "DLM_DIAGNOSTICS"], &[]);
        assert_eq!(judgement, Judgement::default());
    }

    #[test]
    fn a_variable_that_is_set_and_not_named_refuses_and_the_names_are_sorted() {
        let judgement = judge(
            [
                "PATH",
                "WEBVIEW2_USER_DATA_FOLDER",
                "WEBKIT_INSPECTOR_SERVER",
                "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS",
            ],
            &[],
        );
        assert_eq!(
            judgement.refused,
            names(&[
                "WEBKIT_INSPECTOR_SERVER",
                "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS",
                "WEBVIEW2_USER_DATA_FOLDER",
            ])
        );
        assert!(judgement.kept.is_empty() && judgement.passed.is_empty());
    }

    #[test]
    fn a_variable_the_launch_names_is_kept_and_no_other() {
        let kept = names(&["WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS"]);
        let judgement = judge(
            [
                "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS",
                "WEBVIEW2_USER_DATA_FOLDER",
            ],
            &kept,
        );
        assert_eq!(judgement.kept, names(&["WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS"]));
        assert_eq!(judgement.refused, names(&["WEBVIEW2_USER_DATA_FOLDER"]));
        // A name that is kept and not set is nothing to say.
        let judgement = judge(["PATH"], &kept);
        assert_eq!(judgement, Judgement::default());
    }

    #[test]
    fn the_two_variables_of_how_a_page_is_drawn_pass() {
        let judgement = judge(
            [
                "WEBKIT_DISABLE_COMPOSITING_MODE",
                "WEBKIT_DISABLE_DMABUF_RENDERER",
                "WEBKIT_DEBUG",
            ],
            &[],
        );
        assert_eq!(
            judgement.passed,
            names(&[
                "WEBKIT_DISABLE_COMPOSITING_MODE",
                "WEBKIT_DISABLE_DMABUF_RENDERER"
            ])
        );
        assert_eq!(judgement.refused, names(&["WEBKIT_DEBUG"]));
        // Naming one that passes keeps it, which says the same.
        let kept = names(&["WEBKIT_DISABLE_COMPOSITING_MODE"]);
        let judgement = judge(["WEBKIT_DISABLE_COMPOSITING_MODE"], &kept);
        assert_eq!(judgement.kept, kept);
        assert!(judgement.passed.is_empty());
    }
}
