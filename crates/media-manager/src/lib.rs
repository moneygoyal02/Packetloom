//! The media manager (Phase 8; docs/phase-8-plan.md): the tools it runs, found on this machine
//! or fetched on the user's request from their official releases and nowhere else, and the way
//! they are run, with a closed list of arguments, a fresh environment and bounded outputs
//! (docs/security.md, section 9; docs/architecture.md, section 10).
//!
//! Subphase 8C builds the tools and the wrapper (`tools`); subphase 8D the probe, the reading of
//! what it says and the thumbnails (`media`); the transfers and the playlists of the later
//! subphases build on them. This crate starts no program itself: it
//! asks `platform-services` to (docs/architecture.md, section 4, rule 9), by an absolute path
//! it judged, and it opens no connection: what it fetches, it fetches through the engine's own
//! network code, behind a trait (`tools::fetch::Fetcher`).

pub mod jobs;
pub mod media;
pub mod tools;
