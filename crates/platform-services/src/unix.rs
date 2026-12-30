//! The calls to Linux and macOS that have no safe form in Rust's standard library, the one
//! entry into Tokio that runs code in a tool's process before the program replaces it, and the
//! one call on a type of the Core Foundation bindings that gives a list of the system's its
//! type (Phase 11, subphases 11C and 11G; docs/roadmap.md, D161, points E, F, G and J, D164
//! and D170).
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
//! | `getrusage` | The processor time this process has used, user and system, for the controller's veto and the resource monitor (`system.rs`; Decision J of Phase 11, subphase 11G) |
//! | `proc_pid_rusage`, macOS alone | What the system keeps of this process's own cost (`rusage_info_v4` of `libproc`, which the system library carries): its physical footprint and the most it was, and the bytes it read from the disk and wrote to it (`system.rs`; subphase 11G) |
//! | `mach_host_self`, macOS alone | The port of the host, asked once for the life of the process, for the call below (subphase 11G) |
//! | `host_statistics64`, macOS alone | The counts of the machine's pages (`HOST_VM_INFO64`): free, inactive and speculative, which together are what can be given to a program now (`system.rs`; subphase 11G) |
//! | `sysctlbyname`, macOS alone | One number of the system by its name: the physical memory of the machine (`hw.memsize`) and the size of a page (`hw.pagesize`) (`system.rs`; subphase 11G) |
//!
//! Each is behind a function that is safe to call, with the reason written at the call. None of
//! them opens a connection, reads the content of a file or starts a program: the signal and the
//! priority reach a group this process made for a tool it started, and nothing else (a group of
//! another process is refused before the call); the attribute is written beside a file this
//! process wrote; the entry runs what `sandbox.rs` prepared, in a process that is this one's
//! child, before it is anything else; the list is one the system handed this process, read and
//! let go of; the readings of 11G are of this process and of the machine's memory, numbers the
//! system keeps and hands out to whoever asks, written into values this process made for them.
#![allow(unsafe_code)]

use std::io;
use std::path::Path;
use std::time::Duration;

use libc::getrusage;
#[cfg(target_os = "linux")]
use libc::lsetxattr;
#[cfg(target_os = "macos")]
use libc::setxattr as setxattr_with_position;
#[cfg(target_os = "macos")]
use libc::{host_statistics64, proc_pid_rusage, sysctlbyname};
// The bindings mark the calls of Mach deprecated in favour of a crate of their own (`mach2`);
// the one call is made here all the same (`host_port`; the exception is listed in
// `xtask/src/sources.rs`).
#[cfg(target_os = "macos")]
#[allow(deprecated)]
use libc::mach_host_self;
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

/// The processor time this process has used since it started, in its own code and in the
/// system's on its behalf, as the C library's `getrusage` says of this process
/// (`RUSAGE_SELF`): the two times of the structure it fills, in microseconds, and nothing else
/// of it is read (Phase 11, subphase 11G; Decision J).
///
/// # Errors
///
/// What the system says, which it says of this call only where the structure cannot be written.
pub fn own_processor_time() -> io::Result<(Duration, Duration)> {
    let mut usage = empty_rusage();
    let who: libc::c_int = libc::RUSAGE_SELF;
    let usage_out: *mut libc::rusage = &raw mut usage;
    let result = unsafe { getrusage(who, usage_out) };
    if result != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok((duration_of(&usage.ru_utime), duration_of(&usage.ru_stime)))
}

/// A `rusage` with nothing in it, for the call to fill: every field of it is public and a
/// number, so that no uninitialised value is ever handed to the system.
const fn empty_rusage() -> libc::rusage {
    let nothing = libc::timeval {
        tv_sec: 0,
        tv_usec: 0,
    };
    libc::rusage {
        ru_utime: nothing,
        ru_stime: nothing,
        ru_maxrss: 0,
        ru_ixrss: 0,
        ru_idrss: 0,
        ru_isrss: 0,
        ru_minflt: 0,
        ru_majflt: 0,
        ru_nswap: 0,
        ru_inblock: 0,
        ru_oublock: 0,
        ru_msgsnd: 0,
        ru_msgrcv: 0,
        ru_nsignals: 0,
        ru_nvcsw: 0,
        ru_nivcsw: 0,
    }
}

/// A time of the C library as a duration; a negative one, which the system never gives, is
/// nothing.
fn duration_of(time: &libc::timeval) -> Duration {
    let seconds = u64::try_from(time.tv_sec).unwrap_or(0);
    let microseconds = u64::try_from(time.tv_usec).unwrap_or(0);
    Duration::from_secs(seconds) + Duration::from_micros(microseconds)
}

/// What macOS keeps of this process's own cost, read with `proc_pid_rusage` (Phase 11,
/// subphase 11G): the four numbers of `rusage_info_v4` the monitor reads, in bytes.
#[cfg(target_os = "macos")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OwnUsage {
    /// The physical footprint of the process: what it holds in memory, private and compressed,
    /// as the system itself accounts a process's memory.
    pub footprint: u64,
    /// The most the footprint has been in the life of the process, which the system keeps.
    pub footprint_most: u64,
    /// The bytes the process read from the disk, and wrote to it: the disk's own traffic, not
    /// what the process asked for and the cache answered.
    pub disk_read: u64,
    pub disk_written: u64,
}

/// Asks macOS for this process's own cost: `proc_pid_rusage` of this process, at the fourth
/// version of its structure, which every macOS this program runs on has (the floor is 14; the
/// fourth version is of 10.12).
///
/// # Errors
///
/// What the system says.
#[cfg(target_os = "macos")]
pub fn own_usage() -> io::Result<OwnUsage> {
    let mut info = empty_rusage_info();
    let pid: libc::c_int = libc::c_int::try_from(std::process::id()).map_err(|_| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            "the process identifier does not fit the call",
        )
    })?;
    let flavor: libc::c_int = libc::RUSAGE_INFO_V4;
    // The call takes the address of the buffer as `rusage_info_t *`, the type of the buffer
    // itself being `void *` in the header: the structure's own address, as every caller
    // of the system passes it.
    let info_out: *mut libc::rusage_info_t = (&raw mut info).cast();
    let result = unsafe { proc_pid_rusage(pid, flavor, info_out) };
    if result != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(OwnUsage {
        footprint: info.ri_phys_footprint,
        footprint_most: info.ri_lifetime_max_phys_footprint,
        disk_read: info.ri_diskio_bytesread,
        disk_written: info.ri_diskio_byteswritten,
    })
}

/// A `rusage_info_v4` with nothing in it, for the call to fill: every field public and a
/// number.
#[cfg(target_os = "macos")]
const fn empty_rusage_info() -> libc::rusage_info_v4 {
    libc::rusage_info_v4 {
        ri_uuid: [0; 16],
        ri_user_time: 0,
        ri_system_time: 0,
        ri_pkg_idle_wkups: 0,
        ri_interrupt_wkups: 0,
        ri_pageins: 0,
        ri_wired_size: 0,
        ri_resident_size: 0,
        ri_phys_footprint: 0,
        ri_proc_start_abstime: 0,
        ri_proc_exit_abstime: 0,
        ri_child_user_time: 0,
        ri_child_system_time: 0,
        ri_child_pkg_idle_wkups: 0,
        ri_child_interrupt_wkups: 0,
        ri_child_pageins: 0,
        ri_child_elapsed_abstime: 0,
        ri_diskio_bytesread: 0,
        ri_diskio_byteswritten: 0,
        ri_cpu_time_qos_default: 0,
        ri_cpu_time_qos_maintenance: 0,
        ri_cpu_time_qos_background: 0,
        ri_cpu_time_qos_utility: 0,
        ri_cpu_time_qos_legacy: 0,
        ri_cpu_time_qos_user_initiated: 0,
        ri_cpu_time_qos_user_interactive: 0,
        ri_billed_system_time: 0,
        ri_serviced_system_time: 0,
        ri_logical_writes: 0,
        ri_lifetime_max_phys_footprint: 0,
        ri_instructions: 0,
        ri_cycles: 0,
        ri_billed_energy: 0,
        ri_serviced_energy: 0,
        ri_interval_max_phys_footprint: 0,
        ri_runnable_time: 0,
    }
}

/// The counts of the machine's pages that macOS keeps (`vm_statistics64`, Phase 11, subphase
/// 11G): the three that together are what can be given to a program now.
#[cfg(target_os = "macos")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HostPages {
    pub free: u64,
    pub inactive: u64,
    pub speculative: u64,
}

/// The statistics are handed out as so many integers (`host_info64_t`), of which these are the
/// places of the counts read here, in the structure as `mach/vm_statistics.h` lays it out with
/// no padding between its fields: four counts of 32 bits first (free, active, inactive, wired),
/// then nine numbers of 64 bits, then the purgeable and the speculative counts of 32 bits. The
/// test below holds the places to the bindings' own layout.
#[cfg(target_os = "macos")]
const FREE_COUNT_AT: usize = 0;
#[cfg(target_os = "macos")]
const INACTIVE_COUNT_AT: usize = 2;
#[cfg(target_os = "macos")]
const SPECULATIVE_COUNT_AT: usize = 23;

/// Asks macOS for the counts of the machine's pages: `host_statistics64` of the host, with
/// `HOST_VM_INFO64`, into a buffer of as many integers as the bindings' structure holds; the
/// system writes the ones it has and says how many, and a count beyond that stays zero.
///
/// # Errors
///
/// What the system says, as a failure of the call.
#[cfg(target_os = "macos")]
pub fn host_pages() -> io::Result<HostPages> {
    let host = host_port();
    let flavor: libc::host_flavor_t = libc::HOST_VM_INFO64;
    let mut buffer = [0_i32; libc::HOST_VM_INFO64_COUNT as usize];
    let mut count: libc::mach_msg_type_number_t = libc::HOST_VM_INFO64_COUNT;
    let buffer_out: libc::host_info64_t = buffer.as_mut_ptr();
    let count_out: *mut libc::mach_msg_type_number_t = &raw mut count;
    let result = unsafe { host_statistics64(host, flavor, buffer_out, count_out) };
    if result != libc::KERN_SUCCESS {
        return Err(io::Error::other(format!(
            "the statistics of the host could not be read (kern_return {result})"
        )));
    }
    let count_at = |at: usize| -> u64 {
        // A count is a natural number of 32 bits, read back from the integer that holds it.
        u64::from(buffer.get(at).copied().unwrap_or(0).cast_unsigned())
    };
    Ok(HostPages {
        free: count_at(FREE_COUNT_AT),
        inactive: count_at(INACTIVE_COUNT_AT),
        speculative: count_at(SPECULATIVE_COUNT_AT),
    })
}

/// The port of the host, asked of the system once for the life of the process (`mach_host_self`
/// hands out a reference each time it is asked, which nothing here gives back; asked once,
/// nothing accrues). The bindings mark the calls of Mach deprecated in favour of a crate of
/// their own (`mach2`); the one call is made here all the same, so that no crate is added to
/// the product for one number (the exception is listed in `xtask/src/sources.rs`).
#[cfg(target_os = "macos")]
#[allow(deprecated)]
fn host_port() -> libc::mach_port_t {
    static HOST: std::sync::OnceLock<libc::mach_port_t> = std::sync::OnceLock::new();
    *HOST.get_or_init(|| unsafe { mach_host_self() })
}

/// One number of the system by its name (`sysctlbyname`, Phase 11, subphase 11G): a number of
/// 64 bits (`hw.memsize`) or of 32 (`hw.pagesize`), told apart by the size the system says it
/// wrote. The name is one of this crate's own and never the user's.
///
/// # Errors
///
/// What the system says, and `InvalidData` where it wrote a size that is no number's.
#[cfg(target_os = "macos")]
pub fn system_number(name: &str) -> io::Result<u64> {
    let name = std::ffi::CString::new(name)?;
    let mut value: u64 = 0;
    let mut size: libc::size_t = std::mem::size_of::<u64>();
    let name_text = name.as_ptr();
    let value_out: *mut libc::c_void = (&raw mut value).cast();
    let size_out: *mut libc::size_t = &raw mut size;
    let no_new_value: *mut libc::c_void = std::ptr::null_mut();
    let no_new_length: libc::size_t = 0;
    let result = unsafe { sysctlbyname(name_text, value_out, size_out, no_new_value, no_new_length) };
    if result != 0 {
        return Err(io::Error::last_os_error());
    }
    match size {
        8 => Ok(value),
        // The machine is little-endian: a number of 32 bits is in the low half.
        4 => Ok(value & 0xFFFF_FFFF),
        other => Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("the system wrote {other} bytes for a number"),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_processor_time_of_this_process_is_read_and_grows_with_work() {
        let (user_before, system_before) = own_processor_time().unwrap();
        let started = std::time::Instant::now();
        let mut value = 0x9E37_79B9_7F4A_7C15_u64;
        while started.elapsed() < Duration::from_millis(200) {
            for _ in 0..10_000 {
                value = value.rotate_left(7) ^ value.wrapping_mul(0xBF58_476D_1CE4_E5B9);
            }
        }
        std::hint::black_box(value);
        let (user_after, system_after) = own_processor_time().unwrap();
        assert!(user_after >= user_before && system_after >= system_before);
        assert!(
            user_after + system_after >= user_before + system_before + Duration::from_millis(100),
            "{user_before:?} + {system_before:?} then {user_after:?} + {system_after:?}"
        );
    }

    #[test]
    fn a_time_of_the_c_library_is_a_duration_and_a_negative_one_is_nothing() {
        let time = libc::timeval {
            tv_sec: 3,
            tv_usec: 250_000,
        };
        assert_eq!(duration_of(&time), Duration::from_millis(3_250));
        let negative = libc::timeval {
            tv_sec: -1,
            tv_usec: -1,
        };
        assert_eq!(duration_of(&negative), Duration::ZERO);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn the_places_of_the_counts_are_those_of_the_bindings_layout() {
        let of_an_integer = std::mem::size_of::<libc::integer_t>();
        assert_eq!(
            std::mem::offset_of!(libc::vm_statistics64, free_count),
            FREE_COUNT_AT * of_an_integer
        );
        assert_eq!(
            std::mem::offset_of!(libc::vm_statistics64, inactive_count),
            INACTIVE_COUNT_AT * of_an_integer
        );
        assert_eq!(
            std::mem::offset_of!(libc::vm_statistics64, speculative_count),
            SPECULATIVE_COUNT_AT * of_an_integer
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn the_system_says_its_memory_its_pages_and_this_processs_own_cost() {
        let total = system_number("hw.memsize").unwrap();
        assert!(total >= 1024 * 1024 * 1024, "{total}");
        let page = system_number("hw.pagesize").unwrap();
        assert!(page == 4096 || page == 16384, "{page}");
        let pages = host_pages().unwrap();
        assert!(pages.free + pages.inactive + pages.speculative > 0, "{pages:?}");
        assert!(
            (pages.free + pages.inactive + pages.speculative) * page <= total,
            "{pages:?}"
        );
        let usage = own_usage().unwrap();
        assert!(
            usage.footprint > 0 && usage.footprint_most >= usage.footprint,
            "{usage:?}"
        );
    }
}
