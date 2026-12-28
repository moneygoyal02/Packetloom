//! The floor of a tool's sandbox on each system (Phase 11, subphase 11C; docs/phase-11-plan.md,
//! section 4.3; docs/roadmap.md, D161, point E): what a tool of the media manager is held to
//! beyond its own folder and its environment, on every system, in safe code.
//!
//! | System | The floor |
//! |---|---|
//! | Windows | The job object of Phase 9 (`windows.rs`): the tool's whole tree ends with the engine, and the cap of the mode holds it. Nothing here |
//! | Linux | A seccomp filter that refuses the calls a tool has no business making (tracing another process, mounting, loading a module, the keyring, the clock and the host's name, and for FFmpeg and FFprobe the network: a socket of any family but the local one, a connection, a send, a listener), and Landlock, which holds the tool to the folders it may write, where the kernel offers it (5.13 and later). Both are built here, in this process, and put on the tool in its own process before the program replaces it (`unix.rs`, `pre_exec`) |
//! | macOS | `sandbox-exec` with a profile that names the same folders and, for FFmpeg and FFprobe, no network: the tool is started through `/usr/bin/sandbox-exec`, which puts the profile on itself and then becomes the tool, in the same process. Apple calls the program deprecated and still ships it; it is a floor until Phase 12's App Sandbox |
//!
//! On every system the floor leaves yt-dlp what it needs: the unpacking of its `_MEI` folder in
//! the tools' temporary folder, the start of its JavaScript runtime and of FFmpeg, the writes
//! into the destination, and the egress over TLS. What a tool may write is [`Reach::writes`];
//! whether it may reach the network, [`Reach::network`]. A system whose floor is not there (a
//! kernel without seccomp or Landlock, a macOS without `sandbox-exec`) starts the tool without
//! it and says so in the engine's log ([`floor_of_this_system`]); nothing is refused for that.

#[cfg(any(target_os = "linux", target_os = "macos", test))]
use std::path::PathBuf;

#[cfg(any(target_os = "linux", target_os = "macos", test))]
use crate::processes::Reach;

/// What the floor of this system is, in words, for the engine's log at its start: a reader of
/// the log knows from one line what every tool of the run was held to.
pub fn floor_of_this_system() -> String {
    #[cfg(windows)]
    {
        "a job object: the tool's whole tree ends with the engine, and the cap of the mode holds it"
            .to_owned()
    }
    #[cfg(target_os = "linux")]
    {
        let seccomp = if linux::seccomp_is_offered() {
            "seccomp refuses the calls a tool has no business making"
        } else {
            "seccomp is not offered by this kernel, and no call is refused"
        };
        let landlock = if linux::landlock_is_offered() {
            "Landlock holds the tool to the folders it may write"
        } else {
            "Landlock is not offered by this kernel (5.13 and later, where it is built in), and the folders are not held"
        };
        format!("{seccomp}; {landlock}")
    }
    #[cfg(target_os = "macos")]
    {
        if macos::sandbox_exec_is_there() {
            format!(
                "sandbox-exec at {} holds the tool to the folders it may write, and FFmpeg and FFprobe off the network; a floor until Phase 12's App Sandbox",
                macos::SANDBOX_EXEC
            )
        } else {
            format!(
                "sandbox-exec is not at {} on this system, and the folders are not held",
                macos::SANDBOX_EXEC
            )
        }
    }
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        "no floor is built for this system".to_owned()
    }
}

/// The folders every tool may write beside those of its reach: the devices (`/dev/null` is
/// written by a tool that silences part of itself), and the system's temporary folders, for a
/// runtime that does not read `TMPDIR`.
#[cfg(any(target_os = "linux", target_os = "macos", test))]
const SYSTEM_WRITABLE: &[&str] = &["/dev", "/tmp", "/var/tmp"];

/// The folders a tool may write, as the floor names them: those of its reach and the system's,
/// each as it is given and, where that is another path, as the system resolves it (`/var` is
/// `/private/var` on macOS), so that a folder is held whichever way the tool names it.
#[cfg(any(target_os = "linux", target_os = "macos", test))]
fn writable_folders(reach: &Reach) -> Vec<PathBuf> {
    let mut folders: Vec<PathBuf> = Vec::new();
    let mut add = |folder: PathBuf| {
        if !folders.contains(&folder) {
            folders.push(folder);
        }
    };
    for folder in reach
        .writes
        .iter()
        .cloned()
        .chain(SYSTEM_WRITABLE.iter().map(PathBuf::from))
    {
        if let Ok(resolved) = std::fs::canonicalize(&folder)
            && resolved != folder
        {
            add(resolved);
        }
        add(folder);
    }
    folders
}

/// Linux: the seccomp filter and the Landlock ruleset, built in this process for one tool, to
/// be put on the tool in its own process before the program replaces it.
#[cfg(target_os = "linux")]
pub struct Floor {
    seccomp: Option<seccompiler::BpfProgram>,
    landlock: Option<landlock::RulesetCreated>,
}

#[cfg(target_os = "linux")]
impl std::fmt::Debug for Floor {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Floor")
            .field("seccomp", &self.seccomp.is_some())
            .field("landlock", &self.landlock.is_some())
            .finish()
    }
}

/// Linux: the floor for a tool of `reach`, built here ([`Floor`]).
///
/// # Errors
///
/// If the filter cannot be compiled or the ruleset cannot be made, which a kernel that offers
/// them does not refuse: nothing of it depends on the tool.
#[cfg(target_os = "linux")]
pub fn floor_for(reach: &Reach) -> std::io::Result<Floor> {
    Ok(Floor {
        seccomp: linux::seccomp_is_offered()
            .then(|| linux::filter(reach.network))
            .transpose()?,
        landlock: linux::landlock_is_offered()
            .then(|| linux::ruleset(&writable_folders(reach)))
            .transpose()?,
    })
}

/// Linux: what runs in the tool's process before the program replaces it (`unix.rs`): the
/// ruleset put on the process, then the filter, each once. Nothing here allocates, and nothing
/// is computed: the child of a fork may do little else than call the kernel, and an error is
/// said as an error number alone. A floor that fails there fails the start of the tool, since
/// a tool is not started outside the floor its system offers.
#[cfg(target_os = "linux")]
pub fn entry_of(floor: Floor) -> impl FnMut() -> std::io::Result<()> + Send + Sync + 'static {
    let mut landlock = floor.landlock;
    let seccomp = floor.seccomp;
    move || {
        if let Some(ruleset) = landlock.take() {
            ruleset
                .restrict_self()
                .map_err(|_| std::io::Error::from_raw_os_error(libc::EPERM))?;
        }
        if let Some(program) = &seccomp {
            seccompiler::apply_filter(program).map_err(|_| std::io::Error::from_raw_os_error(libc::EPERM))?;
        }
        Ok(())
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use std::collections::BTreeMap;
    use std::io;
    use std::path::{Path, PathBuf};
    use std::sync::OnceLock;

    use landlock::{
        ABI, Access, AccessFs, CompatLevel, Compatible, Ruleset, RulesetAttr, RulesetCreated,
        RulesetCreatedAttr, path_beneath_rules,
    };
    use seccompiler::{
        BpfProgram, SeccompAction, SeccompCmpArgLen, SeccompCmpOp, SeccompCondition, SeccompFilter,
        SeccompRule, TargetArch,
    };

    /// The file the kernel keeps where seccomp filters are built in (4.14 and later).
    const SECCOMP_ACTIONS: &str = "/proc/sys/kernel/seccomp/actions_avail";

    /// Whether this kernel offers seccomp filters: read once, since a kernel does not change.
    pub fn seccomp_is_offered() -> bool {
        static OFFERED: OnceLock<bool> = OnceLock::new();
        *OFFERED.get_or_init(|| Path::new(SECCOMP_ACTIONS).exists())
    }

    /// Whether this kernel offers Landlock, asked once: a ruleset of the first version that the
    /// kernel must support outright is made and let go of.
    pub fn landlock_is_offered() -> bool {
        static OFFERED: OnceLock<bool> = OnceLock::new();
        *OFFERED.get_or_init(|| {
            Ruleset::default()
                .set_compatibility(CompatLevel::HardRequirement)
                .handle_access(AccessFs::from_all(ABI::V1))
                .and_then(Ruleset::create)
                .is_ok()
        })
    }

    /// The calls a tool has no business making, refused with `EPERM`: tracing or reading
    /// another process, mounting and the file-system handles, the modules and the kernel,
    /// the keyring, the namespaces, the clock and the names of the host, and the rest of the
    /// administration of the machine. A runtime, FFmpeg and yt-dlp's interpreter call none of
    /// them.
    fn refused_calls() -> Vec<i64> {
        let mut calls = vec![
            libc::SYS_ptrace,
            libc::SYS_process_vm_readv,
            libc::SYS_process_vm_writev,
            libc::SYS_kcmp,
            libc::SYS_pidfd_getfd,
            libc::SYS_mount,
            libc::SYS_umount2,
            libc::SYS_pivot_root,
            libc::SYS_chroot,
            libc::SYS_fsopen,
            libc::SYS_fsmount,
            libc::SYS_move_mount,
            libc::SYS_fsconfig,
            libc::SYS_fspick,
            libc::SYS_open_tree,
            libc::SYS_mount_setattr,
            libc::SYS_open_by_handle_at,
            libc::SYS_name_to_handle_at,
            libc::SYS_nfsservctl,
            libc::SYS_quotactl,
            libc::SYS_init_module,
            libc::SYS_finit_module,
            libc::SYS_delete_module,
            libc::SYS_kexec_load,
            libc::SYS_kexec_file_load,
            libc::SYS_reboot,
            libc::SYS_swapon,
            libc::SYS_swapoff,
            libc::SYS_acct,
            libc::SYS_add_key,
            libc::SYS_request_key,
            libc::SYS_keyctl,
            libc::SYS_bpf,
            libc::SYS_perf_event_open,
            libc::SYS_userfaultfd,
            libc::SYS_lookup_dcookie,
            libc::SYS_setns,
            libc::SYS_unshare,
            libc::SYS_settimeofday,
            libc::SYS_clock_settime,
            libc::SYS_adjtimex,
            libc::SYS_clock_adjtime,
            libc::SYS_sethostname,
            libc::SYS_setdomainname,
            libc::SYS_syslog,
            libc::SYS_vhangup,
        ];
        #[cfg(target_arch = "x86_64")]
        calls.extend([libc::SYS_iopl, libc::SYS_ioperm, libc::SYS_uselib]);
        calls
    }

    /// The calls with which a tool reaches the network, refused for one that has no business
    /// on it (FFmpeg and FFprobe; Phase 9 saw zero connections of theirs): a connection, a
    /// datagram sent with its address (`sendto`, `sendmsg` and `sendmmsg`, each of which can
    /// name a destination on a socket that was never connected), a listener (`bind`, `listen`,
    /// `accept` and `accept4`), and a ring of `io_uring`, through which a program can connect
    /// and send without any of those calls; a runtime that asks for a ring and is refused
    /// goes on without one (libuv does). The socket itself is refused by family
    /// ([`filter`]): the local family stays, for what the C library opens on its own account.
    const NETWORK_CALLS: &[i64] = &[
        libc::SYS_connect,
        libc::SYS_sendto,
        libc::SYS_sendmsg,
        libc::SYS_sendmmsg,
        libc::SYS_bind,
        libc::SYS_listen,
        libc::SYS_accept,
        libc::SYS_accept4,
        libc::SYS_io_uring_setup,
    ];

    /// The one family of socket a tool without the network may make: the local one, with which
    /// the C library asks the name service cache or the system's log, and which reaches no
    /// host. Any other family (`AF_INET`, `AF_INET6`, `AF_NETLINK`, `AF_PACKET` and the rest)
    /// is refused at the making of the socket.
    const LOCAL_FAMILY: i32 = libc::AF_UNIX;

    /// The filter for a tool, compiled for this machine: every call passes but those refused,
    /// and for a tool without the network a socket of any family but the local one is refused
    /// as well.
    pub fn filter(network: bool) -> io::Result<BpfProgram> {
        let mut rules: BTreeMap<i64, Vec<SeccompRule>> = BTreeMap::new();
        for call in refused_calls() {
            rules.insert(call, Vec::new());
        }
        if !network {
            for call in NETWORK_CALLS {
                rules.insert(*call, Vec::new());
            }
            // `socket(family, type, protocol)`: refused where the family, its first argument,
            // is not the local one.
            let not_local = SeccompCondition::new(
                0,
                SeccompCmpArgLen::Dword,
                SeccompCmpOp::Ne,
                u64::try_from(LOCAL_FAMILY).unwrap_or(1),
            )
            .and_then(|condition| SeccompRule::new(vec![condition]))
            .map_err(|error| {
                io::Error::other(format!("the rule of the socket could not be made: {error}"))
            })?;
            rules.insert(libc::SYS_socket, vec![not_local]);
        }
        let architecture = if cfg!(target_arch = "aarch64") {
            TargetArch::aarch64
        } else {
            TargetArch::x86_64
        };
        let permitted = u32::try_from(libc::EPERM).unwrap_or(1);
        let filter = SeccompFilter::new(
            rules,
            SeccompAction::Allow,
            SeccompAction::Errno(permitted),
            architecture,
        )
        .map_err(|error| io::Error::other(format!("the seccomp filter could not be made: {error}")))?;
        BpfProgram::try_from(filter)
            .map_err(|error| io::Error::other(format!("the seccomp filter could not be compiled: {error}")))
    }

    /// The ruleset for a tool: everything may be read and run, and `folders` alone may be
    /// written, with everything below each. Made with the newest rules this kernel knows
    /// (best effort): an older kernel holds what it can.
    pub fn ruleset(folders: &[PathBuf]) -> io::Result<RulesetCreated> {
        let abi = ABI::V3;
        let failed = |error: landlock::RulesetError| {
            io::Error::other(format!("the Landlock ruleset could not be made: {error}"))
        };
        let ruleset = Ruleset::default()
            .set_compatibility(CompatLevel::BestEffort)
            .handle_access(AccessFs::from_all(abi))
            .map_err(failed)?
            .create()
            .map_err(failed)?
            .add_rules(path_beneath_rules(["/"], AccessFs::from_read(abi)))
            .map_err(failed)?
            .add_rules(path_beneath_rules(folders, AccessFs::from_all(abi)))
            .map_err(failed)?;
        Ok(ruleset)
    }
}

/// macOS: the tool started through `sandbox-exec`, with the profile of its reach.
#[cfg(target_os = "macos")]
pub fn wrapped(
    program: &std::path::Path,
    arguments: &[std::ffi::OsString],
    reach: &Reach,
) -> (PathBuf, Vec<std::ffi::OsString>) {
    if !macos::sandbox_exec_is_there() {
        return (program.to_path_buf(), arguments.to_vec());
    }
    let mut wrapped: Vec<std::ffi::OsString> = Vec::with_capacity(arguments.len() + 3);
    wrapped.push("-p".into());
    wrapped.push(profile_for(reach).into());
    wrapped.push(program.as_os_str().to_owned());
    wrapped.extend(arguments.iter().cloned());
    (PathBuf::from(macos::SANDBOX_EXEC), wrapped)
}

/// macOS: the profile of a tool's reach, in the language of `sandbox-exec`: everything a
/// program may do but write, which it may below the folders of its reach, the devices and the
/// system's temporary folders alone; and for a tool that has no business on the network, no
/// network at all. The rules stand in the order the sandbox weighs them: the last that matches
/// decides.
#[cfg(any(target_os = "macos", test))]
pub fn profile_for(reach: &Reach) -> String {
    let mut profile = String::from("(version 1)\n(allow default)\n(deny file-write*)\n(allow file-write*");
    for folder in writable_folders(reach)
        .iter()
        .chain([PathBuf::from("/private/var/folders")].iter())
    {
        profile.push_str("\n  (subpath \"");
        profile.push_str(&quoted(folder));
        profile.push_str("\")");
    }
    profile.push_str(")\n");
    if !reach.network {
        profile.push_str("(deny network*)\n");
    }
    profile
}

/// A path as it stands between the quotes of a profile: a quote and a backslash in it are
/// escaped, and nothing else is special.
#[cfg(any(target_os = "macos", test))]
fn quoted(path: &std::path::Path) -> String {
    path.to_string_lossy()
        .chars()
        .flat_map(|character| match character {
            '"' => vec!['\\', '"'],
            '\\' => vec!['\\', '\\'],
            other => vec![other],
        })
        .collect()
}

#[cfg(target_os = "macos")]
mod macos {
    use std::path::Path;

    /// Where the system keeps the program that puts a profile on itself and becomes another.
    pub const SANDBOX_EXEC: &str = "/usr/bin/sandbox-exec";

    pub fn sandbox_exec_is_there() -> bool {
        Path::new(SANDBOX_EXEC).is_file()
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    #[test]
    fn the_profile_lets_a_tool_write_its_folders_and_the_systems_and_nothing_else() {
        let reach = Reach {
            writes: vec![
                PathBuf::from("/Users/someone/Downloads"),
                PathBuf::from("/tools/tmp"),
            ],
            network: true,
        };
        let profile = profile_for(&reach);
        assert!(profile.starts_with("(version 1)\n(allow default)\n(deny file-write*)\n(allow file-write*"));
        assert!(profile.contains("(subpath \"/Users/someone/Downloads\")"));
        assert!(profile.contains("(subpath \"/tools/tmp\")"));
        assert!(profile.contains("(subpath \"/dev\")"));
        assert!(profile.contains("(subpath \"/tmp\")"));
        assert!(profile.contains("(subpath \"/private/var/folders\")"));
        assert!(!profile.contains("network"), "{profile}");
    }

    #[test]
    fn a_tool_with_no_business_on_the_network_is_denied_it_last() {
        let reach = Reach {
            writes: vec![PathBuf::from("/films")],
            network: false,
        };
        let profile = profile_for(&reach);
        assert!(profile.ends_with("(deny network*)\n"), "{profile}");
    }

    #[test]
    fn a_folder_whose_name_holds_a_quote_or_a_backslash_is_escaped() {
        assert_eq!(quoted(Path::new("/a \"b\"/c\\d")), "/a \\\"b\\\"/c\\\\d");
        assert_eq!(quoted(Path::new("/plain/name")), "/plain/name");
    }

    #[test]
    fn the_writable_folders_hold_each_folder_once_with_the_systems_after_the_reach() {
        let reach = Reach {
            writes: vec![PathBuf::from("/films"), PathBuf::from("/films")],
            network: true,
        };
        let folders = writable_folders(&reach);
        let films = folders
            .iter()
            .filter(|folder| folder.as_path() == Path::new("/films"))
            .count();
        assert_eq!(films, 1, "{folders:?}");
        assert!(folders.contains(&PathBuf::from("/dev")));
        assert!(folders.contains(&PathBuf::from("/tmp")));
        assert!(folders.contains(&PathBuf::from("/var/tmp")));
    }

    #[test]
    fn the_floor_of_this_system_is_said_in_one_line() {
        let words = floor_of_this_system();
        assert!(!words.is_empty());
        assert!(!words.contains('\n'));
    }
}
