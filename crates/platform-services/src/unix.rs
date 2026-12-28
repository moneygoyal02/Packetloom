//! The calls to Linux and macOS that have no safe form in Rust's standard library, the one
//! entry into Tokio that runs code in a tool's process before the program replaces it, and the
//! one call on a type of the Core Foundation bindings that gives a list of the system's its
//! type (Phase 11, subphase 11C; docs/roadmap.md, D161, points E, F and G, and D164).
//!
//! This is the second of the two files of the project that contain `unsafe` code, beside
//! `windows.rs` (docs/architecture.md, section 4, rule 10). The compiler refuses it in every other
//! file, and `cargo xtask check-architecture` checks that these two files are the only ones that
//! allow it, and that the calls made here are these, each in one place:
//!
//! | Call | For |
//! |---|---|
//! | `kill` | A signal to every process of a tool's group (`processes.rs`): `SIGTERM` when the tool is ended, `SIGKILL` after the grace, so that a runtime the tool started goes with it, as the job object takes the tree on Windows (Decision F) |
//! | `setpriority` | The priority of a tool's whole group: `nice 10` in Economy and Balanced, so that the window and the engine's own work come first (Decision F) |
//! | `lsetxattr` on Linux, and on macOS the same call under the name `setxattr_with_position`, since it takes a position there; neither follows a link | The extended attribute that marks a finished file (`origin.rs`): the origin and the referrer on Linux (`user.xdg.origin.url`, `user.xdg.referrer.url`), the quarantine on macOS (`com.apple.quarantine`) (Decision G) |
//! | `pre_exec`, Linux alone | The entry into Tokio that runs the floor of the sandbox in the tool's own process, after it was forked and before the program replaces it (`sandbox.rs`): the seccomp filter and the Landlock ruleset, both built in this process beforehand, so that nothing is computed there (Decision E) |
//! | `CFArray::wrap_under_get_rule`, macOS alone | The call on a type of the Core Foundation bindings that reads the list of hosts that need no proxy, which the SystemConfiguration framework hands out untyped, as a list of values, so that safe code reads each as text (`proxy.rs`; D164, point 7) |
//!
//! Each is behind a function that is safe to call, with the reason written at the call. None of
//! them opens a connection, reads the content of a file or starts a program: the signal and the
//! priority reach a group this process made for a tool it started, and nothing else (a group of
//! another process is refused before the call); the attribute is written beside a file this
//! process wrote; the entry runs what `sandbox.rs` prepared, in a process that is this one's
//! child, before it is anything else; the list is one the system handed this process, read and
//! let go of.
#![allow(unsafe_code)]

use std::io;
use std::path::Path;

#[cfg(target_os = "linux")]
use libc::lsetxattr;
#[cfg(target_os = "macos")]
use libc::setxattr as setxattr_with_position;
#[cfg(feature = "tools")]
use libc::{kill, setpriority};
#[cfg(target_os = "macos")]
use system_configuration::core_foundation::array::CFArray;
#[cfg(target_os = "macos")]
use system_configuration::core_foundation::base::{CFType, TCFType};

/// The smallest process identifier a tool of this process can have: 0 would name this process's
/// own group, 1 the system's first process, and `kill` with -1 would reach every process of the
/// user. None of them is ever a tool's.
#[cfg(feature = "tools")]
const FIRST_POSSIBLE_TOOL: i32 = 2;

/// Sends `signal` to every process of the group led by `leader`: the tool this process started
/// in a group of its own, whose identifier is the group's, and whatever the tool started since.
///
/// # Errors
///
/// `InvalidInput` for a leader that cannot be a tool of this process; otherwise what the system
/// says, `ESRCH` among it when the group is gone.
#[cfg(feature = "tools")]
pub fn signal_group(leader: i32, signal: i32) -> io::Result<()> {
    if leader < FIRST_POSSIBLE_TOOL {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "a signal goes to the group of a tool this process started, and to no other",
        ));
    }
    // A negative identifier names the whole group (`kill(2)`).
    let whole_group = -leader;
    let result = unsafe { kill(whole_group, signal) };
    if result == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// Gives every process of the group led by `leader`, and whatever joins it, the priority
/// `niceness`: a positive number lowers the priority, which any user may do to a group of their
/// own; 10 is the floor of Economy and Balanced (Decision F).
///
/// # Errors
///
/// `InvalidInput` for a leader that cannot be a tool of this process; otherwise what the system
/// says.
#[cfg(feature = "tools")]
pub fn lower_priority_of_group(leader: i32, niceness: i32) -> io::Result<()> {
    if leader < FIRST_POSSIBLE_TOOL {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "a priority is set for the group of a tool this process started, and for no other",
        ));
    }
    #[cfg(target_os = "linux")]
    let which: libc::__priority_which_t = libc::PRIO_PGRP;
    #[cfg(target_os = "macos")]
    let which: libc::c_int = libc::PRIO_PGRP;
    let who: libc::id_t = leader.unsigned_abs();
    let result = unsafe { setpriority(which, who, niceness) };
    if result == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// Writes the extended attribute `name` of the file at `path` as `value`, made if it is not
/// there and replaced if it is. Linux and macOS keep such attributes with the file, where the
/// file system takes them. The attribute goes on the file at `path` itself and not on a link's
/// target: a link put in the place of a finished file is marked, which the file system refuses
/// for a link, and the file the link points at is left as it was.
///
/// # Errors
///
/// What the system says: `ENOTSUP` on a file system without extended attributes among it, which
/// the caller tells apart (`origin.rs`).
pub fn set_extended_attribute(path: &Path, name: &str, value: &[u8]) -> io::Result<()> {
    use std::os::unix::ffi::OsStrExt;

    let path = std::ffi::CString::new(path.as_os_str().as_bytes())?;
    let name = std::ffi::CString::new(name)?;
    let path_text = path.as_ptr();
    let name_text = name.as_ptr();
    let value_bytes = value.as_ptr().cast::<libc::c_void>();
    let value_length = value.len();
    #[cfg(target_os = "linux")]
    let result = {
        // Neither `XATTR_CREATE` nor `XATTR_REPLACE`: made or replaced, whichever it takes;
        // `lsetxattr`, so that a link in the file's place is not followed.
        let flags: libc::c_int = 0;
        unsafe { lsetxattr(path_text, name_text, value_bytes, value_length, flags) }
    };
    #[cfg(target_os = "macos")]
    let result = {
        // The position is for the resource fork alone, and no option: the attribute is written
        // whole, on the file itself and not on a link in its place.
        let position: u32 = 0;
        let options: libc::c_int = libc::XATTR_NOFOLLOW;
        unsafe { setxattr_with_position(path_text, name_text, value_bytes, value_length, position, options) }
    };
    if result == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// Runs `floor` in the tool's process, after Tokio has forked it and before the program replaces
/// it (Linux; `sandbox.rs`): the seccomp filter and the Landlock ruleset, both built in this
/// process already, so that the child computes nothing and allocates nothing before it is the
/// program. What runs there is one function of safe code; this is the one place that hands it
/// to Tokio, whose entry is `unsafe` because the child of a fork may call almost nothing.
#[cfg(all(target_os = "linux", feature = "tools"))]
pub fn enter_the_floor_before_exec(
    command: &mut crate::processes::ToolCommand,
    floor: crate::sandbox::Floor,
) {
    let closure = crate::sandbox::entry_of(floor);
    let _ = unsafe { command.pre_exec(closure) };
}

/// The values of `list`, a list the SystemConfiguration framework handed out without a type
/// for its entries (the hosts that need no proxy, `proxy.rs`), as values of Core Foundation,
/// each of which safe code then asks for its type and reads as text. The bindings give an
/// untyped list its type with a call that is `unsafe` in them, since a list of the bindings'
/// own could hold numbers in the place of references; this list is the system's: a value of
/// its dynamic store, which holds property lists alone, so that every entry is a reference to a
/// value of Core Foundation, and the caller has checked that it is a list (`CFType::downcast`).
/// The "get" rule keeps a reference of its own on the list, which goes with the value returned.
#[cfg(target_os = "macos")]
pub fn values_of_the_list(list: &CFArray) -> CFArray<CFType> {
    let reference = list.as_concrete_TypeRef();
    unsafe { CFArray::wrap_under_get_rule(reference) }
}
