//! The system's own setting for proxies, as the system keeps it
//! (docs/phase-4d-plan.md, section 4.4).
//!
//! What is here reads and hands on. It reads the setting when it is asked, which is when a
//! download starts or is taken up again: nothing watches the setting, and nothing here ever
//! writes it. Reading it opens no connection.
//!
//! The values come as the system keeps them, a number and a few texts. What they mean, which
//! proxy for which source and which hosts need none, is decided by the network layer, by rules
//! that take these values and are the same on every system, so that the rules for Windows can be
//! tested on Linux and the other way round.
//!
//! | System | Where the setting is |
//! |---|---|
//! | Windows | The user's Internet settings in the registry: whether a proxy is on, its address, the hosts that need none, the address of a proxy script, and whether a proxy is to be detected automatically |
//! | Linux | The environment of the process: `HTTPS_PROXY`, `HTTP_PROXY`, `ALL_PROXY` and `NO_PROXY`, in capitals or in small letters |
//! | macOS | The network settings of the user's current location, as the SystemConfiguration framework reports them (`SCDynamicStoreCopyProxies`; Phase 11, subphase 11C; docs/roadmap.md, D46): a proxy for `http`, one for `https`, a SOCKS proxy, a proxy script, automatic discovery, and the hosts that need none |

use std::io;

/// The values of the system's setting for proxies, as the system keeps them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SystemProxyValues {
    /// Windows: the Internet settings of the user who runs the program.
    Windows(WindowsProxyValues),
    /// The environment variables of the process.
    Environment(ProxyEnvironment),
    /// macOS: the network settings of the user's current location.
    MacOs(MacOsProxyValues),
    /// The setting of this system is not read.
    NotRead,
}

/// What macOS keeps of the proxies in the network settings of the user's current location.
/// A proxy that is switched off is `None`, as is one without a host.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MacOsProxyValues {
    /// `HTTPEnable`, `HTTPProxy` and `HTTPPort`: the proxy for `http` sources.
    pub http: Option<ProxyEndpoint>,
    /// `HTTPSEnable`, `HTTPSProxy` and `HTTPSPort`: the proxy for `https` sources.
    pub https: Option<ProxyEndpoint>,
    /// `SOCKSEnable`, `SOCKSProxy` and `SOCKSPort`: the SOCKS proxy, for every source that
    /// has no proxy of its kind.
    pub socks: Option<ProxyEndpoint>,
    /// `ProxyAutoConfigEnable` and `ProxyAutoConfigURLString`: the address of a proxy script,
    /// where one is switched on.
    pub script: Option<String>,
    /// `ProxyAutoDiscoveryEnable`: whether the system is set to look for a proxy on the network.
    pub discovers: bool,
    /// `ExceptionsList`: the hosts the user listed as needing no proxy, each entry as the user
    /// typed it (`*.local` and `169.254/16` on a Mac as installed). The bindings hand the list
    /// out untyped, and it is given its type in the one place that may (`unix.rs`; D164,
    /// point 7); an entry that is no text is left out here. What an entry means is the network
    /// layer's to say, by the convention of macOS.
    pub exceptions: Vec<String>,
    /// `ExcludeSimpleHostnames`: whether a name without a dot needs no proxy.
    pub excludes_simple_hostnames: bool,
}

/// A proxy of the macOS settings: its host as typed, and its port where one is set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProxyEndpoint {
    pub host: String,
    pub port: Option<u16>,
}

/// What Windows keeps for the user under `Internet Settings`. A value that is not there is `None`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WindowsProxyValues {
    /// `ProxyEnable`: not zero if a proxy is switched on.
    pub enabled: Option<u32>,
    /// `ProxyServer`: the address of the proxy, one for all sources or one for each kind.
    pub server: Option<String>,
    /// `ProxyOverride`: the hosts that are reached without the proxy.
    pub bypass: Option<String>,
    /// `AutoConfigURL`: the address of a proxy script.
    pub script: Option<String>,
    /// The flags of the settings of the connection. Windows keeps here, and nowhere as a value
    /// of its own, whether a proxy is to be detected automatically. Which flag says so is a rule
    /// of the network layer, like everything else these values mean.
    pub connection_flags: Option<u8>,
}

/// The variables of the environment that name proxies, each as it is set. Of a variable that is
/// set in capitals and in small letters, the one in capitals is taken. One that is empty counts
/// as not set.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ProxyEnvironment {
    pub https_proxy: Option<String>,
    pub http_proxy: Option<String>,
    pub all_proxy: Option<String>,
    pub no_proxy: Option<String>,
}

/// Whether the setting of the system this program runs on is read at all. Where it is not, an
/// engine has to be told which proxy to use, or that it is to use none.
pub const fn system_setting_is_read() -> bool {
    cfg!(any(windows, target_os = "linux", target_os = "macos"))
}

/// Reads the setting of the system this program runs on.
///
/// # Errors
///
/// If the system refuses to answer, or keeps a value in a form that cannot be read.
pub fn system_proxy_values() -> io::Result<SystemProxyValues> {
    values_of_this_system()
}

#[cfg(windows)]
fn values_of_this_system() -> io::Result<SystemProxyValues> {
    windows_values_from(crate::windows::user_registry_value).map(SystemProxyValues::Windows)
}

#[cfg(target_os = "linux")]
fn values_of_this_system() -> io::Result<SystemProxyValues> {
    Ok(SystemProxyValues::Environment(environment_from(|name| {
        std::env::var(name).ok()
    })))
}

#[cfg(target_os = "macos")]
fn values_of_this_system() -> io::Result<SystemProxyValues> {
    macos::values().map(SystemProxyValues::MacOs)
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
fn values_of_this_system() -> io::Result<SystemProxyValues> {
    Ok(SystemProxyValues::NotRead)
}

/// macOS: the proxies of the network settings, read through the SystemConfiguration framework
/// in safe code: a dynamic store of the system's is asked for the proxies of the current
/// location, and the few values of the dictionary it answers with are read by name. Nothing
/// is watched, and nothing is written. The one list among the values, the hosts that need no
/// proxy, is handed out untyped and is given its type in `unix.rs` (D164, point 7), the one
/// call of this reading that is not safe code.
#[cfg(target_os = "macos")]
mod macos {
    use std::io;

    use system_configuration::core_foundation::array::CFArray;
    use system_configuration::core_foundation::base::CFType;
    use system_configuration::core_foundation::dictionary::CFDictionary;
    use system_configuration::core_foundation::number::CFNumber;
    use system_configuration::core_foundation::string::CFString;
    use system_configuration::dynamic_store::SCDynamicStoreBuilder;

    use super::{MacOsProxyValues, ProxyEndpoint};

    /// The dictionary of the proxies, as the framework hands it out, read by the names Apple
    /// gives its keys (`SCSchemaDefinitions.h`, `kSCPropNetProxies*`).
    struct Proxies {
        dictionary: CFDictionary<CFString, CFType>,
    }

    impl Proxies {
        fn number(&self, key: &str) -> Option<i64> {
            self.dictionary
                .find(CFString::new(key))
                .and_then(|value| value.downcast::<CFNumber>())
                .and_then(|number| number.to_i64())
        }

        fn text(&self, key: &str) -> Option<String> {
            self.dictionary
                .find(CFString::new(key))
                .and_then(|value| value.downcast::<CFString>())
                .map(|text| text.to_string())
        }

        /// The entries of a list, each that is text. The list is handed out untyped, and is
        /// given its type in the one place that may (`crate::unix::values_of_the_list`).
        fn texts(&self, key: &str) -> Vec<String> {
            let Some(list) = self
                .dictionary
                .find(CFString::new(key))
                .and_then(|value| value.downcast::<CFArray>())
            else {
                return Vec::new();
            };
            crate::unix::values_of_the_list(&list)
                .iter()
                .filter_map(|value| value.downcast::<CFString>())
                .map(|text| text.to_string())
                .collect()
        }

        fn switched_on(&self, key: &str) -> bool {
            self.number(key).is_some_and(|number| number != 0)
        }

        /// The proxy of one kind: switched on, with a host; its port where one is set.
        fn endpoint(&self, kind: &str) -> Option<ProxyEndpoint> {
            if !self.switched_on(&format!("{kind}Enable")) {
                return None;
            }
            let host = self.text(&format!("{kind}Proxy"))?;
            let host = host.trim().to_owned();
            if host.is_empty() {
                return None;
            }
            let port = self
                .number(&format!("{kind}Port"))
                .and_then(|port| u16::try_from(port).ok());
            Some(ProxyEndpoint { host, port })
        }
    }

    pub fn values() -> io::Result<MacOsProxyValues> {
        let store = SCDynamicStoreBuilder::new("Packetloom")
            .build()
            .ok_or_else(|| io::Error::other("the system's dynamic store could not be opened"))?;
        // No dictionary means no proxy settings at all, which is "no proxy".
        let Some(dictionary) = store.get_proxies() else {
            return Ok(MacOsProxyValues::default());
        };
        let proxies = Proxies { dictionary };
        Ok(MacOsProxyValues {
            http: proxies.endpoint("HTTP"),
            https: proxies.endpoint("HTTPS"),
            socks: proxies.endpoint("SOCKS"),
            script: proxies
                .switched_on("ProxyAutoConfigEnable")
                .then(|| proxies.text("ProxyAutoConfigURLString"))
                .flatten()
                .map(|script| script.trim().to_owned())
                .filter(|script| !script.is_empty()),
            discovers: proxies.switched_on("ProxyAutoDiscoveryEnable"),
            exceptions: proxies.texts("ExceptionsList"),
            excludes_simple_hostnames: proxies.switched_on("ExcludeSimpleHostnames"),
        })
    }
}

/// The key of the user's Internet settings, and the key below it with the settings of each
/// connection.
const INTERNET_SETTINGS: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Internet Settings";
const CONNECTIONS: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Internet Settings\\Connections";

/// The kinds of value in the registry, as Windows numbers them: text, text with the names of
/// variables in it, bytes, and a number of 32 bits.
const TEXT: u32 = 1;
const TEXT_WITH_VARIABLES: u32 = 2;
const BYTES: u32 = 3;
const NUMBER: u32 = 4;

/// The settings of a connection begin with this number, and their flags are the third number.
const CONNECTION_SETTINGS_MARK: u32 = 0x46;
const FLAGS_AT: usize = 8;

/// Reads the user's proxy setting through `value`, which gives the kind and the bytes of a value
/// of the registry by its key and its name, or `None` if it is not there.
///
/// # Errors
///
/// If `value` fails, or a value that is there is of another kind than Windows keeps it in.
pub fn windows_values_from(
    value: impl Fn(&str, &str) -> io::Result<Option<(u32, Vec<u8>)>>,
) -> io::Result<WindowsProxyValues> {
    let text = |name: &str| -> io::Result<Option<String>> {
        match value(INTERNET_SETTINGS, name)? {
            None => Ok(None),
            Some((TEXT | TEXT_WITH_VARIABLES, bytes)) => Ok(Some(text_of(&bytes))),
            Some((kind, _)) => Err(not_as_kept(name, kind)),
        }
    };
    let enabled = match value(INTERNET_SETTINGS, "ProxyEnable")? {
        None => None,
        Some((NUMBER, bytes)) => match <[u8; 4]>::try_from(bytes.as_slice()) {
            Ok(number) => Some(u32::from_le_bytes(number)),
            Err(_) => return Err(not_as_kept("ProxyEnable", NUMBER)),
        },
        Some((kind, _)) => return Err(not_as_kept("ProxyEnable", kind)),
    };
    // Windows does not say how these bytes are laid out. Only their flags are taken, and only
    // from bytes that begin as every version since Windows 2000 has begun them; anything else
    // is "not known", which is not "no".
    let connection_flags = match value(CONNECTIONS, "DefaultConnectionSettings")? {
        Some((BYTES, bytes))
            if bytes.len() > FLAGS_AT && bytes[..4] == CONNECTION_SETTINGS_MARK.to_le_bytes() =>
        {
            Some(bytes[FLAGS_AT])
        }
        _ => None,
    };
    Ok(WindowsProxyValues {
        enabled,
        server: text("ProxyServer")?,
        bypass: text("ProxyOverride")?,
        script: text("AutoConfigURL")?,
        connection_flags,
    })
}

fn not_as_kept(name: &str, kind: u32) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        format!(
            "the value {name} of the Internet settings is of kind {kind}, which is not how Windows keeps it"
        ),
    )
}

/// The text of a value that is text: 16-bit units, up to the zero that ends it.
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

/// Reads the variables that name proxies through `variable`, which gives the value of a variable
/// of the environment by its name, or `None` if it is not set.
pub fn environment_from(variable: impl Fn(&str) -> Option<String>) -> ProxyEnvironment {
    // In capitals first, then in small letters; a variable that is set to nothing is not set.
    let either = |capitals: &str| {
        [capitals.to_owned(), capitals.to_ascii_lowercase()]
            .iter()
            .filter_map(|name| variable(name))
            .map(|value| value.trim().to_owned())
            .find(|value| !value.is_empty())
    };
    ProxyEnvironment {
        https_proxy: either("HTTPS_PROXY"),
        http_proxy: either("HTTP_PROXY"),
        all_proxy: either("ALL_PROXY"),
        no_proxy: either("NO_PROXY"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A value of the registry: its kind and its bytes.
    type Value = (u32, Vec<u8>);

    /// A value of the registry that is text.
    fn text(value: &str) -> Value {
        let bytes = value
            .encode_utf16()
            .chain(std::iter::once(0))
            .flat_map(u16::to_le_bytes)
            .collect();
        (TEXT, bytes)
    }

    fn number(value: u32) -> Value {
        (NUMBER, value.to_le_bytes().to_vec())
    }

    /// The settings of a connection as Windows writes them, with these flags.
    fn connection(flags: u8) -> Value {
        let mut bytes = vec![0_u8; 56];
        bytes[..4].copy_from_slice(&CONNECTION_SETTINGS_MARK.to_le_bytes());
        bytes[4] = 2;
        bytes[FLAGS_AT] = flags;
        (BYTES, bytes)
    }

    /// A registry that holds `values`, each under its key and its name.
    fn registry(
        values: Vec<(&'static str, &'static str, Value)>,
    ) -> impl Fn(&str, &str) -> io::Result<Option<Value>> {
        move |key, name| {
            Ok(values
                .iter()
                .find(|(of_key, of_name, _)| *of_key == key && *of_name == name)
                .map(|(_, _, value)| value.clone()))
        }
    }

    #[test]
    fn the_settings_of_a_windows_user_are_read_as_they_are_kept() {
        // A fresh user: nothing but the settings of the connection, which say "detect".
        let fresh = windows_values_from(registry(vec![
            (INTERNET_SETTINGS, "ProxyEnable", number(0)),
            (CONNECTIONS, "DefaultConnectionSettings", connection(0x09)),
        ]))
        .unwrap();
        assert_eq!(
            fresh,
            WindowsProxyValues {
                enabled: Some(0),
                connection_flags: Some(0x09),
                ..WindowsProxyValues::default()
            }
        );

        // Everything set.
        let all = windows_values_from(registry(vec![
            (INTERNET_SETTINGS, "ProxyEnable", number(1)),
            (
                INTERNET_SETTINGS,
                "ProxyServer",
                text("http=proxy.example:8080;https=proxy.example:8443"),
            ),
            (
                INTERNET_SETTINGS,
                "ProxyOverride",
                text("*.intranet.example;<local>"),
            ),
            (
                INTERNET_SETTINGS,
                "AutoConfigURL",
                text("http://wpad.example/proxy.pac"),
            ),
            (CONNECTIONS, "DefaultConnectionSettings", connection(0x07)),
        ]))
        .unwrap();
        assert_eq!(
            all,
            WindowsProxyValues {
                enabled: Some(1),
                server: Some("http=proxy.example:8080;https=proxy.example:8443".to_owned()),
                bypass: Some("*.intranet.example;<local>".to_owned()),
                script: Some("http://wpad.example/proxy.pac".to_owned()),
                connection_flags: Some(0x07),
            }
        );

        // Nothing at all: every value is "not there", which is not a failure.
        assert_eq!(
            windows_values_from(registry(Vec::new())).unwrap(),
            WindowsProxyValues::default()
        );
    }

    #[test]
    fn a_value_in_another_form_than_windows_keeps_it_is_not_guessed_at() {
        // A text where the number belongs, a number where a text belongs, a number of the wrong
        // size: each is refused by name.
        for (name, value) in [
            ("ProxyEnable", text("1")),
            ("ProxyEnable", (NUMBER, vec![1, 0])),
            ("ProxyServer", number(8080)),
            ("ProxyOverride", (BYTES, vec![1, 2, 3])),
            ("AutoConfigURL", number(1)),
        ] {
            let error = windows_values_from(registry(vec![(INTERNET_SETTINGS, name, value)])).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::InvalidData, "{name}");
            assert!(error.to_string().contains(name), "{error}");
        }
        // The settings of the connection in a form that is not known are "not known": whether a
        // proxy is detected automatically is then not said, in either direction.
        for odd in [
            (BYTES, vec![0x46, 0, 0, 0, 1, 0, 0, 0]),
            (BYTES, vec![0x3C, 0, 0, 0, 1, 0, 0, 0, 0x09, 0, 0, 0]),
            (BYTES, Vec::new()),
            text("F"),
        ] {
            let values =
                windows_values_from(registry(vec![(CONNECTIONS, "DefaultConnectionSettings", odd)])).unwrap();
            assert_eq!(values.connection_flags, None);
        }
        // A failure to read is a failure, and is handed on.
        let failing = |_: &str, _: &str| Err(io::Error::from(io::ErrorKind::PermissionDenied));
        assert_eq!(
            windows_values_from(failing).unwrap_err().kind(),
            io::ErrorKind::PermissionDenied
        );
    }

    #[test]
    fn text_from_the_registry_ends_at_its_zero() {
        assert_eq!(text_of(&text("proxy.example:8080").1), "proxy.example:8080");
        // What lies behind the zero is not part of the text, and neither is half a unit.
        let mut bytes = text("abc").1;
        bytes.extend_from_slice(&[b'x', 0, b'y']);
        assert_eq!(text_of(&bytes), "abc");
        assert_eq!(text_of(&[]), "");
        // A text in another script, and one without its zero.
        assert_eq!(text_of(&text("прокси.example:80").1), "прокси.example:80");
        assert_eq!(text_of(&[b'a', 0, b'b', 0]), "ab");
    }

    #[test]
    fn the_variables_are_taken_in_capitals_before_small_letters_and_empty_ones_not_at_all() {
        let environment = |set: &'static [(&'static str, &'static str)]| {
            environment_from(|name| {
                set.iter()
                    .find(|(of, _)| *of == name)
                    .map(|(_, value)| (*value).to_owned())
            })
        };

        assert_eq!(environment(&[]), ProxyEnvironment::default());
        assert_eq!(
            environment(&[
                ("HTTPS_PROXY", "http://secure.example:3128"),
                ("http_proxy", " http://plain.example:3128 "),
                ("ALL_PROXY", "socks5://all.example:1080"),
                ("no_proxy", "localhost,.intranet.example"),
            ]),
            ProxyEnvironment {
                https_proxy: Some("http://secure.example:3128".to_owned()),
                http_proxy: Some("http://plain.example:3128".to_owned()),
                all_proxy: Some("socks5://all.example:1080".to_owned()),
                no_proxy: Some("localhost,.intranet.example".to_owned()),
            }
        );
        // Both are set: the one in capitals is taken. An empty one in capitals is not set, and
        // the one in small letters is taken.
        assert_eq!(
            environment(&[
                ("HTTP_PROXY", "http://capitals.example:1"),
                ("http_proxy", "http://small.example:1")
            ])
            .http_proxy
            .as_deref(),
            Some("http://capitals.example:1")
        );
        assert_eq!(
            environment(&[("HTTP_PROXY", "  "), ("http_proxy", "http://small.example:1")])
                .http_proxy
                .as_deref(),
            Some("http://small.example:1")
        );
        assert_eq!(environment(&[("NO_PROXY", ""), ("no_proxy", "")]).no_proxy, None);
        // Names that only look alike are not read.
        assert_eq!(
            environment(&[("HTTPS_PROXY_URL", "x"), ("Http_Proxy", "y"), ("PROXY", "z")]),
            ProxyEnvironment::default()
        );
    }

    #[cfg(windows)]
    #[test]
    fn the_kinds_of_value_are_numbered_as_windows_numbers_them() {
        use windows_sys::Win32::System::Registry as registry;
        assert_eq!(
            (TEXT, TEXT_WITH_VARIABLES, BYTES, NUMBER),
            (
                registry::REG_SZ,
                registry::REG_EXPAND_SZ,
                registry::REG_BINARY,
                registry::REG_DWORD
            )
        );
    }

    #[test]
    fn the_setting_of_this_system_is_read_where_it_is_read_at_all() {
        // The setting of the machine the tests run on, whatever it is: read, and not changed.
        let values = system_proxy_values().unwrap();
        let read_as = match &values {
            SystemProxyValues::Windows(_) => "the settings of a Windows user",
            SystemProxyValues::Environment(_) => "the environment",
            SystemProxyValues::MacOs(_) => "the network settings of a macOS user",
            SystemProxyValues::NotRead => "not read",
        };
        let expected = if cfg!(windows) {
            "the settings of a Windows user"
        } else if cfg!(target_os = "linux") {
            "the environment"
        } else if cfg!(target_os = "macos") {
            "the network settings of a macOS user"
        } else {
            "not read"
        };
        assert_eq!(read_as, expected);
        assert_eq!(system_setting_is_read(), read_as != "not read");
        // Read twice, it is the same: nothing was written by the first reading.
        assert_eq!(system_proxy_values().unwrap(), values);

        // On a Mac the list of hosts that need no proxy is read entry by entry (D164, point
        // 7): each is text, and a Mac as installed lists `*.local` and `169.254/16`. The job of
        // the workflow prints what the runner holds, whatever it is.
        if let SystemProxyValues::MacOs(macos) = &values {
            eprintln!("the hosts that need no proxy on this Mac: {:?}", macos.exceptions);
            assert!(
                macos.exceptions.iter().all(|entry| !entry.trim().is_empty()),
                "{:?}",
                macos.exceptions
            );
        }

        // A run of the tests that sets the proxy variables says so with this one, and then the
        // values that were read are the ones it set: the job of the workflow on Linux does
        // (docs/phase-4d-plan.md, section 5, step 8). Its value is what `HTTPS_PROXY` was set to.
        if let (Ok(expected), SystemProxyValues::Environment(environment)) =
            (std::env::var(EXPECTED_HTTPS_PROXY), &values)
        {
            assert_eq!(environment.https_proxy.as_deref(), Some(expected.as_str()));
        }
    }

    /// Set by a run of the tests that also sets `HTTPS_PROXY`, to what it set it to.
    const EXPECTED_HTTPS_PROXY: &str = "DLM_TESTS_EXPECT_HTTPS_PROXY";
}
