//! Operating-system differences, kept in one place.
//!
//! This is the only library crate in which `cfg(target_os)` and similar conditions may appear
//! (docs/architecture.md, section 4, rule 6). Each difference is expressed as a pure function that
//! takes the locations the operating system reports, so the rules for all three systems can be
//! tested on any of them.
//!
//! It is also the only crate that contains `unsafe` code, and it contains it in two files:
//! `windows.rs`, with twenty-four calls to Windows that have no safe form, one read of what two
//! of them hand out, and one entry into Tokio that takes raw security attributes (rule 10;
//! docs/roadmap.md, D26, D41, D50, D65, D81, D116, D128, D154 and D157); and since Phase 11,
//! subphase 11C, `unix.rs`, with the calls to Linux and macOS that have none (a signal to a
//! tool's group, the group's priority, an extended attribute of a file, and since subphase 11G
//! the readings of the processor time, the memory and the I/O of this process and the memory
//! of the machine) and the entry into Tokio that runs the floor of a tool's sandbox in the
//! tool's own process (D161, points E and J; D164; D170). Everything else here, and everything
//! outside, reaches those calls through the safe
//! functions of [`volume`], [`system`], [`proxy`], [`keys`], [`opening`], [`origin`],
//! [`theme`], [`endpoint`], [`browsers`], [`processes`] and [`sandbox`].
//!
//! And it is the one library crate that starts another program (rule 9): the engine process,
//! beside the program that needs it ([`processes`]), the tools of the media manager (the
//! same), and the system's own program for a completed download ([`opening`]).

pub mod browsers;
pub mod cloud;
pub mod endpoint;
pub mod files;
mod identity;
pub mod keys;
mod lock;
pub mod moving;
pub mod opening;
pub mod origin;
pub mod paths;
pub mod processes;
pub mod proxy;
#[cfg(feature = "tools")]
pub mod sandbox;
#[cfg(feature = "signals")]
pub mod signals;
pub mod system;
pub mod theme;
#[cfg(unix)]
mod unix;
pub mod volume;
#[cfg(windows)]
mod windows;

pub use files::PositionalFile;
pub use identity::{AppIdentity, IdentityError};
pub use lock::{FolderLock, LockError};
pub use moving::{MoveError, Moved, move_replacing, move_without_replacing, staging_path};
pub use origin::{OriginMark, Provenance, SystemMark, mark_as_downloaded, system_mark};
pub use paths::{AppPaths, PathsError, user_downloads_dir};
#[cfg(feature = "tools")]
pub use processes::{NotHeld, Reach};
pub use proxy::{ProxyEnvironment, SystemProxyValues, WindowsProxyValues, system_proxy_values};
pub use system::{ProcessorTime, SystemMemory, processor_time, system_memory};
pub use theme::{Taskbar, taskbar};
pub use volume::{SparseFiles, VolumeFacts, free_space, largest_file_on, mark_sparse, volume_facts};
