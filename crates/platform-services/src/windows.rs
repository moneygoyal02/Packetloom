//! The twenty-four calls to Windows that have no safe form in Rust's standard library, the one
//! read of what two of them hand out, and the one entry into Tokio that takes raw security
//! attributes (docs/roadmap.md, decisions D26, D41, D50, D65, D81, D116, D128, D154 and D157).
//!
//! This is the only file of the project that contains `unsafe` code. The compiler refuses it in
//! every other crate, and in every other file of this one; `cargo xtask check-architecture` checks
//! that this file is the only one that allows it, and that the calls made here are these:
//!
//! | Call | For |
//! |---|---|
//! | `GetVolumeInformationByHandleW` | Whether the volume of a file supports sparse files, and which filesystem it is |
//! | `DeviceIoControl` with `FSCTL_SET_SPARSE` | Marking a partial file sparse, so that a write far beyond its data does not zero-fill what lies between |
//! | `GetDiskFreeSpaceExW` | The free space of a volume, before a file is given its length |
//! | `GetProcessTimes` | The processor time this process has used, and since Phase 9 that of a tool it started, for the measurement of a cap |
//! | `GlobalMemoryStatusEx` | How much memory the system has, and how much of it is free |
//! | `RegGetValueW` | One value of the user's settings in the registry: the system's proxy setting is kept there (D41), the theme of the taskbar (D121), and the host manifest a browser of the user's is told of (D128) |
//! | `RegSetKeyValueW` | Writing the one value that tells a browser of the user's where the host manifest of this program is (D128): a text, the unnamed value of a key in the user's own hive, which is made if it is not there |
//! | `RegDeleteKeyExW` | Removing that key again, and no key that has keys below it (D128) |
//! | `CryptProtectData` | Sealing the key of the stored credentials for the user who runs the program (D50) |
//! | `CryptUnprotectData` | Opening that key again |
//! | `LocalFree` | Giving back the memory in which the two calls above, and the one below that makes a descriptor, hand out their result |
//! | `ShellExecuteW` | Handing a completed download, or the folder of one, to the system to be opened (D81) |
//! | `ConvertStringSecurityDescriptorToSecurityDescriptorW` | The security descriptor of the local endpoint's pipes, from its text: the user who runs the program, and nobody else (D116; `security.md` §6) |
//! | `OpenProcessToken` | The token of this process, or of the process at the other end of a pipe, for the user it belongs to |
//! | `GetTokenInformation` | The user of that token |
//! | `OpenProcess` | The process at the other end of a pipe, with the right to ask whose it is and no other |
//! | `CloseHandle` | Giving back the handles the two calls above hand out |
//! | `GetNamedPipeClientProcessId` | The process that connected to a pipe this program serves |
//! | `GetNamedPipeServerProcessId` | The process that serves a pipe this program connected to |
//! | `CreateJobObjectW` | A job object for a tool of the media manager (Phase 9, Decision B; D154): the handle the tool's process is put under, closed with the tool, so that the system ends the tool's whole tree when the engine lets go of it, by a quit or by force |
//! | `SetInformationJobObject` | The job's limits, set twice through one function: the end of the tree with the handle (`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`), and the hard cap on the processor time of the tree as a share of the machine, in Economy and Balanced |
//! | `AssignProcessToJobObject` | The tool's process put under the job, the moment it is started |
//! | `K32GetProcessMemoryInfo` | The private memory of this process, as its commit, and the most it was: the resource monitor (Phase 10, subphase 10A; D157) |
//! | `GetProcessIoCounters` | The bytes this process has read and written: the resource monitor (Phase 10, subphase 10A; D157) |
//!
//! Each is behind a function that is safe to call, with the reason written at the call. None of
//! them opens a connection or reads the content of a file. The two of the monitor read two
//! records the system keeps of this process and nothing else. The three of the job object start
//! nothing: the tool is started by the standard library as before, and put under the job after. None writes a setting of the system:
//! the two that write the registry write below `HKEY_CURRENT_USER`, the hive of the user who
//! runs the program, which is the one root this file names; they take a key by its path from
//! that root and hold no key open, so that there is no key to open, to close or to lose (the
//! owner's note on Decision C of Phase 7, `phase-7-plan.md` §16). All but one start nothing. `ShellExecuteW` is there to start something: the system
//! opens what it is handed with the program it has for it, and a file that is a program is run.
//! It is handed one path, which `opening` has checked a moment before, with the verb `open` and
//! with no arguments, and it is reached through `opening` alone. A further call, or `unsafe`
//! code in a second file, needs a new decision of the owner.
//!
//! The form of the `unsafe` blocks is fixed, so that a program can check it: each block is one of
//! the calls and nothing else, each call is made in one place, and its arguments are names,
//! borrows and numbers that were prepared in safe code before it. Nothing is computed, called or
//! dereferenced inside a block.
//!
//! **One block is of a second form, and there is one of it** (D65). The two data-protection
//! calls hand out their result in memory the system allocates, as an address and a length, and
//! reading those bytes is no call to Windows. `taken_over` reads them with
//! `std::slice::from_raw_parts_mut(address, length)`, whose two arguments are names; safe code
//! copies the bytes and wipes the system's copy, and the memory is given back. The check holds
//! the file to that one read in that one form: a second read, another function, or an argument
//! that is computed fails it.
//!
//! **One block is of a third form, and there is one of it** (D116). Tokio creates the server end
//! of a named pipe, and takes the security attributes of the pipe as a raw pointer in the one
//! entry of its that is `unsafe`: `create_with_security_attributes_raw(name, attributes)`,
//! whose two arguments are names, in `create_pipe_server`. The attributes point to a descriptor
//! this file made a moment before and holds for as long as the pipe is being created.
#![allow(unsafe_code)]

use std::fs::File;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::AsRawHandle;
use std::path::Path;
use std::time::Duration;

use tokio::net::windows::named_pipe::{NamedPipeServer, ServerOptions};
use windows_sys::Win32::Foundation::{CloseHandle, FILETIME, HANDLE, HLOCAL, LocalFree};
use windows_sys::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows_sys::Win32::Security::Cryptography::{
    CRYPT_INTEGER_BLOB, CRYPTPROTECT_PROMPTSTRUCT, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData,
    CryptUnprotectData,
};
use windows_sys::Win32::Security::{
    GetTokenInformation, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES, TOKEN_QUERY, TokenUser,
};
use windows_sys::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetVolumeInformationByHandleW};
use windows_sys::Win32::System::IO::{DeviceIoControl, OVERLAPPED};
#[cfg(feature = "tools")]
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_CPU_RATE_CONTROL_ENABLE,
    JOB_OBJECT_CPU_RATE_CONTROL_HARD_CAP, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_BASIC_LIMIT_INFORMATION, JOBOBJECT_CPU_RATE_CONTROL_INFORMATION,
    JOBOBJECT_CPU_RATE_CONTROL_INFORMATION_0, JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOBOBJECTINFOCLASS,
    JobObjectCpuRateControlInformation, JobObjectExtendedLimitInformation, SetInformationJobObject,
};
use windows_sys::Win32::System::Pipes::{GetNamedPipeClientProcessId, GetNamedPipeServerProcessId};
use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX};
use windows_sys::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_SZ, RRF_RT_ANY, RegDeleteKeyExW, RegGetValueW, RegSetKeyValueW,
};
use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows_sys::Win32::System::Threading::{
    GetProcessIoCounters, GetProcessTimes, IO_COUNTERS, OpenProcess, OpenProcessToken,
    PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use zeroize::{Zeroize, Zeroizing};

/// The control code that sets or clears the sparse attribute of a file (`winioctl.h`).
const FSCTL_SET_SPARSE: u32 = 0x0009_00C4;

/// The flag with which a volume says that it supports sparse files (`winnt.h`).
pub(crate) const FILE_SUPPORTS_SPARSE_FILES: u32 = 0x0000_0040;

/// The longest name Windows writes into a name buffer, with its terminator (`MAX_PATH + 1`).
const NAME_LENGTH: usize = 261;

/// The pseudo handle that stands for the calling process wherever a process handle is asked for.
/// It is what `GetCurrentProcess` returns, a constant that needs no call and is never closed.
const THIS_PROCESS: HANDLE = std::ptr::without_provenance_mut(usize::MAX);

/// What the calls of the registry answer that is told apart here (`winerror.h`): the value was
/// read, written or the key removed; the key or the value is not there; the value is larger
/// than the room it was given.
const ERROR_SUCCESS: u32 = 0;
const ERROR_FILE_NOT_FOUND: u32 = 2;
const ERROR_MORE_DATA: u32 = 234;

/// The longest text that is written to the registry here: a path, with room to spare.
const LONGEST_TEXT_WRITTEN: usize = 4 * 1024;

/// The room a value is given at first, and the largest value that is read at all. The values
/// that are asked for are a number, three short texts and a few dozen bytes.
const FIRST_ROOM: usize = 512;
const LARGEST_VALUE: usize = 64 * 1024;

/// The flags of the volume that holds `file`, and the name of its filesystem, for example `NTFS`.
pub(crate) fn volume_information(file: &File) -> io::Result<(u32, String)> {
    let mut flags = 0_u32;
    let mut name = [0_u16; NAME_LENGTH];
    let handle = file.as_raw_handle();
    let name_buffer = name.as_mut_ptr();
    let name_length = NAME_LENGTH as u32;
    let no_text: *mut u16 = std::ptr::null_mut();
    let no_number: *mut u32 = std::ptr::null_mut();
    // SAFETY: the handle is that of `file`, which is borrowed for the whole call. The two outputs
    // that are wanted point to locals that live across the call, the name buffer with its true
    // length. The outputs that are not wanted are null, which the function documents as allowed.
    let succeeded = unsafe {
        GetVolumeInformationByHandleW(
            handle,
            no_text,
            0,
            no_number,
            no_number,
            &raw mut flags,
            name_buffer,
            name_length,
        )
    };
    if succeeded == 0 {
        return Err(io::Error::last_os_error());
    }
    let length = name.iter().position(|unit| *unit == 0).unwrap_or(NAME_LENGTH);
    Ok((flags, String::from_utf16_lossy(&name[..length])))
}

/// Marks `file` as sparse: the parts of it that were never written take no space on the disk,
/// and a write beyond the end of its data does not have to fill what lies between with zeros.
pub(crate) fn set_sparse(file: &File) -> io::Result<()> {
    let mut returned = 0_u32;
    let handle = file.as_raw_handle();
    let no_input: *const core::ffi::c_void = std::ptr::null();
    let no_output: *mut core::ffi::c_void = std::ptr::null_mut();
    let not_overlapped: *mut OVERLAPPED = std::ptr::null_mut();
    // SAFETY: the handle is that of `file`, which is borrowed for the whole call. This control
    // code takes no input, where a missing input means "set", and gives no output, so both
    // buffers are null with a length of zero. The count of bytes returned must not be null for a
    // call that is not overlapped, and points to a local. A `File` of the standard library is
    // opened for synchronous use, so no overlapped structure is given.
    let succeeded = unsafe {
        DeviceIoControl(
            handle,
            FSCTL_SET_SPARSE,
            no_input,
            0,
            no_output,
            0,
            &raw mut returned,
            not_overlapped,
        )
    };
    if succeeded == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// A text as Windows takes it: in 16-bit units, with a zero at its end.
fn wide(text: &std::ffi::OsStr) -> io::Result<Vec<u16>> {
    let mut wide: Vec<u16> = text.encode_wide().collect();
    if wide.contains(&0) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "the text contains a zero character",
        ));
    }
    wide.push(0);
    Ok(wide)
}

/// The bytes that the user of this process may still write to the volume that holds `folder`.
pub(crate) fn free_bytes(folder: &Path) -> io::Result<u64> {
    let wide = wide(folder.as_os_str())?;
    let mut available = 0_u64;
    let path = wide.as_ptr();
    let no_number: *mut u64 = std::ptr::null_mut();
    // SAFETY: the path is a string of 16-bit units that ends in a zero and lives across the call.
    // The one output that is wanted points to a local; the two others are null, which the function
    // documents as allowed.
    let succeeded = unsafe { GetDiskFreeSpaceExW(path, &raw mut available, no_number, no_number) };
    if succeeded == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(available)
}

/// The processor time this process has used since it started: in its own code, and in the
/// system's on its behalf.
pub(crate) fn process_times() -> io::Result<(Duration, Duration)> {
    process_times_of(THIS_PROCESS)
}

/// The processor time the process behind `process` has used: this one (the pseudo handle), or
/// a tool this program started and still holds (Phase 9: the measurement of a cap).
pub(crate) fn process_times_of(process: HANDLE) -> io::Result<(Duration, Duration)> {
    const NO_TIME: FILETIME = FILETIME {
        dwLowDateTime: 0,
        dwHighDateTime: 0,
    };
    let (mut created, mut exited, mut kernel, mut user) = (NO_TIME, NO_TIME, NO_TIME, NO_TIME);
    // SAFETY: the handle is the pseudo handle of the calling process, valid for as long as the
    // process runs, or that of a child this program holds for the whole call. The four outputs
    // point to locals of the type the function writes, which live across the call.
    let succeeded = unsafe {
        GetProcessTimes(
            process,
            &raw mut created,
            &raw mut exited,
            &raw mut kernel,
            &raw mut user,
        )
    };
    if succeeded == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok((span_of(user), span_of(kernel)))
}

/// A span of time as Windows counts it: in units of 100 nanoseconds, in two halves.
fn span_of(time: FILETIME) -> Duration {
    let units = u64::from(time.dwHighDateTime) << 32 | u64::from(time.dwLowDateTime);
    Duration::from_nanos(units.saturating_mul(100))
}

/// The size of the structure `K32GetProcessMemoryInfo` fills, which it wants to be told.
const MEMORY_COUNTERS_SIZE: u32 = size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;

/// The private memory of this process in bytes, as its commit (`PrivateUsage`: what this
/// process alone has committed), and the most it was (`PeakPagefileUsage`, the peak of the
/// same count): the resource monitor (Phase 10, subphase 10A; docs/phase-10-plan.md, section
/// 4.1). Read once a second while a session follows the monitor and never otherwise.
pub(crate) fn process_memory() -> io::Result<(u64, u64)> {
    let mut counters = PROCESS_MEMORY_COUNTERS_EX {
        cb: MEMORY_COUNTERS_SIZE,
        PageFaultCount: 0,
        PeakWorkingSetSize: 0,
        WorkingSetSize: 0,
        QuotaPeakPagedPoolUsage: 0,
        QuotaPagedPoolUsage: 0,
        QuotaPeakNonPagedPoolUsage: 0,
        QuotaNonPagedPoolUsage: 0,
        PagefileUsage: 0,
        PeakPagefileUsage: 0,
        PrivateUsage: 0,
    };
    // The function takes the plain form of the structure, and fills the extended one when it
    // is told the extended size: the pointer is prepared here, outside the block.
    let counters_pointer: *mut windows_sys::Win32::System::ProcessStatus::PROCESS_MEMORY_COUNTERS =
        (&raw mut counters).cast();
    // SAFETY: the handle is the pseudo handle of the calling process, valid for as long as the
    // process runs; the output points to a local of the extended type the function fills when
    // told its size, which the third argument gives, and which lives across the call.
    let succeeded = unsafe { K32GetProcessMemoryInfo(THIS_PROCESS, counters_pointer, MEMORY_COUNTERS_SIZE) };
    if succeeded == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok((counters.PrivateUsage as u64, counters.PeakPagefileUsage as u64))
}

/// The bytes this process has read and written since it started, every I/O of it as the
/// system counts them (`ReadTransferCount`, `WriteTransferCount`): the resource monitor
/// (Phase 10, subphase 10A). Read once a second while a session follows the monitor.
pub(crate) fn process_io() -> io::Result<(u64, u64)> {
    let mut counters = IO_COUNTERS {
        ReadOperationCount: 0,
        WriteOperationCount: 0,
        OtherOperationCount: 0,
        ReadTransferCount: 0,
        WriteTransferCount: 0,
        OtherTransferCount: 0,
    };
    // SAFETY: the handle is the pseudo handle of the calling process, valid for as long as the
    // process runs; the output points to a local of exactly the type the function fills, which
    // lives across the call.
    let succeeded = unsafe { GetProcessIoCounters(THIS_PROCESS, &raw mut counters) };
    if succeeded == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok((counters.ReadTransferCount, counters.WriteTransferCount))
}

/// One value of the settings of the user who runs this process, in the registry: its kind, as
/// Windows numbers them, and its bytes. `None` if the key or the value is not there.
///
/// The value is read. Nothing is written or created, no key is left open, and nothing but the
/// registry of this machine is asked.
pub(crate) fn user_registry_value(key: &str, name: &str) -> io::Result<Option<(u32, Vec<u8>)>> {
    user_registry_value_in(key, name, FIRST_ROOM)
}

/// The same, with `room` bytes for the value at the first try.
fn user_registry_value_in(key: &str, name: &str, room: usize) -> io::Result<Option<(u32, Vec<u8>)>> {
    let key = wide(key.as_ref())?;
    let name = wide(name.as_ref())?;
    let mut bytes = vec![0_u8; room];
    loop {
        let mut kind = 0_u32;
        let mut length = u32::try_from(bytes.len()).unwrap_or(u32::MAX);
        let key_text = key.as_ptr();
        let name_text = name.as_ptr();
        let data: *mut core::ffi::c_void = bytes.as_mut_ptr().cast();
        // SAFETY: the key of the current user is a constant that is always open and never closed.
        // The two names are strings of 16-bit units that end in a zero and live across the call.
        // The kind and the length point to locals; the length holds the true size of the buffer
        // the data pointer leads to, which lives across the call, so that no more is written
        // than it has room for. The function reads the registry and changes nothing.
        let outcome = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                key_text,
                name_text,
                RRF_RT_ANY,
                &raw mut kind,
                data,
                &raw mut length,
            )
        };
        let length = length as usize;
        match outcome {
            ERROR_SUCCESS => {
                bytes.truncate(length.min(bytes.len()));
                return Ok(Some((kind, bytes)));
            }
            ERROR_FILE_NOT_FOUND => return Ok(None),
            // The function has said how much room the value needs. It is asked once more with
            // that much, in the same place.
            ERROR_MORE_DATA if length > bytes.len() && length <= LARGEST_VALUE => bytes.resize(length, 0),
            ERROR_MORE_DATA => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "a value of the registry is larger than any that is read here",
                ));
            }
            other => {
                return Err(io::Error::from_raw_os_error(
                    i32::try_from(other).unwrap_or(i32::MAX),
                ));
            }
        }
    }
}

/// Writes the unnamed value of a key of the user who runs this process, as a text. The key is
/// made if it is not there, with the keys above it.
///
/// The key is named from the root of the user's own hive, `HKEY_CURRENT_USER`, the one root
/// this file names: nothing of the machine's settings and nothing of another user's can be
/// written through this function. One value of one key is written, no key is left open, and
/// nothing but the registry of this machine is touched. The one caller is `browsers`, which
/// writes where a browser of the user's finds the host manifest of this program.
pub(crate) fn set_user_registry_text(key: &str, text: &str) -> io::Result<()> {
    let key = wide(key.as_ref())?;
    let value = wide(text.as_ref())?;
    if value.len() > LONGEST_TEXT_WRITTEN {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "the text is longer than any that is written to the registry here",
        ));
    }
    // The length in bytes, the zero at the end included, as a text value is to be given.
    let length = u32::try_from(value.len() * 2).unwrap_or(u32::MAX);
    let key_text = key.as_ptr();
    let unnamed: *const u16 = std::ptr::null();
    let data: *const core::ffi::c_void = value.as_ptr().cast();
    // SAFETY: the key of the current user is a constant that is always open and never closed.
    // The name of the key is a string of 16-bit units that ends in a zero and lives across the
    // call; the name of the value is null, which is the unnamed value of the key. The data
    // pointer leads to a buffer of exactly `length` bytes that lives across the call and ends
    // in a zero unit, as the kind `REG_SZ` says it does, and the function only reads it.
    let outcome = unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, key_text, unnamed, REG_SZ, data, length) };
    match outcome {
        ERROR_SUCCESS => Ok(()),
        other => Err(io::Error::from_raw_os_error(
            i32::try_from(other).unwrap_or(i32::MAX),
        )),
    }
}

/// Removes a key of the user who runs this process, with its values. `false` if the key was
/// not there. A key that has keys below it is not removed, and that is an error: the system
/// refuses it, so that a name that is wrong can remove no tree.
///
/// As with the writing above, the key is named from `HKEY_CURRENT_USER` and from nowhere else,
/// and no key is left open.
pub(crate) fn delete_user_registry_key(key: &str) -> io::Result<bool> {
    let key = wide(key.as_ref())?;
    let key_text = key.as_ptr();
    // SAFETY: the key of the current user is a constant that is always open and never closed.
    // The name of the key is a string of 16-bit units that ends in a zero and lives across the
    // call. The two numbers are the view of the registry, for which zero is this program's
    // own, and a field that is reserved and must be zero.
    let outcome = unsafe { RegDeleteKeyExW(HKEY_CURRENT_USER, key_text, 0, 0) };
    match outcome {
        ERROR_SUCCESS => Ok(true),
        ERROR_FILE_NOT_FOUND => Ok(false),
        other => Err(io::Error::from_raw_os_error(
            i32::try_from(other).unwrap_or(i32::MAX),
        )),
    }
}

/// The size of the structure `GlobalMemoryStatusEx` fills, which it wants to be told.
const STATUS_SIZE: u32 = size_of::<MEMORYSTATUSEX>() as u32;

/// The physical memory of the system in bytes: all of it, and what is free to be used now.
pub(crate) fn memory_status() -> io::Result<(u64, u64)> {
    let mut status = MEMORYSTATUSEX {
        dwLength: STATUS_SIZE,
        dwMemoryLoad: 0,
        ullTotalPhys: 0,
        ullAvailPhys: 0,
        ullTotalPageFile: 0,
        ullAvailPageFile: 0,
        ullTotalVirtual: 0,
        ullAvailVirtual: 0,
        ullAvailExtendedVirtual: 0,
    };
    // SAFETY: the output points to a local of exactly the type the function fills, whose first
    // field holds its size as the function requires, and which lives across the call.
    let succeeded = unsafe { GlobalMemoryStatusEx(&raw mut status) };
    if succeeded == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok((status.ullTotalPhys, status.ullAvailPhys))
}

/// Bytes as the two data-protection calls are given them: a length and an address. The calls
/// read what they are given in this way, and write nothing to it.
fn given(bytes: &[u8]) -> io::Result<CRYPT_INTEGER_BLOB> {
    let length = u32::try_from(bytes.len()).map_err(|_| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "more bytes than Windows seals at once",
        )
    })?;
    Ok(CRYPT_INTEGER_BLOB {
        cbData: length,
        pbData: bytes.as_ptr().cast_mut(),
    })
}

/// Where a data-protection call writes what it hands out: nothing, until it has.
const NOTHING_YET: CRYPT_INTEGER_BLOB = CRYPT_INTEGER_BLOB {
    cbData: 0,
    pbData: std::ptr::null_mut(),
};

/// Seals `bytes` for the user who runs this process, on this machine. What comes back can be
/// opened by [`unprotect`] in a program that runs as the same user on the same machine, and by
/// nobody else: not by another user, and not on another machine that has a copy of it.
///
/// `further_secret` is something that has to be given again for the seal to open. The product
/// gives none; a test seals with one to have a seal that does not open.
///
/// Windows shows nothing to the user for it, and fails where it would have to.
pub(crate) fn protect(bytes: &[u8], further_secret: Option<&[u8]>) -> io::Result<Vec<u8>> {
    if bytes.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "there is nothing to seal",
        ));
    }
    let input = given(bytes)?;
    let secret = further_secret.map(given).transpose()?;
    let secret_given: *const CRYPT_INTEGER_BLOB =
        secret.as_ref().map_or(std::ptr::null(), std::ptr::from_ref);
    let no_description: *const u16 = std::ptr::null();
    let reserved: *const core::ffi::c_void = std::ptr::null();
    let no_prompt: *const CRYPTPROTECT_PROMPTSTRUCT = std::ptr::null();
    let mut output = NOTHING_YET;
    // SAFETY: the input, and the further secret if there is one, are an address and the true
    // length of bytes that are borrowed for the whole call; the function reads them and writes
    // nothing to them. The description, the reserved argument and the prompt are null, which
    // the function documents as allowed. The output points to a local that lives across the
    // call; the function writes into it the address and the length of memory it has allocated,
    // which `taken_over` reads and gives back.
    let succeeded = unsafe {
        CryptProtectData(
            &raw const input,
            no_description,
            secret_given,
            reserved,
            no_prompt,
            CRYPTPROTECT_UI_FORBIDDEN,
            &raw mut output,
        )
    };
    if succeeded == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(taken_over(output).to_vec())
}

/// Opens what [`protect`] sealed, for the same user on the same machine, and with the same
/// further secret if one was given then. What comes back is wiped when it is let go of.
///
/// # Errors
///
/// If Windows does not open it: it was sealed for another user or on another machine, with
/// another further secret, or it is not a seal of Windows, or not a whole one.
pub(crate) fn unprotect(sealed: &[u8], further_secret: Option<&[u8]>) -> io::Result<Zeroizing<Vec<u8>>> {
    if sealed.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "there is nothing to open",
        ));
    }
    let input = given(sealed)?;
    let secret = further_secret.map(given).transpose()?;
    let secret_given: *const CRYPT_INTEGER_BLOB =
        secret.as_ref().map_or(std::ptr::null(), std::ptr::from_ref);
    let no_description: *mut *mut u16 = std::ptr::null_mut();
    let reserved: *const core::ffi::c_void = std::ptr::null();
    let no_prompt: *const CRYPTPROTECT_PROMPTSTRUCT = std::ptr::null();
    let mut output = NOTHING_YET;
    // SAFETY: as for `CryptProtectData` above. The input and the further secret are read and
    // not written; the description that was sealed with the data is not asked for, so its
    // output is null, as are the reserved argument and the prompt; the output points to a local
    // that lives across the call.
    let succeeded = unsafe {
        CryptUnprotectData(
            &raw const input,
            no_description,
            secret_given,
            reserved,
            no_prompt,
            CRYPTPROTECT_UI_FORBIDDEN,
            &raw mut output,
        )
    };
    if succeeded == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(taken_over(output))
}

/// Takes over what a data-protection call has handed out: the bytes are copied into memory of
/// this program that is wiped when it is let go of, the system's copy is wiped, and the memory
/// is given back to the system.
///
/// This holds the one `unsafe` block of the project that is not a call to Windows (D65). What
/// makes it sound is what this function is given: the output of a call that succeeded, or the
/// output as it was before any call, and nothing else. It is private to this file, and the two
/// functions above are its only callers.
fn taken_over(handed_out: CRYPT_INTEGER_BLOB) -> Zeroizing<Vec<u8>> {
    let address = handed_out.pbData;
    if address.is_null() {
        return Zeroizing::new(Vec::new());
    }
    // No allocation is longer than this. What is handed out here is a few hundred bytes.
    let length = (handed_out.cbData as usize).min(isize::MAX.unsigned_abs());
    // SAFETY: `address` and `length` are what a data-protection call that succeeded has just
    // written into its output: one allocation of the system's, of at least `length` bytes,
    // which the call has filled. The address is not null. From the call's return until
    // `LocalFree` below the memory belongs to this function alone: nothing else holds its
    // address, so nothing reads or writes it meanwhile, and the slice is not used after the
    // memory is given back.
    let bytes = unsafe { std::slice::from_raw_parts_mut(address, length) };
    let copy = Zeroizing::new(bytes.to_vec());
    bytes.zeroize();
    give_back(address.cast());
    copy
}

/// Gives memory the system allocated for the output of a call back to the system: the two
/// data-protection calls and the one that makes a descriptor hand out their result that way.
///
/// What makes it sound is what this function is given: the address a call that succeeded has
/// just handed out, once, with no reference into the memory left. If the function fails there
/// is nothing to be done about it.
fn give_back(memory: HLOCAL) {
    // SAFETY: the memory was allocated by the system for the output of a call, which says that
    // it is given back with this function. It is given back once, here, by the one caller that
    // held it, and no reference into it is left.
    let _ = unsafe { LocalFree(memory) };
}

/// Hands a file or a folder to the system to be opened, as a double click on it does: with the
/// program the system has for it, and a file that is a program is run.
///
/// `item` is a path that `opening` has checked a moment before: a whole path on a local disk, to
/// a plain folder or a plain file. It is handed over as a path, with the verb `open`: it is no
/// command line and no address, and the call gives it no arguments, no folder to work in and no
/// other rights than this program has. That the system took it is all the answer says; what the
/// program it started does is not this program's to see.
pub(crate) fn open_item(item: &Path) -> io::Result<()> {
    let wide_path = wide(item.as_os_str())?;
    let path = wide_path.as_ptr();
    let verb = windows_sys::w!("open");
    let owner = std::ptr::null_mut();
    let none = std::ptr::null();
    // SAFETY: both strings are NUL-terminated and live throughout this call. The optional
    // parent, arguments and working directory are null. SW_SHOWNORMAL is 1. The return
    // value is a status represented as a handle, never dereferenced or freed.
    let status = unsafe { ShellExecuteW(owner, verb, path, none, none, 1) };
    if status as isize <= 32 {
        return Err(io::Error::other(
            "Windows could not open this item. Check its file association and permissions.",
        ));
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// The local endpoint (Phase 7; docs/roadmap.md, D116; docs/security.md, section 6)
// ---------------------------------------------------------------------------------------------

/// The room the user of a token is given at first: a SID of the longest form fits in it.
const TOKEN_USER_ROOM: usize = 256;

/// The user who runs this process, as the bytes of their SID in the form Windows keeps it.
pub(crate) fn user_sid() -> io::Result<Vec<u8>> {
    let token = process_token(THIS_PROCESS)?;
    token_user(token.handle())
}

/// The user of the process with the number `process_id`, as the bytes of their SID. The process
/// is opened with the right to be asked whose it is, and no other.
pub(crate) fn user_sid_of_process(process_id: u32) -> io::Result<Vec<u8>> {
    // SAFETY: the function takes a right, a flag and a number, and hands out a handle or null.
    // The number names a process; whether it is still that process is what the token says.
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, process_id) };
    if handle.is_null() {
        return Err(io::Error::last_os_error());
    }
    let process = Owned::of(handle);
    let token = process_token(process.handle())?;
    token_user(token.handle())
}

/// A handle this program was handed out and must give back. Held as a number, so that what
/// holds it can be sent between threads (a job object lives with the tool it holds, which the
/// wrapper follows on tokio's threads); it is a handle again at the one call that closes it.
struct Owned(usize);

impl Owned {
    fn of(handle: HANDLE) -> Self {
        Self(handle as usize)
    }

    fn handle(&self) -> HANDLE {
        self.0 as HANDLE
    }
}

impl Drop for Owned {
    fn drop(&mut self) {
        let handle = self.handle();
        // SAFETY: the handle was handed out by a call that succeeded, is given back once, here,
        // and is not used afterwards. If the function fails there is nothing to be done.
        let _ = unsafe { CloseHandle(handle) };
    }
}

/// A job object for a tool of the media manager (Phase 9, Decision B; docs/phase-9-plan.md,
/// section 4.10): the tool's process is put under it the moment it is started, and the job's
/// limits are the end of the whole tree when the handle is closed (which happens when the
/// tool is let go of, by a quit or by force) and, where `cap_percent` names one, a hard cap on
/// the processor time of the tree as a share of the machine's whole capacity. With the tools
/// of the media manager (the feature `tools`), which alone start a program under a job.
#[cfg(feature = "tools")]
pub(crate) struct JobObject(Owned);

#[cfg(feature = "tools")]
impl JobObject {
    /// Makes the job with its limits set. `cap_percent` is the share of the machine the tree
    /// may use at most, 1 to 100; `None` sets no cap (Performance).
    pub(crate) fn new(cap_percent: Option<u8>) -> io::Result<Self> {
        let no_attributes: *const SECURITY_ATTRIBUTES = std::ptr::null();
        let no_name: *const u16 = std::ptr::null();
        // SAFETY: both arguments are null, which the function documents as allowed: default
        // attributes, and no name, so that no other process can open the job.
        let handle = unsafe { CreateJobObjectW(no_attributes, no_name) };
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        let job = Self(Owned::of(handle));
        let extended = JOBOBJECT_EXTENDED_LIMIT_INFORMATION {
            BasicLimitInformation: JOBOBJECT_BASIC_LIMIT_INFORMATION {
                LimitFlags: JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
                ..zeroed_basic_limits()
            },
            ..zeroed_extended_limits()
        };
        let extended_pointer: *const core::ffi::c_void = (&raw const extended).cast();
        set_job_information(
            handle,
            JobObjectExtendedLimitInformation,
            extended_pointer,
            size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        )?;
        if let Some(percent) = cap_percent {
            let rate = JOBOBJECT_CPU_RATE_CONTROL_INFORMATION {
                ControlFlags: JOB_OBJECT_CPU_RATE_CONTROL_ENABLE | JOB_OBJECT_CPU_RATE_CONTROL_HARD_CAP,
                // In hundredths of a percent of the whole machine.
                Anonymous: JOBOBJECT_CPU_RATE_CONTROL_INFORMATION_0 {
                    CpuRate: u32::from(percent.clamp(1, 100)) * 100,
                },
            };
            let rate_pointer: *const core::ffi::c_void = (&raw const rate).cast();
            set_job_information(
                handle,
                JobObjectCpuRateControlInformation,
                rate_pointer,
                size_of::<JOBOBJECT_CPU_RATE_CONTROL_INFORMATION>() as u32,
            )?;
        }
        Ok(job)
    }

    /// Puts the process behind `process` under the job.
    pub(crate) fn assign(&self, process: HANDLE) -> io::Result<()> {
        let job = self.0.handle();
        // SAFETY: the job handle is one `CreateJobObjectW` handed out and that is held by
        // `self`; the process handle is that of a child this program holds for the whole call.
        let succeeded = unsafe { AssignProcessToJobObject(job, process) };
        if succeeded == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
}

/// Sets one kind of information on a job: the one place the call is made, for both kinds.
#[cfg(feature = "tools")]
fn set_job_information(
    job: HANDLE,
    class: JOBOBJECTINFOCLASS,
    information: *const core::ffi::c_void,
    length: u32,
) -> io::Result<()> {
    // SAFETY: the job handle is one `CreateJobObjectW` handed out and that is still held; the
    // information points to a structure of the class named, which lives across the call, with
    // its true length given.
    let succeeded = unsafe { SetInformationJobObject(job, class, information, length) };
    if succeeded == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// The basic limits of a job with nothing set: every field a zero, as the structure is
/// documented to be read with only the flagged fields meaning anything.
#[cfg(feature = "tools")]
fn zeroed_basic_limits() -> JOBOBJECT_BASIC_LIMIT_INFORMATION {
    JOBOBJECT_BASIC_LIMIT_INFORMATION {
        PerProcessUserTimeLimit: 0,
        PerJobUserTimeLimit: 0,
        LimitFlags: 0,
        MinimumWorkingSetSize: 0,
        MaximumWorkingSetSize: 0,
        ActiveProcessLimit: 0,
        Affinity: 0,
        PriorityClass: 0,
        SchedulingClass: 0,
    }
}

/// The extended limits of a job with nothing set.
#[cfg(feature = "tools")]
fn zeroed_extended_limits() -> JOBOBJECT_EXTENDED_LIMIT_INFORMATION {
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION {
        BasicLimitInformation: zeroed_basic_limits(),
        IoInfo: IO_COUNTERS {
            ReadOperationCount: 0,
            WriteOperationCount: 0,
            OtherOperationCount: 0,
            ReadTransferCount: 0,
            WriteTransferCount: 0,
            OtherTransferCount: 0,
        },
        ProcessMemoryLimit: 0,
        JobMemoryLimit: 0,
        PeakProcessMemoryUsed: 0,
        PeakJobMemoryUsed: 0,
    }
}

/// The token of `process`, for the user it belongs to.
fn process_token(process: HANDLE) -> io::Result<Owned> {
    let mut token: HANDLE = std::ptr::null_mut();
    // SAFETY: the process handle is valid for the call (the pseudo handle of this process, or
    // one `OpenProcess` handed out a moment ago and that is still held). The output points to a
    // local that lives across the call.
    let succeeded = unsafe { OpenProcessToken(process, TOKEN_QUERY, &raw mut token) };
    if succeeded == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(Owned::of(token))
}

/// The user of `token`, as the bytes of their SID.
///
/// Windows writes a `TOKEN_USER` into the buffer it is given: a pointer to the SID, which lies
/// in the same buffer after the structure, and the attributes. The pointer's value is read from
/// the buffer's first bytes as a number, in safe code, and the SID's bytes are copied from where
/// it points, by the SID's own count of its parts.
fn token_user(token: HANDLE) -> io::Result<Vec<u8>> {
    let mut buffer = vec![0_u8; TOKEN_USER_ROOM];
    let mut needed = 0_u32;
    let room = u32::try_from(buffer.len()).unwrap_or(u32::MAX);
    let data: *mut core::ffi::c_void = buffer.as_mut_ptr().cast();
    // SAFETY: the token handle is one `OpenProcessToken` handed out and that is still held. The
    // buffer lives across the call, with its true length given, so no more is written than it
    // has room for; the count of bytes needed points to a local.
    let succeeded = unsafe { GetTokenInformation(token, TokenUser, data, room, &raw mut needed) };
    if succeeded == 0 {
        return Err(io::Error::last_os_error());
    }
    sid_in_token_user(&buffer, needed as usize)
}

/// The SID out of the bytes of a `TOKEN_USER` structure, as Windows wrote them into `buffer`:
/// `written` bytes of it hold the structure and, after it, the SID the structure points to.
fn sid_in_token_user(buffer: &[u8], written: usize) -> io::Result<Vec<u8>> {
    let pointer_size = size_of::<usize>();
    let written = written.min(buffer.len());
    let unreadable = || {
        io::Error::new(
            io::ErrorKind::InvalidData,
            "the user of a token could not be read",
        )
    };
    let pointer_bytes = buffer.get(..pointer_size).ok_or_else(unreadable)?;
    let mut pointer = [0_u8; size_of::<usize>()];
    pointer.copy_from_slice(pointer_bytes);
    let address = usize::from_ne_bytes(pointer);
    let base = buffer.as_ptr() as usize;
    let offset = address.checked_sub(base).ok_or_else(unreadable)?;
    let sid = buffer.get(offset..written).ok_or_else(unreadable)?;
    let length = sid_length(sid).ok_or_else(unreadable)?;
    Ok(sid[..length].to_vec())
}

/// The length of a SID from its own first bytes: the revision, the count of its parts, the six
/// bytes of its authority, and four bytes for each part. `None` where the bytes are no SID.
fn sid_length(sid: &[u8]) -> Option<usize> {
    let parts = usize::from(*sid.get(1)?);
    let length = 8 + 4 * parts;
    (sid.first() == Some(&1) && parts <= 15 && sid.len() >= length).then_some(length)
}

/// A SID as text, in the form Windows writes it: `S-1-5-21-...`, the authority as a number and
/// each part as a number. The form is documented, and is the one every tool of Windows shows.
pub(crate) fn sid_text(sid: &[u8]) -> Option<String> {
    let length = sid_length(sid)?;
    let sid = &sid[..length];
    let mut authority = 0_u64;
    for byte in &sid[2..8] {
        authority = (authority << 8) | u64::from(*byte);
    }
    let mut text = format!("S-{}-{authority}", sid[0]);
    for part in sid[8..].as_chunks::<4>().0 {
        let number = u32::from_le_bytes(*part);
        text.push('-');
        text.push_str(&number.to_string());
    }
    Some(text)
}

/// The number of the process that connected to the pipe whose server end is `pipe`.
pub(crate) fn pipe_client_process(pipe: std::os::windows::io::RawHandle) -> io::Result<u32> {
    let mut process_id = 0_u32;
    let handle: HANDLE = pipe.cast();
    // SAFETY: the handle is that of a pipe this program serves, borrowed for the call; the
    // output points to a local that lives across it.
    let succeeded = unsafe { GetNamedPipeClientProcessId(handle, &raw mut process_id) };
    if succeeded == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(process_id)
}

/// The number of the process that serves the pipe whose client end is `pipe`.
pub(crate) fn pipe_server_process(pipe: std::os::windows::io::RawHandle) -> io::Result<u32> {
    let mut process_id = 0_u32;
    let handle: HANDLE = pipe.cast();
    // SAFETY: the handle is that of a pipe this program connected to, borrowed for the call;
    // the output points to a local that lives across it.
    let succeeded = unsafe { GetNamedPipeServerProcessId(handle, &raw mut process_id) };
    if succeeded == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(process_id)
}

/// A security descriptor the system made from its text, held until it is given back. It is
/// kept as the address of the system's memory, a number, so that the door that holds it can be
/// served from any thread: the memory is the system's and is read by the system alone.
pub(crate) struct Descriptor {
    address: usize,
}

impl Descriptor {
    fn memory(&self) -> PSECURITY_DESCRIPTOR {
        std::ptr::with_exposed_provenance_mut(self.address)
    }
}

impl Drop for Descriptor {
    fn drop(&mut self) {
        give_back(self.memory().cast());
    }
}

/// A security descriptor that grants the user with the SID `sid` everything and grants nobody
/// else anything, with the list protected from what the object's container might add
/// (`D:P(A;;GA;;;<sid>)` in the language of `sddl.h`).
pub(crate) fn descriptor_for_one_user(sid: &[u8]) -> io::Result<Descriptor> {
    let sid =
        sid_text(sid).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "the SID is not one"))?;
    let text = wide(std::ffi::OsStr::new(&format!("D:P(A;;GA;;;{sid})")))?;
    let string = text.as_ptr();
    let mut memory: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
    let mut size = 0_u32;
    // SAFETY: the text is a string of 16-bit units that ends in a zero and lives across the
    // call. The two outputs point to locals that live across it; the memory handed out is held
    // by the `Descriptor` and given back with `LocalFree`, as the function documents.
    let succeeded = unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            string,
            SDDL_REVISION_1,
            &raw mut memory,
            &raw mut size,
        )
    };
    if succeeded == 0 || memory.is_null() {
        return Err(io::Error::last_os_error());
    }
    Ok(Descriptor {
        address: memory.expose_provenance(),
    })
}

/// Creates the server end of the named pipe `name` with `options`, under `descriptor`: the one
/// entry of Tokio that takes raw security attributes (D116).
pub(crate) fn create_pipe_server(
    options: &ServerOptions,
    name: &str,
    descriptor: &Descriptor,
) -> io::Result<NamedPipeServer> {
    let mut attributes = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: descriptor.memory(),
        bInheritHandle: 0,
    };
    let pointer: *mut core::ffi::c_void = (&raw mut attributes).cast();
    // SAFETY: the attributes are a local that lives across the call, with the structure's own
    // size written into it; their descriptor is held by `descriptor`, which the caller holds for
    // the whole call, and the handle is not inherited. Tokio documents that the pointer is used
    // for the creation only.
    unsafe { options.create_with_security_attributes_raw(name, pointer) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_span_of_windows_time_is_counted_in_tenths_of_a_microsecond() {
        let one_second = FILETIME {
            dwLowDateTime: 10_000_000,
            dwHighDateTime: 0,
        };
        assert_eq!(span_of(one_second), Duration::from_secs(1));
        // The high half counts 2^32 units: 429.4967296 seconds.
        let high = FILETIME {
            dwLowDateTime: 0,
            dwHighDateTime: 1,
        };
        assert_eq!(span_of(high), Duration::from_nanos(429_496_729_600));
    }

    #[test]
    fn a_sid_is_written_as_windows_writes_it() {
        // The local system: S-1-5-18. The revision, one part, the authority 5, the part 18.
        let system = [1_u8, 1, 0, 0, 0, 0, 0, 5, 18, 0, 0, 0];
        assert_eq!(sid_text(&system).as_deref(), Some("S-1-5-18"));
        // A domain user: S-1-5-21-a-b-c-1001, with the parts as little-endian numbers.
        let mut user = vec![1_u8, 5, 0, 0, 0, 0, 0, 5];
        for part in [21_u32, 3_000_000_000, 7, 123_456, 1001] {
            user.extend_from_slice(&part.to_le_bytes());
        }
        assert_eq!(
            sid_text(&user).as_deref(),
            Some("S-1-5-21-3000000000-7-123456-1001")
        );
        // A SID with the wrong revision, or too few bytes for its parts, is none.
        assert_eq!(sid_text(&[2, 1, 0, 0, 0, 0, 0, 5, 18, 0, 0, 0]), None);
        assert_eq!(sid_text(&[1, 2, 0, 0, 0, 0, 0, 5, 18, 0, 0, 0]), None);
        assert_eq!(sid_text(&[]), None);
    }

    #[test]
    fn the_sid_of_a_token_user_is_found_where_the_structure_points() {
        // A buffer as Windows fills it: the pointer to the SID first, the attributes, the SID
        // itself after the structure.
        let mut buffer = vec![0_u8; 64];
        let sid = [1_u8, 1, 0, 0, 0, 0, 0, 5, 18, 0, 0, 0];
        let at = 16;
        buffer[at..at + sid.len()].copy_from_slice(&sid);
        let address = buffer.as_ptr() as usize + at;
        buffer[..size_of::<usize>()].copy_from_slice(&address.to_ne_bytes());
        assert_eq!(sid_in_token_user(&buffer, at + sid.len()).unwrap(), sid);
        // A pointer outside the buffer, or a count of bytes that ends before the SID, is refused.
        let outside = (buffer.as_ptr() as usize).wrapping_sub(1);
        buffer[..size_of::<usize>()].copy_from_slice(&outside.to_ne_bytes());
        assert!(sid_in_token_user(&buffer, 64).is_err());
        buffer[..size_of::<usize>()].copy_from_slice(&address.to_ne_bytes());
        assert!(sid_in_token_user(&buffer, at + 4).is_err());
    }

    #[test]
    fn the_user_of_this_process_is_read_from_its_token_and_from_its_number_alike() {
        let own = user_sid().unwrap();
        let text = sid_text(&own).unwrap();
        assert!(text.starts_with("S-1-5-"), "{text}");
        let by_number = user_sid_of_process(std::process::id()).unwrap();
        assert_eq!(own, by_number);
        // A process that is not there cannot be opened.
        assert!(user_sid_of_process(u32::MAX - 1).is_err());
    }

    #[test]
    fn a_descriptor_for_one_user_is_made_from_the_users_sid() {
        let own = user_sid().unwrap();
        let descriptor = descriptor_for_one_user(&own).unwrap();
        assert!(!descriptor.memory().is_null());
        assert!(descriptor_for_one_user(&[9, 9, 9]).is_err());
    }

    #[test]
    fn the_constants_are_the_ones_windows_documents() {
        // CTL_CODE(FILE_DEVICE_FILE_SYSTEM = 9, function 49, METHOD_BUFFERED = 0, FILE_SPECIAL_ACCESS = 0).
        assert_eq!(FSCTL_SET_SPARSE, (9 << 16) | (49 << 2));
        assert_eq!(FILE_SUPPORTS_SPARSE_FILES, 64);
        assert_eq!(THIS_PROCESS.addr(), usize::MAX);
        // What `RegGetValueW` answers, as the declarations of Windows number it.
        use windows_sys::Win32::Foundation as foundation;
        assert_eq!(
            (ERROR_SUCCESS, ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA),
            (
                foundation::ERROR_SUCCESS,
                foundation::ERROR_FILE_NOT_FOUND,
                foundation::ERROR_MORE_DATA
            )
        );
    }

    /// The text of a value that is text: 16-bit units up to the zero at its end.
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

    #[test]
    fn a_value_of_the_users_settings_is_read_and_one_that_is_not_there_is_no_error() {
        // Every user of Windows has this value: where the user's temporary files go. It is kept
        // with the name of another variable in it, and comes with that name filled in.
        let (kind, bytes) = user_registry_value("Environment", "TEMP")
            .unwrap()
            .expect("the user has a folder for temporary files");
        assert_eq!(kind, windows_sys::Win32::System::Registry::REG_SZ);
        let folder = text_of(&bytes);
        assert!(!folder.is_empty() && !folder.contains('%'), "{folder}");

        // The same value with room for two bytes at first: the function is asked again with the
        // room the value needs, and what comes back is the same.
        let (again_kind, again) = user_registry_value_in("Environment", "TEMP", 2).unwrap().unwrap();
        assert_eq!((again_kind, text_of(&again)), (kind, folder));

        // A value that is not there, and a key that is not there: neither is a failure.
        assert_eq!(
            user_registry_value(
                "Environment",
                "no value of this name, the tests of dlm ask for it"
            )
            .unwrap(),
            None
        );
        assert_eq!(
            user_registry_value("Software\\no key of this name\\the tests of dlm", "Anything").unwrap(),
            None
        );
        // A name that cannot be a name is refused before Windows is asked.
        assert_eq!(
            user_registry_value("Environment", "TE\0MP").unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
    }

    #[test]
    fn a_text_is_written_below_the_users_own_hive_read_back_and_its_key_removed_again() {
        // A key of these tests' own, of this run: nothing of anybody's is written over.
        let above = format!(
            "Software\\in.moneygoyal.packetloom.tests\\windows-{}-{:x}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let key = format!("{above}\\NativeMessagingHosts\\a.host");
        assert_eq!(user_registry_value(&key, "").unwrap(), None);

        // The key is made with the keys above it, and its unnamed value is the text.
        let text = "C:\\a folder\\with ünïcödé\\manifest.json";
        set_user_registry_text(&key, text).unwrap();
        let (kind, bytes) = user_registry_value(&key, "").unwrap().unwrap();
        assert_eq!(kind, REG_SZ);
        assert_eq!(text_of(&bytes), text);
        // Written again, it is written over.
        set_user_registry_text(&key, "another").unwrap();
        let (_, bytes) = user_registry_value(&key, "").unwrap().unwrap();
        assert_eq!(text_of(&bytes), "another");

        // A key that has a key below it is not removed; the lowest is, and then those above it,
        // each once.
        let hosts = format!("{above}\\NativeMessagingHosts");
        assert!(delete_user_registry_key(&hosts).is_err());
        assert_eq!(
            user_registry_value(&key, "").unwrap().map(|(kind, _)| kind),
            Some(REG_SZ)
        );
        assert!(delete_user_registry_key(&key).unwrap());
        assert!(!delete_user_registry_key(&key).unwrap());
        assert_eq!(user_registry_value(&key, "").unwrap(), None);
        assert!(delete_user_registry_key(&hosts).unwrap());
        assert!(delete_user_registry_key(&above).unwrap());
        assert!(!delete_user_registry_key(&above).unwrap());
        // The key all tests share goes with the last of them: while another test has a key
        // below it, the system refuses, and that test removes it.
        let _ = delete_user_registry_key("Software\\in.moneygoyal.packetloom.tests");

        // What cannot be a name, or is no path that is written here, is refused before Windows
        // is asked.
        assert_eq!(
            set_user_registry_text("Software\\a\0b", "text")
                .unwrap_err()
                .kind(),
            io::ErrorKind::InvalidInput
        );
        assert_eq!(
            set_user_registry_text(&key, &"x".repeat(LONGEST_TEXT_WRITTEN))
                .unwrap_err()
                .kind(),
            io::ErrorKind::InvalidInput
        );
        assert_eq!(user_registry_value(&key, "").unwrap(), None);
    }

    /// Bytes that stand for a key in these tests.
    fn a_key() -> Vec<u8> {
        (0..32_u8).map(|place| 0xa0 ^ place).collect()
    }

    #[test]
    fn what_windows_seals_for_this_user_it_opens_again() {
        let key = a_key();
        let sealed = protect(&key, None).unwrap();
        // What is sealed is longer than the key, and the key is not in it.
        assert!(sealed.len() > key.len(), "{} bytes", sealed.len());
        assert!(!sealed.windows(key.len()).any(|window| window == key));
        assert_eq!(*unprotect(&sealed, None).unwrap(), key);

        // Sealed a second time, the same bytes are another seal, and each opens.
        let again = protect(&key, None).unwrap();
        assert_ne!(again, sealed);
        assert_eq!(*unprotect(&again, None).unwrap(), key);

        // One byte, and many: what comes back is as long as what was sealed.
        for length in [1, 31, 33, 4_096] {
            let bytes: Vec<u8> = (0..length).map(|place| (place % 251) as u8).collect();
            let sealed = protect(&bytes, None).unwrap();
            assert_eq!(*unprotect(&sealed, None).unwrap(), bytes, "{length} bytes");
        }
    }

    #[test]
    fn a_seal_does_not_open_without_the_further_secret_it_was_made_with() {
        let key = a_key();
        let sealed = protect(&key, Some(b"another secret")).unwrap();
        assert_eq!(*unprotect(&sealed, Some(b"another secret")).unwrap(), key);
        // Not without the secret, and not with another one.
        assert!(unprotect(&sealed, None).is_err());
        assert!(unprotect(&sealed, Some(b"a third secret")).is_err());
        // And one that was made without a secret does not open with one.
        let plain = protect(&key, None).unwrap();
        assert!(unprotect(&plain, Some(b"another secret")).is_err());
    }

    #[test]
    fn what_is_no_whole_seal_of_windows_does_not_open_and_nothing_is_sealed_of_nothing() {
        let sealed = protect(&a_key(), None).unwrap();
        // One bit of it, at its start, in its middle and at its end.
        for at in [0, sealed.len() / 2, sealed.len() - 1] {
            let mut changed = sealed.clone();
            changed[at] ^= 0x01;
            assert!(unprotect(&changed, None).is_err(), "byte {at}");
        }
        // Half of it, bytes that are no seal, and nothing at all.
        assert!(unprotect(&sealed[..sealed.len() / 2], None).is_err());
        assert!(unprotect(b"no seal of Windows", None).is_err());
        assert_eq!(
            unprotect(&[], None).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
        assert_eq!(
            protect(&[], None).unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
    }

    #[test]
    fn what_was_handed_out_of_nothing_is_nothing() {
        // A call that wrote no address has handed out nothing: nothing is read, and nothing is
        // given back.
        assert!(taken_over(NOTHING_YET).is_empty());
    }
}
