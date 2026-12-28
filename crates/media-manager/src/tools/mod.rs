//! The tools of the media manager (docs/phase-8-plan.md, sections 2.4 to 2.6, 4.4 and 4.5):
//! pinned releases, finding, fetching, the check for a newer release, the inventory that joins
//! them, the wrapper that runs one, and the reading of what it prints.

pub mod check;
pub mod encoders;
pub mod fetch;
pub mod find;
pub mod inventory;
pub mod output;
pub mod pins;
pub mod run;
pub mod starter;
pub mod zip;

pub use check::{CheckError, Latest, check as check_latest, release_of_location};
pub use encoders::{
    Encoders, H264_ENCODERS, H264Encoder, H264Probe, OPENH264_LEAST_BITS, OPENH264_MOST_BITS,
    PROBE_FRAME_BYTES, ask_encoders, openh264_bit_rate, probe_h264,
};
pub use fetch::{
    FetchError, FetchFuture, Fetched, Fetcher, InstallError, Installed, LARGEST_ASSET, LONGEST_CHECKSUMS,
    OnProgress, Release, Unanswered, ask_version, folder_bytes, install, remove_fetched,
};
pub use find::{
    FetchedVersion, Found, Version, fetched_versions, floor_of, is_too_old, is_version_text, newest_fetched,
    on_path, program_name, runtime_of_name, tool_folder, version_in,
};
pub use inventory::{Inventory, OwnError};
pub use output::{OutputEnd, OutputLimits, Progress, redacted};
pub use pins::{FFMPEG_KEEP, PINS, Pin, home_of, pin_of};
pub use run::{
    Argument, FFMPEG_FIXED_FLAGS, FFPROBE_FIXED_FLAGS, FIXED_FLAGS, FfmpegArgument, Limits, Outcome,
    PROGRESS_TEMPLATE, Run, RunError, StreamKind, execute, make_folders, refused_flags, sweep_temporary,
};
pub use starter::{
    Reach, Restraint, Started, Starter, SystemStarter, ends_found_by_asking, floor_of_this_system,
};
