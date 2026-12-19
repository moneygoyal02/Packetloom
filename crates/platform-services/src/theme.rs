//! Whether the system's taskbar, on which the tray icon sits, is light or dark, so that the
//! icon can be drawn to be seen on it (docs/phase-7-plan.md, section 4.1; docs/roadmap.md, D121).
//!
//! On Windows the user's setting `SystemUsesLightTheme`, under the Personalize key of their
//! settings, says so; it is read with the one registry call the rules allow (`RegGetValueW`,
//! D41), and where it is not there the taskbar is dark, as Windows has it by default. On other
//! systems the question is not asked and `Dark` is answered: the tray's icon there is the
//! system's own form (a template on macOS).

use std::io;

/// The taskbar's theme: what is behind the tray icon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Taskbar {
    /// A light taskbar: the icon is drawn dark.
    Light,
    /// A dark taskbar, the default: the icon is drawn white.
    Dark,
}

/// The theme of the taskbar of the system this program runs on, as it is now.
pub fn taskbar() -> Taskbar {
    taskbar_of_this_system()
}

#[cfg(windows)]
fn taskbar_of_this_system() -> Taskbar {
    taskbar_from(crate::windows::user_registry_value)
}

#[cfg(not(windows))]
fn taskbar_of_this_system() -> Taskbar {
    Taskbar::Dark
}

/// The key of the user's personalisation settings, and the value that says whether the system's
/// surfaces, the taskbar among them, are light.
const PERSONALIZE: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize";
const SYSTEM_USES_LIGHT_THEME: &str = "SystemUsesLightTheme";

/// A number of 32 bits, as Windows numbers the kinds of value.
const NUMBER: u32 = 4;

/// The taskbar's theme from the user's setting, read through `value`, which gives the kind and
/// the bytes of a value of the registry by its key and its name, or `None` if it is not there.
/// Light where the value is the number 1; dark otherwise, and where the value cannot be read.
pub fn taskbar_from(value: impl Fn(&str, &str) -> io::Result<Option<(u32, Vec<u8>)>>) -> Taskbar {
    match value(PERSONALIZE, SYSTEM_USES_LIGHT_THEME) {
        Ok(Some((NUMBER, bytes))) if bytes.len() >= 4 => {
            let number = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
            if number == 1 {
                Taskbar::Light
            } else {
                Taskbar::Dark
            }
        }
        _ => Taskbar::Dark,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setting(answer: Option<(u32, Vec<u8>)>) -> impl Fn(&str, &str) -> io::Result<Option<(u32, Vec<u8>)>> {
        move |key, name| {
            assert_eq!((key, name), (PERSONALIZE, SYSTEM_USES_LIGHT_THEME));
            Ok(answer.clone())
        }
    }

    #[test]
    fn a_light_system_theme_means_a_light_taskbar() {
        assert_eq!(
            taskbar_from(setting(Some((NUMBER, 1_u32.to_le_bytes().to_vec())))),
            Taskbar::Light
        );
    }

    #[test]
    fn a_dark_theme_an_absent_value_a_value_of_another_kind_and_a_refusal_mean_a_dark_taskbar() {
        assert_eq!(
            taskbar_from(setting(Some((NUMBER, 0_u32.to_le_bytes().to_vec())))),
            Taskbar::Dark
        );
        assert_eq!(taskbar_from(setting(None)), Taskbar::Dark);
        assert_eq!(taskbar_from(setting(Some((1, b"1\0".to_vec())))), Taskbar::Dark);
        assert_eq!(taskbar_from(setting(Some((NUMBER, vec![1])))), Taskbar::Dark);
        assert_eq!(
            taskbar_from(|_, _| Err(io::Error::other("the registry refused"))),
            Taskbar::Dark
        );
    }
}
