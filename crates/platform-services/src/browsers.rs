//! The browsers of the user, and the registration of this program's native-messaging host with
//! them (Phase 7, subphase 7F; docs/phase-7-plan.md, sections 4.9 and 16; docs/security.md,
//! section 7).
//!
//! A browser starts the host an extension names only if the user's own settings tell it where
//! the host's manifest is. That is all a registration is: a manifest, which is a small file of
//! JSON that names the program and the one extension that may start it, and the place where
//! the browser looks for it.
//!
//! | System | The manifest | What tells the browser |
//! |---|---|---|
//! | Windows | `browsers/<browser>.json` in the application's data folder | The unnamed value of `HKEY_CURRENT_USER\Software\<vendor>\NativeMessagingHosts\<host>`, which is the manifest's path. Brave reads Google Chrome's key, so the two share the key and the manifest `chrome.json` |
//! | Linux | `<host>.json` in the browser's folder for them, below the user's configuration folder | The file being there |
//! | macOS | `<host>.json` in the browser's folder for them, below `~/Library/Application Support` | The file being there |
//!
//! Everything is the user's own: the user's hive of the registry and never the machine's, the
//! user's folders and never the system's. Nothing is written for a browser of which no sign is
//! found, so that no key and no folder of a vendor is made that was not there; and removing a
//! registration removes the host's own key and manifest. On Windows the key of the hosts above
//! the host's own is left as it is, since other programs use it and it may have been there
//! before; on Linux and macOS the folder of the manifests goes when it holds nothing else.
//!
//! The rules, where each system keeps what, are pure functions of the places the system
//! reports ([`Places`]), tested on every system. On Linux and macOS the registration is built
//! and tested against folders of the tests' own; no browser has read it there yet.

use std::io;
use std::path::{Path, PathBuf};

/// The browsers this program registers its host with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Browser {
    Chrome,
    Edge,
    Brave,
    Firefox,
}

impl Browser {
    pub const ALL: [Self; 4] = [Self::Chrome, Self::Edge, Self::Brave, Self::Firefox];

    /// The browser's name in lower case: the name of its manifest in the data folder.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Chrome => "chrome",
            Self::Edge => "edge",
            Self::Brave => "brave",
            Self::Firefox => "firefox",
        }
    }

    /// The key below `Software` under which the browser looks for the hosts of the user on
    /// Windows: its vendor's.
    ///
    /// Brave looks under Google Chrome's: Brave 158 finds no host under its own key,
    /// `BraveSoftware\\Brave-Browser`, and finds one under Chrome's (its own log says so, with
    /// `--enable-logging`; seen on 2026-12-21, docs/roadmap.md, D129). The two browsers are
    /// registered and removed together on Windows, with one manifest.
    const fn vendor_key(self) -> &'static str {
        match self {
            Self::Chrome | Self::Brave => "Google\\Chrome",
            Self::Edge => "Microsoft\\Edge",
            Self::Firefox => "Mozilla",
        }
    }

    /// The name of the browser's manifest in the data folder, on Windows: Brave shares Chrome's
    /// (see [`Browser::vendor_key`]).
    const fn windows_file(self) -> &'static str {
        match self {
            Self::Chrome | Self::Brave => "chrome",
            Self::Edge => "edge",
            Self::Firefox => "firefox",
        }
    }
}

/// What a manifest says of the host: its name, the program, and who may start it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Host {
    /// The name an extension asks for: lower-case letters, digits, dots and underscores.
    pub name: String,
    pub description: String,
    /// The program the browser starts, by its whole path.
    pub program: PathBuf,
    /// The origins of the extension in the browsers built on Chromium, each as
    /// `chrome-extension://<id>/`.
    pub chromium_origins: Vec<String>,
    /// The ids of the add-on in Firefox.
    pub firefox_ids: Vec<String>,
}

impl Host {
    /// The manifest for one browser, as the browsers document it: the same but for the field
    /// that names who may start the host.
    pub fn manifest(&self, browser: Browser) -> String {
        let (allowed, callers) = match browser {
            Browser::Firefox => ("allowed_extensions", &self.firefox_ids),
            Browser::Chrome | Browser::Edge | Browser::Brave => ("allowed_origins", &self.chromium_origins),
        };
        let mut manifest = serde_json::Map::new();
        manifest.insert("name".to_owned(), self.name.clone().into());
        manifest.insert("description".to_owned(), self.description.clone().into());
        manifest.insert(
            "path".to_owned(),
            self.program.to_string_lossy().into_owned().into(),
        );
        manifest.insert("type".to_owned(), "stdio".into());
        manifest.insert(allowed.to_owned(), callers.clone().into());
        let mut text = serde_json::to_string_pretty(&serde_json::Value::Object(manifest)).unwrap_or_default();
        text.push('\n');
        text
    }

    /// Whether the name is one a browser takes, and one that can stand in a path and in a key
    /// without leading anywhere else: lower-case letters, digits, underscores, and dots that
    /// stand neither first, nor last, nor beside each other.
    fn has_a_plain_name(&self) -> bool {
        let name = self.name.as_str();
        !name.is_empty()
            && name.len() <= 255
            && name.bytes().all(|byte| {
                byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_' || byte == b'.'
            })
            && !name.starts_with('.')
            && !name.ends_with('.')
            && !name.contains("..")
    }
}

/// The places of one user that a registration reads and writes, as the system reports them. A
/// test names places of its own.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Places {
    /// Windows: where this program keeps its manifests, `browsers` in its data folder.
    pub manifests: PathBuf,
    /// Windows: the key of the user's hive below which the vendors keep theirs, `Software`.
    pub software_key: String,
    /// Windows: the folders programs are installed into, the user's own among them.
    pub program_folders: Vec<PathBuf>,
    /// Windows: the user's folders for what programs keep, on this machine and with the user.
    pub local_data: Option<PathBuf>,
    pub roaming_data: Option<PathBuf>,
    /// Linux and macOS: the user's folder for configuration (`~/.config`, or what
    /// `XDG_CONFIG_HOME` names; `~/Library/Application Support`), and the user's own folder.
    pub config: Option<PathBuf>,
    pub home: Option<PathBuf>,
}

impl Places {
    /// The places of the user who runs this process, with `manifests` for this program's own.
    pub fn of_the_user(manifests: PathBuf) -> Self {
        let folder = |variable: &str| {
            std::env::var_os(variable)
                .map(PathBuf::from)
                .filter(|folder| folder.is_absolute())
        };
        let base = directories::BaseDirs::new();
        Self {
            manifests,
            software_key: "Software".to_owned(),
            program_folders: ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"]
                .into_iter()
                .filter_map(folder)
                .collect(),
            local_data: folder("LOCALAPPDATA"),
            roaming_data: folder("APPDATA"),
            config: base.as_ref().map(|base| base.config_dir().to_path_buf()),
            home: base.as_ref().map(|base| base.home_dir().to_path_buf()),
        }
    }

    /// Windows: the key whose unnamed value tells `browser` where the manifest of `host` is.
    pub fn windows_key(&self, browser: Browser, host: &str) -> String {
        format!("{}\\{host}", self.windows_hosts_key(browser))
    }

    /// Windows: the key that holds the keys of the hosts registered with `browser`.
    pub fn windows_hosts_key(&self, browser: Browser) -> String {
        format!(
            "{}\\{}\\NativeMessagingHosts",
            self.software_key,
            browser.vendor_key()
        )
    }

    /// Windows: this program's manifest for `browser`; Chrome and Brave share one.
    pub fn windows_manifest(&self, browser: Browser) -> PathBuf {
        self.manifests.join(format!("{}.json", browser.windows_file()))
    }

    /// Windows: what is there where `browser` is installed, or has been run by this user: its
    /// program in one of the folders for programs, or its folder of the user's data.
    pub fn windows_signs(&self, browser: Browser) -> Vec<PathBuf> {
        let (program, data): (&[&str], (Option<&PathBuf>, &[&str])) = match browser {
            Browser::Chrome => (
                &["Google", "Chrome", "Application", "chrome.exe"],
                (self.local_data.as_ref(), &["Google", "Chrome", "User Data"]),
            ),
            Browser::Edge => (
                &["Microsoft", "Edge", "Application", "msedge.exe"],
                (self.local_data.as_ref(), &["Microsoft", "Edge", "User Data"]),
            ),
            Browser::Brave => (
                &["BraveSoftware", "Brave-Browser", "Application", "brave.exe"],
                (
                    self.local_data.as_ref(),
                    &["BraveSoftware", "Brave-Browser", "User Data"],
                ),
            ),
            Browser::Firefox => (
                &["Mozilla Firefox", "firefox.exe"],
                (self.roaming_data.as_ref(), &["Mozilla", "Firefox", "Profiles"]),
            ),
        };
        let below = |folder: &Path, parts: &[&str]| {
            parts
                .iter()
                .fold(folder.to_path_buf(), |path, part| path.join(part))
        };
        let mut signs: Vec<PathBuf> = self
            .program_folders
            .iter()
            .map(|folder| below(folder, program))
            .collect();
        if let (Some(folder), parts) = data {
            signs.push(below(folder, parts));
        }
        signs
    }

    /// Linux: the folder in which `browser` looks for the manifests of the user's hosts. Its
    /// parent is the browser's own folder, which is there once the user has run the browser.
    pub fn linux_folder(&self, browser: Browser) -> Option<PathBuf> {
        let config = self.config.as_ref();
        match browser {
            Browser::Chrome => config.map(|config| config.join("google-chrome").join("NativeMessagingHosts")),
            Browser::Edge => config.map(|config| config.join("microsoft-edge").join("NativeMessagingHosts")),
            Browser::Brave => config.map(|config| {
                config
                    .join("BraveSoftware")
                    .join("Brave-Browser")
                    .join("NativeMessagingHosts")
            }),
            Browser::Firefox => self
                .home
                .as_ref()
                .map(|home| home.join(".mozilla").join("native-messaging-hosts")),
        }
    }

    /// macOS: the same, below the user's `Library/Application Support`.
    pub fn macos_folder(&self, browser: Browser) -> Option<PathBuf> {
        let support = self.config.as_ref()?;
        Some(match browser {
            Browser::Chrome => support.join("Google").join("Chrome").join("NativeMessagingHosts"),
            Browser::Edge => support.join("Microsoft Edge").join("NativeMessagingHosts"),
            Browser::Brave => support
                .join("BraveSoftware")
                .join("Brave-Browser")
                .join("NativeMessagingHosts"),
            Browser::Firefox => support.join("Mozilla").join("NativeMessagingHosts"),
        })
    }
}

/// How one browser stands to this program's host.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct State {
    /// A sign of the browser was found for this user.
    pub installed: bool,
    /// The browser is told of a manifest that names this program: an extension that asks for
    /// the host is given it.
    pub registered: bool,
    /// The browser is told of a manifest of this host that is not this program's, or names
    /// another program: another copy of the application registered itself. What it names.
    pub other: Option<String>,
}

/// Registers one host with the browsers of one user, removes the registration, and says how
/// each browser stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Registrar {
    host: Host,
    places: Places,
}

impl Registrar {
    /// # Errors
    ///
    /// If the name of the host is not one a browser takes.
    pub fn new(host: Host, places: Places) -> io::Result<Self> {
        if !host.has_a_plain_name() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "the name of the host is not one a browser takes",
            ));
        }
        Ok(Self { host, places })
    }

    /// The program the browsers are told to start.
    pub fn program(&self) -> &Path {
        &self.host.program
    }

    /// Tells `browser` where the manifest is, and writes the manifest.
    ///
    /// # Errors
    ///
    /// `NotFound` if the program the manifest would name is not there, or if no sign of the
    /// browser is found for this user: nothing is written then. Otherwise what the system
    /// says of the writing.
    pub fn register(&self, browser: Browser) -> io::Result<()> {
        if !self.host.program.is_file() {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "the program a browser would start is not where it is expected",
            ));
        }
        if !self.is_installed(browser) {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "no sign of the browser was found for this user",
            ));
        }
        self.write(browser)
    }

    /// Whether a sign of `browser` is found for this user.
    pub fn is_installed(&self, browser: Browser) -> bool {
        self.signs(browser).iter().any(|sign| sign.exists())
    }

    /// The manifest at `file` is written whole or not at all: beside its place first, and
    /// moved there.
    fn write_manifest(&self, browser: Browser, file: &Path) -> io::Result<()> {
        if let Some(folder) = file.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let beside = file.with_extension("json.new");
        std::fs::write(&beside, self.host.manifest(browser))?;
        std::fs::rename(&beside, file).inspect_err(|_| {
            let _ = std::fs::remove_file(&beside);
        })
    }

    /// Whether the manifest at `file` names this program.
    fn names_this_program(&self, file: &Path) -> bool {
        program_named_by(file).is_some_and(|program| same_path(&program, &self.host.program))
    }
}

/// The program a manifest names, if the file is a manifest.
fn program_named_by(manifest: &Path) -> Option<PathBuf> {
    let text = std::fs::read_to_string(manifest).ok()?;
    let manifest: serde_json::Value = serde_json::from_str(&text).ok()?;
    manifest.get("path")?.as_str().map(PathBuf::from)
}

/// Whether two paths are the same, as the system that keeps them compares names: Windows
/// without regard to the case of a letter. For the mark of a first start as well
/// (`apps/engine`, `registering.rs`), which names the bridge by its path.
pub fn same_path(one: &Path, other: &Path) -> bool {
    if cfg!(windows) {
        one.to_string_lossy().to_lowercase() == other.to_string_lossy().to_lowercase()
    } else {
        one == other
    }
}

#[cfg(windows)]
impl Registrar {
    fn signs(&self, browser: Browser) -> Vec<PathBuf> {
        self.places.windows_signs(browser)
    }

    fn write(&self, browser: Browser) -> io::Result<()> {
        let manifest = self.places.windows_manifest(browser);
        let Some(path) = manifest.to_str() else {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "the path of the manifest cannot be written as text",
            ));
        };
        self.write_manifest(browser, &manifest)?;
        crate::windows::set_user_registry_text(&self.places.windows_key(browser, &self.host.name), path)
    }

    /// How `browser` stands to the host.
    ///
    /// # Errors
    ///
    /// What the system says where the registry cannot be read.
    pub fn state(&self, browser: Browser) -> io::Result<State> {
        let key = self.places.windows_key(browser, &self.host.name);
        let told = crate::windows::user_registry_value(&key, "")?.map(|(_, bytes)| text_of(&bytes));
        let ours = self.places.windows_manifest(browser);
        let registered = told
            .as_deref()
            .is_some_and(|told| same_path(Path::new(told), &ours) && self.names_this_program(&ours));
        Ok(State {
            installed: self.is_installed(browser),
            registered,
            other: told.filter(|_| !registered),
        })
    }

    /// Removes the registration with `browser`: the key that tells the browser, whoever wrote
    /// it, this program's manifest, and the folder of the manifests where it holds nothing else.
    ///
    /// The key of the browser's hosts, `NativeMessagingHosts`, stays where it is, empty or not:
    /// other programs register their hosts below it as well, and whether it was there before
    /// this program's registration nothing can tell afterwards. A key the user had is not
    /// removed on the ground that it is empty now.
    ///
    /// # Errors
    ///
    /// What the system says where the key or the file cannot be removed.
    pub fn unregister(&self, browser: Browser) -> io::Result<()> {
        crate::windows::delete_user_registry_key(&self.places.windows_key(browser, &self.host.name))?;
        match std::fs::remove_file(self.places.windows_manifest(browser)) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
            _ => {}
        }
        // The folder goes with the last manifest: the system removes no folder that holds
        // anything.
        let _ = std::fs::remove_dir(&self.places.manifests);
        Ok(())
    }
}

/// The text of a value of the registry that is text: 16-bit units up to the zero at its end.
#[cfg(windows)]
fn text_of(bytes: &[u8]) -> String {
    let units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| u16::from_le_bytes(*pair))
        .take_while(|unit| *unit != 0)
        .collect();
    String::from_utf16_lossy(&units)
}

#[cfg(not(windows))]
impl Registrar {
    /// The folder in which `browser` looks for manifests, on this system.
    fn folder(&self, browser: Browser) -> Option<PathBuf> {
        if cfg!(target_os = "macos") {
            self.places.macos_folder(browser)
        } else {
            self.places.linux_folder(browser)
        }
    }

    fn manifest(&self, browser: Browser) -> io::Result<PathBuf> {
        self.folder(browser)
            .map(|folder| folder.join(format!("{}.json", self.host.name)))
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "the user's folders are not known"))
    }

    /// The browser's own folder, which is there once the user has run the browser.
    fn signs(&self, browser: Browser) -> Vec<PathBuf> {
        self.folder(browser)
            .and_then(|folder| folder.parent().map(Path::to_path_buf))
            .into_iter()
            .collect()
    }

    fn write(&self, browser: Browser) -> io::Result<()> {
        self.write_manifest(browser, &self.manifest(browser)?)
    }

    /// How `browser` stands to the host.
    ///
    /// # Errors
    ///
    /// None on these systems; the form is that of Windows, where the registry is read.
    pub fn state(&self, browser: Browser) -> io::Result<State> {
        let manifest = self.manifest(browser).ok().filter(|manifest| manifest.is_file());
        let registered = manifest
            .as_deref()
            .is_some_and(|manifest| self.names_this_program(manifest));
        Ok(State {
            installed: self.is_installed(browser),
            registered,
            other: manifest
                .filter(|_| !registered)
                .map(|manifest| manifest.to_string_lossy().into_owned()),
        })
    }

    /// Removes the registration with `browser`: the manifest in the browser's folder for
    /// them, whoever wrote it, and that folder if it holds nothing else.
    ///
    /// # Errors
    ///
    /// What the system says where the file cannot be removed.
    pub fn unregister(&self, browser: Browser) -> io::Result<()> {
        let manifest = self.manifest(browser)?;
        match std::fs::remove_file(&manifest) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
            _ => {}
        }
        if let Some(folder) = manifest.parent() {
            let _ = std::fs::remove_dir(folder);
        }
        Ok(())
    }
}

/// Places of a test's own, for the tests of this crate and of the crates above it: the feature
/// `testing`, which no program is built with (`xtask/src/graph.rs`).
#[cfg(any(test, feature = "testing"))]
pub mod testing {
    use std::io;
    use std::path::{Path, PathBuf};

    use super::{Browser, Places};

    /// The key of the user's hive below which every test keeps its own, on Windows.
    const KEY_OF_THE_TESTS: &str = "Software\\in.moneygoyal.packetloom.tests";

    /// The places of one test: folders below a folder of the test's, and on Windows a key of
    /// the test's own in the user's hive, so that no key of a browser is read or written.
    /// What a registration leaves below that key is removed when this is let go of; a test
    /// takes back what it registered first, or fails then.
    #[derive(Debug)]
    pub struct TestPlaces {
        places: Places,
    }

    impl TestPlaces {
        pub fn below(root: &Path) -> Self {
            let moment = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |since| since.as_nanos());
            Self {
                places: Places {
                    manifests: root.join("data").join("browsers"),
                    software_key: format!("{KEY_OF_THE_TESTS}\\{}-{moment:x}", std::process::id()),
                    program_folders: vec![root.join("programs")],
                    local_data: Some(root.join("local")),
                    roaming_data: Some(root.join("roaming")),
                    config: Some(root.join("config")),
                    home: Some(root.join("home")),
                },
            }
        }

        pub fn places(&self) -> Places {
            self.places.clone()
        }

        /// Makes what `browser` is found by on this system: its program on Windows, its own
        /// folder of the user's elsewhere.
        ///
        /// # Errors
        ///
        /// What the system says where it cannot be made.
        pub fn put_there(&self, browser: Browser) -> io::Result<()> {
            let sign = self.sign_of(browser);
            if cfg!(windows) {
                if let Some(folder) = sign.parent() {
                    std::fs::create_dir_all(folder)?;
                }
                std::fs::write(sign, b"")
            } else {
                std::fs::create_dir_all(sign)
            }
        }

        fn sign_of(&self, browser: Browser) -> PathBuf {
            if cfg!(windows) {
                self.places
                    .windows_signs(browser)
                    .into_iter()
                    .next()
                    .unwrap_or_default()
            } else {
                let folder = if cfg!(target_os = "macos") {
                    self.places.macos_folder(browser)
                } else {
                    self.places.linux_folder(browser)
                };
                folder
                    .and_then(|folder| folder.parent().map(Path::to_path_buf))
                    .unwrap_or_default()
            }
        }
    }

    impl Drop for TestPlaces {
        fn drop(&mut self) {
            // The keys of the vendors, which the first registration made on its way to its
            // own, from the lowest up; then the test's key, and the key of the tests where no
            // other test has one below it. A test that ends with a registration below its key
            // fails here, unless it is failing already: the key of the host holds every key
            // above it up (none is removed with keys below it), and the key of the tests would
            // outlive the run, which the end-to-end script with the browsers refuses when it
            // reads the user's hive before its own run (ci #154 on the Windows runner, where
            // the one test that left a registration ran before the script).
            #[cfg(windows)]
            {
                let software = &self.places.software_key;
                for browser in Browser::ALL {
                    let _ = crate::windows::delete_user_registry_key(&self.places.windows_hosts_key(browser));
                    let mut key = format!("{software}\\{}", browser.vendor_key());
                    while key.len() > software.len() {
                        let _ = crate::windows::delete_user_registry_key(&key);
                        match key.rsplit_once('\\') {
                            Some((above, _)) => key = above.to_owned(),
                            None => break,
                        }
                    }
                }
                let own = crate::windows::delete_user_registry_key(software);
                let _ = crate::windows::delete_user_registry_key(KEY_OF_THE_TESTS);
                if let Err(error) = own
                    && !std::thread::panicking()
                {
                    panic!(
                        "the test ended with a registration below its key of the user's hive, {software}, which could not be removed: {error}"
                    );
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a_host(program: &Path) -> Host {
        Host {
            name: "an.example_host".to_owned(),
            description: "An example".to_owned(),
            program: program.to_path_buf(),
            chromium_origins: vec!["chrome-extension://abcdefghijklmnopabcdefghijklmnop/".to_owned()],
            firefox_ids: vec!["example@example.org".to_owned()],
        }
    }

    fn json_of(text: &str) -> serde_json::Value {
        serde_json::from_str(text).unwrap()
    }

    #[test]
    fn the_manifest_names_the_program_and_the_one_extension_that_may_start_it() {
        let program = Path::new("a folder").join("the bridge");
        let host = a_host(&program);
        for browser in [Browser::Chrome, Browser::Edge, Browser::Brave] {
            assert_eq!(
                json_of(&host.manifest(browser)),
                serde_json::json!({
                    "name": "an.example_host",
                    "description": "An example",
                    "path": program.to_string_lossy(),
                    "type": "stdio",
                    "allowed_origins": ["chrome-extension://abcdefghijklmnopabcdefghijklmnop/"],
                }),
                "{browser:?}"
            );
        }
        assert_eq!(
            json_of(&host.manifest(Browser::Firefox)),
            serde_json::json!({
                "name": "an.example_host",
                "description": "An example",
                "path": program.to_string_lossy(),
                "type": "stdio",
                "allowed_extensions": ["example@example.org"],
            })
        );
        // A file of text that ends in a line break.
        assert!(host.manifest(Browser::Edge).ends_with("}\n"));
    }

    #[test]
    fn a_host_whose_name_could_lead_elsewhere_is_refused() {
        for name in [
            "",
            "Upper.case",
            "with space",
            ".leading",
            "trailing.",
            "two..dots",
            "a\\b",
            "a/b",
            "..",
            "a.host\0",
        ] {
            let mut host = a_host(Path::new("program"));
            host.name = name.to_owned();
            let refused = Registrar::new(host, Places::default()).unwrap_err();
            assert_eq!(refused.kind(), io::ErrorKind::InvalidInput, "{name:?}");
        }
        assert!(Registrar::new(a_host(Path::new("program")), Places::default()).is_ok());
    }

    #[test]
    fn each_system_keeps_a_registration_where_its_browsers_look_for_it() {
        let places = Places {
            manifests: PathBuf::from("data").join("browsers"),
            software_key: "Software".to_owned(),
            program_folders: vec![PathBuf::from("programs"), PathBuf::from("local")],
            local_data: Some(PathBuf::from("local")),
            roaming_data: Some(PathBuf::from("roaming")),
            config: Some(PathBuf::from("config")),
            home: Some(PathBuf::from("home")),
        };
        let path = |parts: &[&str]| parts.iter().collect::<PathBuf>();

        // Windows: a key in the user's hive for each browser, and one file for each in the
        // data folder.
        let keys: Vec<String> = Browser::ALL
            .iter()
            .map(|browser| places.windows_key(*browser, "a.host"))
            .collect();
        assert_eq!(
            keys,
            [
                "Software\\Google\\Chrome\\NativeMessagingHosts\\a.host",
                "Software\\Microsoft\\Edge\\NativeMessagingHosts\\a.host",
                // Brave reads Chrome's on Windows.
                "Software\\Google\\Chrome\\NativeMessagingHosts\\a.host",
                "Software\\Mozilla\\NativeMessagingHosts\\a.host",
            ]
        );
        assert_eq!(
            places.windows_manifest(Browser::Brave),
            path(&["data", "browsers", "chrome.json"])
        );
        assert_eq!(
            places.windows_manifest(Browser::Firefox),
            path(&["data", "browsers", "firefox.json"])
        );
        assert_eq!(
            places.windows_signs(Browser::Edge),
            [
                path(&["programs", "Microsoft", "Edge", "Application", "msedge.exe"]),
                path(&["local", "Microsoft", "Edge", "Application", "msedge.exe"]),
                path(&["local", "Microsoft", "Edge", "User Data"]),
            ]
        );
        assert_eq!(
            places.windows_signs(Browser::Firefox).last(),
            Some(&path(&["roaming", "Mozilla", "Firefox", "Profiles"]))
        );

        // Linux and macOS: the browser's own folder for the manifests of the user's hosts.
        let linux: Vec<PathBuf> = Browser::ALL
            .iter()
            .map(|browser| places.linux_folder(*browser).unwrap())
            .collect();
        assert_eq!(
            linux,
            [
                path(&["config", "google-chrome", "NativeMessagingHosts"]),
                path(&["config", "microsoft-edge", "NativeMessagingHosts"]),
                path(&["config", "BraveSoftware", "Brave-Browser", "NativeMessagingHosts"]),
                path(&["home", ".mozilla", "native-messaging-hosts"]),
            ]
        );
        let macos: Vec<PathBuf> = Browser::ALL
            .iter()
            .map(|browser| places.macos_folder(*browser).unwrap())
            .collect();
        assert_eq!(
            macos,
            [
                path(&["config", "Google", "Chrome", "NativeMessagingHosts"]),
                path(&["config", "Microsoft Edge", "NativeMessagingHosts"]),
                path(&["config", "BraveSoftware", "Brave-Browser", "NativeMessagingHosts"]),
                path(&["config", "Mozilla", "NativeMessagingHosts"]),
            ]
        );
        // Where the user's folders are not known, there is no place.
        assert_eq!(Places::default().linux_folder(Browser::Firefox), None);
        assert_eq!(Places::default().macos_folder(Browser::Chrome), None);
    }

    #[cfg(windows)]
    #[test]
    fn a_registration_is_made_read_and_removed_and_nothing_of_it_stays() {
        use crate::windows::{delete_user_registry_key, set_user_registry_text, user_registry_value};

        let folder = test_support::scratch_dir();
        let below = |parts: &[&str]| {
            parts
                .iter()
                .fold(folder.path().to_path_buf(), |path, part| path.join(part))
        };
        let program = below(&["program", "the-bridge.exe"]);
        std::fs::create_dir_all(program.parent().unwrap()).unwrap();
        std::fs::write(&program, b"a program").unwrap();
        // A key of these tests' own in the user's hive, of this run: no browser's key is touched.
        let shared = "Software\\in.moneygoyal.packetloom.tests";
        let software = format!(
            "{shared}\\browsers-{}-{:x}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let places = Places {
            manifests: below(&["data", "browsers"]),
            software_key: software.clone(),
            program_folders: vec![below(&["programs"])],
            local_data: Some(below(&["local"])),
            roaming_data: Some(below(&["roaming"])),
            config: None,
            home: None,
        };
        let registrar = Registrar::new(a_host(&program), places.clone()).unwrap();
        let told = |browser: Browser| {
            user_registry_value(&places.windows_key(browser, "an.example_host"), "")
                .unwrap()
                .map(|(_, bytes)| text_of(&bytes))
        };

        // No browser is there: none is registered, and none can be; nothing is written.
        for browser in Browser::ALL {
            assert_eq!(
                registrar.state(browser).unwrap(),
                State {
                    installed: false,
                    registered: false,
                    other: None
                }
            );
            assert_eq!(
                registrar.register(browser).unwrap_err().kind(),
                io::ErrorKind::NotFound
            );
            assert_eq!(told(browser), None);
        }
        assert!(!places.manifests.exists());

        // Edge by its program, Brave by the user's data, Firefox by its profiles.
        let edge = below(&["programs", "Microsoft", "Edge", "Application"]);
        std::fs::create_dir_all(&edge).unwrap();
        std::fs::write(edge.join("msedge.exe"), b"").unwrap();
        std::fs::create_dir_all(below(&["local", "BraveSoftware", "Brave-Browser", "User Data"])).unwrap();
        std::fs::create_dir_all(below(&["roaming", "Mozilla", "Firefox", "Profiles"])).unwrap();
        assert!(registrar.state(Browser::Edge).unwrap().installed);
        assert!(!registrar.state(Browser::Chrome).unwrap().installed);

        // Registered: the manifest in the data folder, and the key that names it.
        registrar.register(Browser::Edge).unwrap();
        registrar.register(Browser::Firefox).unwrap();
        let manifest = places.windows_manifest(Browser::Edge);
        assert_eq!(told(Browser::Edge).as_deref(), manifest.to_str());
        let written = json_of(&std::fs::read_to_string(&manifest).unwrap());
        assert_eq!(written["path"], program.to_str().unwrap());
        assert_eq!(
            written["allowed_origins"][0],
            "chrome-extension://abcdefghijklmnopabcdefghijklmnop/"
        );
        let firefox = json_of(&std::fs::read_to_string(places.windows_manifest(Browser::Firefox)).unwrap());
        assert_eq!(firefox["allowed_extensions"][0], "example@example.org");
        assert_eq!(
            registrar.state(Browser::Edge).unwrap(),
            State {
                installed: true,
                registered: true,
                other: None
            }
        );
        // A second time is the same.
        registrar.register(Browser::Edge).unwrap();
        assert!(registrar.state(Browser::Edge).unwrap().registered);

        // A registration that is another copy's: the key names another manifest. It is said,
        // and registering takes it over.
        let key_of_brave = places.windows_key(Browser::Brave, "an.example_host");
        set_user_registry_text(&key_of_brave, "C:\\elsewhere\\brave.json").unwrap();
        assert_eq!(
            registrar.state(Browser::Brave).unwrap(),
            State {
                installed: true,
                registered: false,
                other: Some("C:\\elsewhere\\brave.json".to_owned())
            }
        );
        registrar.register(Browser::Brave).unwrap();
        assert!(registrar.state(Browser::Brave).unwrap().registered);
        // Brave reads Chrome's key on Windows: the two are registered together, with one
        // manifest, whether Chrome is there or not.
        assert_eq!(told(Browser::Chrome), told(Browser::Brave));
        assert!(registrar.state(Browser::Chrome).unwrap().registered);
        assert!(!places.manifests.join("brave.json").exists());
        // And a manifest of this program's that names another program, as after the program
        // was moved: not registered, until it is registered again.
        let moved = Registrar::new(a_host(&below(&["program", "another.exe"])), places.clone()).unwrap();
        let state = moved.state(Browser::Brave).unwrap();
        assert_eq!((state.registered, state.other.is_some()), (false, true));
        assert_eq!(
            moved.register(Browser::Brave).unwrap_err().kind(),
            io::ErrorKind::NotFound,
            "a program that is not there is registered nowhere"
        );

        // Removed: the key and the manifest, and the folder of the manifests with the last of
        // them. The key of the hosts stays, whatever is below it: it may have been the user's.
        let another = format!("{}\\another.host", places.windows_hosts_key(Browser::Edge));
        set_user_registry_text(&another, "C:\\another\\host.json").unwrap();
        for browser in [Browser::Edge, Browser::Firefox, Browser::Brave, Browser::Chrome] {
            registrar.unregister(browser).unwrap();
            assert_eq!(told(browser), None, "{browser:?}");
            assert!(!places.windows_manifest(browser).exists(), "{browser:?}");
            assert!(!registrar.state(browser).unwrap().registered, "{browser:?}");
        }
        assert!(!places.manifests.exists());
        assert!(below(&["data"]).exists());
        // The other host of Edge is as it was; the keys of the hosts of the three are there,
        // the empty ones too.
        assert!(user_registry_value(&another, "").unwrap().is_some());

        // What the test itself made in the hive goes, from the lowest key up.
        assert!(delete_user_registry_key(&another).unwrap());
        for key in [
            places.windows_hosts_key(Browser::Firefox),
            places.windows_hosts_key(Browser::Chrome),
            places.windows_hosts_key(Browser::Edge),
            format!("{software}\\Microsoft\\Edge"),
            format!("{software}\\Microsoft"),
            format!("{software}\\Mozilla"),
            format!("{software}\\Google\\Chrome"),
            format!("{software}\\Google"),
            software.clone(),
        ] {
            assert!(delete_user_registry_key(&key).unwrap(), "{key}");
        }
        let _ = delete_user_registry_key(shared);
    }

    #[cfg(not(windows))]
    #[test]
    fn a_registration_is_made_read_and_removed_and_nothing_of_it_stays() {
        let folder = test_support::scratch_dir();
        let program = folder.path().join("program").join("the-bridge");
        std::fs::create_dir_all(program.parent().unwrap()).unwrap();
        std::fs::write(&program, b"a program").unwrap();
        let places = Places {
            config: Some(folder.path().join("config")),
            home: Some(folder.path().join("home")),
            ..Places::default()
        };
        let registrar = Registrar::new(a_host(&program), places).unwrap();

        // No browser is there: none is registered, and none can be; nothing is written.
        for browser in Browser::ALL {
            assert_eq!(
                registrar.state(browser).unwrap(),
                State {
                    installed: false,
                    registered: false,
                    other: None
                }
            );
            assert_eq!(
                registrar.register(browser).unwrap_err().kind(),
                io::ErrorKind::NotFound
            );
        }
        assert!(!folder.path().join("config").exists());

        // A browser is there once its own folder is: the parent of the folder for manifests.
        let manifests_of = |browser: Browser| registrar.folder(browser).unwrap();
        for browser in [Browser::Chrome, Browser::Firefox] {
            std::fs::create_dir_all(manifests_of(browser).parent().unwrap()).unwrap();
            assert!(registrar.state(browser).unwrap().installed);
            registrar.register(browser).unwrap();
            let manifest = manifests_of(browser).join("an.example_host.json");
            let written = json_of(&std::fs::read_to_string(&manifest).unwrap());
            assert_eq!(written["path"], program.to_str().unwrap());
            assert_eq!(
                registrar.state(browser).unwrap(),
                State {
                    installed: true,
                    registered: true,
                    other: None
                }
            );
        }
        assert!(!registrar.state(Browser::Edge).unwrap().installed);

        // A manifest that names another program is another copy's: said, and taken over.
        let manifest = manifests_of(Browser::Chrome).join("an.example_host.json");
        std::fs::write(
            &manifest,
            r#"{"name":"an.example_host","path":"/elsewhere/bridge"}"#,
        )
        .unwrap();
        let state = registrar.state(Browser::Chrome).unwrap();
        assert_eq!(
            (state.registered, state.other.as_deref()),
            (false, manifest.to_str())
        );
        registrar.register(Browser::Chrome).unwrap();
        assert!(registrar.state(Browser::Chrome).unwrap().registered);

        // Removed: the manifest, and the folder for manifests where it holds nothing else.
        let other = manifests_of(Browser::Firefox).join("another.host.json");
        std::fs::write(&other, "{}").unwrap();
        for browser in Browser::ALL {
            registrar.unregister(browser).unwrap();
            assert!(!registrar.state(browser).unwrap().registered, "{browser:?}");
        }
        assert!(!manifests_of(Browser::Chrome).exists());
        assert!(manifests_of(Browser::Chrome).parent().unwrap().exists());
        assert!(
            other.exists(),
            "the manifest of another host is nobody's to remove"
        );
    }
}
