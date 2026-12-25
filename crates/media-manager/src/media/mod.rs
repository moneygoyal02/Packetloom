//! The media manager's probe (Phase 8, subphase 8D; docs/phase-8-plan.md, section 4.7): what
//! yt-dlp says of an address, read from the JSON it prints for `--dump-single-json` into what the
//! program uses of it and nothing more (`reader`); the thumbnail the item names, chosen, fetched
//! through the engine's network code and kept in a cache of a bounded size (`thumbnails`); and
//! the run of the tool that asks (`probe`).
//!
//! Every text the tool prints came from a source the program does not trust: each is held to
//! the limit of its column (docs/database.md, section 3.8), its control characters dropped, and
//! none is ever an argument of a program. The transfers (subphase 8E; `transfer`) and the
//! playlists (8F) build on what is read here.

pub mod probe;
pub mod reader;
pub mod thumbnails;
pub mod transfer;

pub use probe::{ProbeFailure, import_run, probe_run};
pub use reader::{
    ADDRESS_BYTES, CHAPTERS_MOST, Chapter, ENTRIES_MOST, FORMATS_MOST, FormatRecord, Probed, ProbedEntry,
    ProbedItem, ProbedPlaylist, ReadError, TITLE_BYTES, read,
};
pub use thumbnails::{
    CACHE_BYTES, Cache, Candidate, LEAST_PIXELS, MOST_BYTES, ThumbnailError, base64, choose, sniff,
};
pub use transfer::{TransferEnd, TransferOrder, followed, leftovers_of, transfer, transfer_run, with_suffix};
