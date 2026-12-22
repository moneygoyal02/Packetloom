//! The words of the browser's bridge that the download service answers (Phase 7, subphases 7D
//! and 7F; docs/phase-7-plan.md, section 4.7; docs/api.md, section 1.19): a capture, which is a
//! download put on record by the rules the user set and taken only once its server has
//! answered the engine as it answered the browser, and the status, which is those rules.
//!
//! A capture is held to the rules twice: the extension reads them (`bridge.status`) and applies
//! them before it asks, and the engine applies them again to what it is asked, since nothing
//! the bridge brings is trusted to have been judged. What is refused is refused with a word of
//! the vocabulary and nothing else; the browser keeps its download then (`api.md` §2.2).
//!
//! **A capture is answered by the engine's own first request** (docs/roadmap.md, D126, point
//! 11, and D127). The browser cancels its download on the word `accepted`, so the word is not
//! said for a download the engine may not be able to fetch: one behind a login the engine has
//! no session for, one a form's POST began, an address that worked once. The download is put
//! on record and given a place as any other, and its answer waits for what its server says to
//! the engine's first request, which is the request of the transfer itself and no request
//! beside it:
//!
//! - **Taken**, when the first valid answer shows the file the browser described: an answer of
//!   success, the size the browser stated where both state one, and no page where the browser
//!   named another kind ([`Stated::agrees_with`]). Only then is anybody told of the download.
//! - **Left to the browser**, when the answer shows something else, when the first attempt
//!   fails, when the download ends before an answer (a refusal by the server, a question for
//!   the user, an address of the local network), or when no answer has come within
//!   [`FIRST_ANSWER_WITHIN`] of the capture, a place not being free among the reasons. The
//!   download is then stopped and taken off the record with what it left on the disk. No
//!   subscriber was told that it came, and no list shows it meanwhile; that it is gone is told,
//!   for a count that was read while its record was there.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use download_engine::Outcome;
use ipc_protocol::{
    AddOptions, AddParams, AttentionRequired, BridgeStatus, BrowserName, BrowserRules, CaptureItem,
    CaptureParams, CaptureRefusal, CaptureResult, DownloadState, DownloadSummary, ErrorBody, ErrorCode,
    Event,
};
use serde_json::Value;
use storage::{DownloadChange, DownloadRow};
use tokio::time::Instant;

use super::secrets::SessionParts;
use super::{Ended, Service, Tell, encode, number, unsigned};
use crate::router::Responder;

/// How long the engine's first request for a captured download has, from the moment the
/// capture is taken to the first valid answer. The extension waits 1,500 ms for the bridge
/// (docs/phase-7-plan.md, section 4.8), and what is left is for the browser to start the
/// bridge, for the bridge to reach the engine, and for the answer to travel back: a capture
/// that is answered is answered in time for the browser to act on it, so that a download is
/// never fetched by both.
pub(super) const FIRST_ANSWER_WITHIN: Duration = Duration::from_millis(1_050);

/// What the engine's first request for a download came to, as the task that follows the
/// download says it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum First {
    /// The first valid answer: this is what would be downloaded.
    Answered {
        total: Option<u64>,
        media_type: Option<String>,
    },
    /// The first attempt failed, and the engine would try again after a wait.
    Failed(String),
}

/// What the browser said of the file it was downloading: what the engine's first answer is
/// held against.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Stated {
    /// The size, where the browser stated one above nothing.
    size: Option<u64>,
    /// The kind, without its parameters and in lower case.
    kind: Option<String>,
    /// The ending of the name of the file, as the browser determined it or as the address has
    /// it, in lower case.
    ending: Option<String>,
}

/// A kind as servers and browsers state one, without its parameters and in lower case.
fn kind_of(media_type: &str) -> Option<String> {
    let kind = media_type
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    (!kind.is_empty()).then_some(kind)
}

/// Whether a kind is a page: what a server sends in place of a file it does not hand out.
fn is_a_page(kind: &str) -> bool {
    matches!(kind, "text/html" | "application/xhtml+xml")
}

/// Whether a kind is one that servers compress on the way to a browser that asks for it. The
/// size a browser states of such a file is that of what travelled, and the engine, which asks
/// for the file as it is, is told another: the two sizes say nothing of each other.
fn is_compressed_on_the_way(kind: &str) -> bool {
    kind.starts_with("text/")
        || kind.ends_with("+xml")
        || kind.ends_with("+json")
        || matches!(
            kind,
            "application/json"
                | "application/xml"
                | "application/javascript"
                | "application/x-javascript"
                | "application/x-ndjson"
                | "application/wasm"
                | "application/rtf"
                | "application/vnd.ms-fontobject"
                | "font/ttf"
                | "font/otf"
                | "image/bmp"
                | "image/x-icon"
        )
}

impl Stated {
    fn of(item: &CaptureItem) -> Self {
        let name = item.filename.clone().or_else(|| last_segment_of(&item.url));
        Self {
            size: item.size.filter(|size| *size > 0),
            kind: item.mime.as_deref().and_then(kind_of),
            ending: name
                .as_deref()
                .and_then(|name| name.rsplit_once('.'))
                .map(|(_, ending)| ending.to_ascii_lowercase()),
        }
    }

    /// Whether the browser was itself downloading a page: it said so, or it said no kind and
    /// the name is a page's.
    fn is_a_page(&self) -> bool {
        match &self.kind {
            Some(kind) => is_a_page(kind),
            None => matches!(self.ending.as_deref(), Some("html" | "htm" | "xhtml")),
        }
    }

    /// Whether the first valid answer the engine was given is of the file the browser
    /// described. A valid answer is one of success already: a server that refuses, or asks who
    /// is there, gives none.
    ///
    /// - A page where the browser was downloading something else is the page of a login or of
    ///   an error, sent with a status of success: refused.
    /// - Two sizes that both state the whole file, above nothing, and differ: refused, unless
    ///   the kind is one that is compressed on the way, where the browser's size is that of
    ///   what travelled. For a part of a file the engine's size is the whole the server
    ///   states, not the part; where the engine's own answer is compressed it states none.
    ///
    /// # Errors
    ///
    /// Why not, in words for the browser's console: they hold the kinds and the sizes, and
    /// nothing of the address.
    pub(super) fn agrees_with(&self, total: Option<u64>, media_type: Option<&str>) -> Result<(), String> {
        let answered = media_type.and_then(kind_of);
        if answered.as_deref().is_some_and(is_a_page) && !self.is_a_page() {
            let described = match (&self.kind, &self.ending) {
                (Some(kind), _) => format!("a file of the kind {kind}"),
                (None, Some(ending)) => format!("a file named *.{ending}"),
                (None, None) => "a file".to_owned(),
            };
            return Err(format!(
                "its server answered the engine with a page, where the browser was given {described}: \
                 the engine has not what the browser has to be let in"
            ));
        }
        if let (Some(stated), Some(total)) = (self.size, total.filter(|total| *total > 0))
            && stated != total
        {
            let kind = answered.as_deref().or(self.kind.as_deref());
            if !kind.is_some_and(is_compressed_on_the_way) {
                return Err(format!(
                    "its server offers the engine a file of {total} bytes, where the browser was given one \
                     of {stated}"
                ));
            }
        }
        Ok(())
    }
}

/// A capture whose answer waits for the engine's first request.
struct Waiting {
    respond: Responder,
    browser: BrowserName,
    stated: Stated,
    /// When the capture was taken, and when it is given up.
    since: Instant,
    until: Instant,
    /// The record as it was last written, withheld from the subscribers: what they are told
    /// when the capture is taken.
    row: Option<DownloadRow>,
}

/// The captures that are under way: those whose answer waits, and those that were left to the
/// browser and whose records are on their way out. Of none of them has anybody been told.
#[derive(Default)]
pub(super) struct Captures {
    /// Put on record for a capture a moment ago, by this very request: the capture takes them
    /// over when the adding returns.
    expected: HashSet<u64>,
    waiting: HashMap<u64, Waiting>,
    /// Left to the browser, and being taken off the record: nothing of them is told until
    /// they are gone.
    taken_back: HashSet<u64>,
}

impl Captures {
    /// A download was put on record for a capture: its first answer is the capture's to hear.
    pub(super) fn expect(&mut self, id: u64) {
        self.expected.insert(id);
    }

    /// Whether what the server first answers this download is a capture's to hear.
    pub(super) fn hears(&self, id: u64) -> bool {
        self.expected.contains(&id) || self.waiting.contains_key(&id)
    }

    /// Whether nothing of this download is told for now: its capture is not answered yet, or
    /// was refused.
    pub(super) fn withholds(&self, id: u64) -> bool {
        self.hears(id) || self.taken_back.contains(&id)
    }

    /// When the next capture is given up, while any waits.
    pub(super) fn next_due(&self) -> Option<Instant> {
        self.waiting.values().map(|waiting| waiting.until).min()
    }

    /// The downloads of which nothing has been told: what a list that is read meanwhile
    /// leaves out, so that no row is shown that may be gone a moment later. Empty but for
    /// the second in which a capture waits.
    pub(super) fn unheard(&self) -> HashSet<u64> {
        self.expected
            .iter()
            .chain(self.waiting.keys())
            .chain(&self.taken_back)
            .copied()
            .collect()
    }
}

impl Service {
    /// `bridge.status`: whether captures are taken, and the rules the extension applies before
    /// it asks.
    pub(super) fn bridge_status(&self) -> Result<Value, ErrorBody> {
        encode(BridgeStatus {
            enabled: self.settings.browser.enabled,
            rules: self.settings.browser.rules.clone(),
        })
    }

    /// `bridge.capture`: a download the browser hands over, put on record as `downloads.add`
    /// puts one, by the rules of the user and with what the browser knows of it: the name it
    /// determined, as a name the user typed; the page it was started from, as the referrer;
    /// the folder, the category and the policy by the rules of Phase 6, with the next free name
    /// where neither says what becomes of a file of the same name. The record says which
    /// browser it came from.
    ///
    /// Refused at once, with the reason: capture switched off; a private window, where the
    /// rules take none; a site, a kind or a size the rules leave to the browser; an address
    /// the engine would not add; and an address that is on record already as a download that
    /// did not fail, which is named. A download of the address that failed is added again.
    ///
    /// What is put on record is not answered here: the answer waits for the engine's first
    /// request ([`Service::first_answer`]), for at most [`FIRST_ANSWER_WITHIN`].
    pub(super) async fn capture(&mut self, params: CaptureParams, respond: Responder) {
        let since = Instant::now();
        let CaptureParams { browser, item } = params;
        let settings = &self.settings.browser;
        let left = if !settings.enabled {
            Some(CaptureRefusal::CaptureDisabled)
        } else if item.incognito && !settings.rules.private_windows {
            Some(CaptureRefusal::PrivateWindow)
        } else if let Some(why) = excluded_by(&settings.rules, &item) {
            tracing::info!(browser = %browser, why, "a capture is left to the browser by the rules");
            Some(CaptureRefusal::ExcludedByRules)
        } else {
            None
        };
        if let Some(reason) = left {
            respond.answer(encode(CaptureResult::refused(reason)));
            return;
        }
        let added = match self.put_on_record(&item, browser).await {
            Ok(added) => added,
            Err(answer) => {
                respond.answer(encode(answer));
                return;
            }
        };
        self.captures.expected.remove(&added.id);
        self.captures.waiting.insert(
            added.id,
            Waiting {
                respond,
                browser,
                stated: Stated::of(&item),
                since,
                until: since + FIRST_ANSWER_WITHIN,
                row: None,
            },
        );
    }

    /// Puts the download of a capture on record. `Err` is the answer where nothing was put
    /// there: the engine's refusal of the address, or the download that has it already.
    ///
    /// The browser's session the item carries (Phase 8, subphase 8B) goes with the download:
    /// to the engine, which asks with it, and sealed into the record's row where a key is
    /// kept. It is no part of the record, and nothing of it is told or printed.
    async fn put_on_record(
        &mut self,
        item: &CaptureItem,
        browser: BrowserName,
    ) -> Result<DownloadSummary, CaptureResult> {
        let request = |again: bool| AddParams {
            url: item.url.clone(),
            options: Some(AddOptions {
                file_name: item.filename.clone(),
                referrer: item.referrer.clone(),
                again: again.then_some(true),
                ..AddOptions::default()
            }),
        };
        let session = item.has_session().then(|| SessionParts {
            cookies: item.cookies.clone().unwrap_or_default(),
            user_agent: item.user_agent.clone(),
        });
        match self.add_captured(request(false), browser, session.clone()).await {
            Ok(download) => Ok(download),
            Err(error) if error.code == ErrorCode::Conflict && error.download.is_some() => {
                // On record already. One that failed is tried again, as the user tried again in
                // the browser; any other is the user's to resume, and the browser keeps this one.
                let on_record = error.download.unwrap_or_default();
                let failed = match self.database.download_rows(vec![number(on_record)]).await {
                    Ok(rows) => rows
                        .first()
                        .and_then(Option::as_ref)
                        .is_some_and(|row| row.status == DownloadState::Failed),
                    Err(error) => {
                        let error = self
                            .faults
                            .internal("reading the download a capture is on record as", &error);
                        return Err(refused_by_the_engine(error));
                    }
                };
                if !failed {
                    return Err(CaptureResult {
                        accepted: false,
                        download_id: Some(on_record),
                        reason: Some(CaptureRefusal::AlreadyOnRecord),
                        message: None,
                    });
                }
                self.add_captured(request(true), browser, session)
                    .await
                    .map_err(refused_by_the_engine)
            }
            Err(error) => Err(refused_by_the_engine(error)),
        }
    }

    /// The engine's first request for a download came to something. Where a capture waits for
    /// it, the capture is answered: taken, if the answer is of the file the browser described,
    /// and left to the browser otherwise.
    pub(super) async fn first_answer(&mut self, id: u64, first: First) {
        let Some(waiting) = self.captures.waiting.remove(&id) else {
            // Given up a moment ago, or no capture's: nobody waits for it.
            return;
        };
        match first {
            First::Answered { total, media_type } => {
                match waiting.stated.agrees_with(total, media_type.as_deref()) {
                    Ok(()) => self.take(id, waiting).await,
                    Err(why) => self.leave_to_the_browser(id, waiting, why).await,
                }
            }
            First::Failed(why) => {
                let why = format!("its server did not answer the engine's first request: {why}");
                self.leave_to_the_browser(id, waiting, why).await;
            }
        }
    }

    /// The wait of a capture has passed: every capture whose first answer has not come in time
    /// is left to the browser, which is still waiting and keeps its download.
    pub(super) async fn captures_due(&mut self) {
        let now = Instant::now();
        let due: Vec<u64> = self
            .captures
            .waiting
            .iter()
            .filter(|(_, waiting)| waiting.until <= now)
            .map(|(id, _)| *id)
            .collect();
        for id in due {
            let Some(waiting) = self.captures.waiting.remove(&id) else {
                continue;
            };
            let within = FIRST_ANSWER_WITHIN.as_millis();
            let why = if self.active.contains_key(&id) {
                format!("its server did not answer the engine within {within} ms")
            } else {
                format!(
                    "the engine could not ask its server within {within} ms: no place was free for it, \
                     or its queue is not running"
                )
            };
            self.leave_to_the_browser(id, waiting, why).await;
        }
    }

    /// A download at work has ended. Where a capture still waited for its first answer, the
    /// download ended without one: a refusal by its server, a question for the user, a stop.
    /// The capture is left to the browser, and the download marked to be taken off the record
    /// as it comes to rest ([`Service::ended`]).
    pub(super) async fn capture_ended(&mut self, end: &Ended) {
        let Some(waiting) = self.captures.waiting.remove(&end.id) else {
            return;
        };
        let why = match &end.outcome {
            // No download completes without a first answer, which would have come before this.
            Outcome::Completed(_) => {
                self.take(end.id, waiting).await;
                return;
            }
            Outcome::Failed(failure) => {
                format!("its server did not give the engine the file: {}", failure.detail)
            }
            Outcome::NeedsAttention { kind, failure } => format!(
                "the engine cannot fetch it without a word of the user ({kind}): {}",
                failure.detail
            ),
            Outcome::Skipped { .. } => {
                "a file of that name is there, and such downloads are left alone".to_owned()
            }
            Outcome::Stopped | Outcome::Paused | Outcome::Requeued => {
                "the download was halted before its server answered the engine".to_owned()
            }
        };
        self.say_left(end.id, waiting, &why);
        self.captures.taken_back.insert(end.id);
        if let Some(active) = self.active.get_mut(&end.id) {
            active.remove = Some(true);
        }
    }

    /// The engine ends: no capture is answered by it any more. Each is left to the browser, and
    /// its download taken off the record as the engine's end brings it to rest.
    pub(super) async fn give_up_the_captures(&mut self) {
        let waiting: Vec<u64> = self.captures.waiting.keys().copied().collect();
        for id in waiting {
            if let Some(waiting) = self.captures.waiting.remove(&id) {
                let why = "the engine is ending".to_owned();
                self.leave_to_the_browser(id, waiting, why).await;
            }
        }
    }

    /// What was written of a download, unless it is of a capture that nobody has been told of:
    /// one that waits for its answer keeps what was written, for the telling when it is taken;
    /// of one that was left to the browser nothing is told but that it is gone.
    ///
    /// That last word is told although nobody heard of the download: its record was there for
    /// a moment, and a count or a list that was read in that moment holds it. `download.removed`
    /// makes whoever follows the downloads read again, and shows nothing to one who read
    /// nothing.
    pub(super) fn unless_withheld(&mut self, change: DownloadChange) -> Option<DownloadChange> {
        match change {
            DownloadChange::Removed(row) => {
                let id = unsigned(row.id);
                self.captures.taken_back.remove(&id);
                if let Some(waiting) = self.captures.waiting.remove(&id) {
                    // Taken off the record by somebody else before its server answered.
                    self.say_left(id, waiting, "the download was taken off the record");
                }
                Some(DownloadChange::Removed(row))
            }
            DownloadChange::Added(row) | DownloadChange::Updated(row)
                if self.captures.taken_back.contains(&unsigned(row.id)) =>
            {
                None
            }
            DownloadChange::Added(row) => match self.captures.waiting.get_mut(&unsigned(row.id)) {
                Some(waiting) => {
                    waiting.row = Some(row);
                    None
                }
                None => Some(DownloadChange::Added(row)),
            },
            DownloadChange::Updated(row) => match self.captures.waiting.get_mut(&unsigned(row.id)) {
                Some(waiting) => {
                    waiting.row = Some(row);
                    None
                }
                None => Some(DownloadChange::Updated(row)),
            },
        }
    }

    /// The capture is taken: the subscribers are told of the download, as it is by now, and
    /// the browser that it may let go of its own.
    async fn take(&mut self, id: u64, waiting: Waiting) {
        let row = match waiting.row {
            Some(row) => Some(row),
            None => self
                .database
                .download_rows(vec![number(id)])
                .await
                .ok()
                .and_then(|mut rows| rows.pop().flatten()),
        };
        if let Some(row) = row {
            let summary = self.summary(&row);
            if let Some(active) = self.active.get_mut(&id) {
                active.told = Some(summary.clone());
            }
            // A download that waits for the user already says so with its first telling.
            let waits_for = (summary.state == DownloadState::NeedsAttention)
                .then_some(summary.attention)
                .flatten();
            self.publish(Event::DownloadAdded(summary));
            if let Some(kind) = waits_for {
                self.publish(Event::AttentionRequired(AttentionRequired {
                    id,
                    kind,
                    answers: kind.answers().to_vec(),
                }));
            }
        }
        tracing::info!(
            browser = %waiting.browser,
            download = id,
            answered_after_ms = u64::try_from(waiting.since.elapsed().as_millis()).unwrap_or(u64::MAX),
            "a download was captured from the browser"
        );
        waiting.respond.answer(encode(CaptureResult::accepted(id)));
    }

    /// The capture is left to the browser: the browser is told so at once, and the download is
    /// stopped and taken off the record with what it left on the disk. Nobody was told of it;
    /// that it is gone is told ([`Service::unless_withheld`]).
    async fn leave_to_the_browser(&mut self, id: u64, waiting: Waiting, why: String) {
        self.say_left(id, waiting, &why);
        self.captures.taken_back.insert(id);
        match self.active.get_mut(&id) {
            // At work: stopped first, and taken off the record when it has come to rest
            // ([`Service::ended`]), with a file it may have completed meanwhile.
            Some(active) => {
                active.remove = Some(true);
                let _ = active.tell.send(Tell::Stop);
            }
            None => {
                for (id, error) in self.remove_at_rest(&[id], true).await {
                    // It stays on record, and is told of from here on as any other.
                    self.captures.taken_back.remove(&id);
                    tracing::warn!(
                        download = id,
                        code = %error.code,
                        reason = %error.message,
                        "a capture that was left to the browser is still on record"
                    );
                }
            }
        }
    }

    /// Tells the browser that its download is its own, and why.
    fn say_left(&self, id: u64, waiting: Waiting, why: &str) {
        tracing::info!(
            browser = %waiting.browser,
            download = id,
            after_ms = u64::try_from(waiting.since.elapsed().as_millis()).unwrap_or(u64::MAX),
            why,
            "a capture is left to the browser"
        );
        waiting.respond.answer(encode(CaptureResult {
            accepted: false,
            download_id: None,
            reason: Some(CaptureRefusal::AddressRefused),
            message: Some(why.to_owned()),
        }));
    }
}

/// What the engine's refusal of the address is told the browser as: `address_refused`, with
/// the engine's words, which hold nothing of the address but its host and no secret.
fn refused_by_the_engine(error: ErrorBody) -> CaptureResult {
    CaptureResult {
        accepted: false,
        download_id: None,
        reason: Some(CaptureRefusal::AddressRefused),
        message: Some(error.message),
    }
}

/// Why the rules leave a download to the browser, if they do: its site is one that is left
/// out, its kind is not one that is captured, or it is smaller than the least size.
fn excluded_by(rules: &BrowserRules, item: &CaptureItem) -> Option<&'static str> {
    if let Some(host) = host_of(&item.url)
        && rules
            .excluded_sites
            .iter()
            .any(|site| is_of_the_site(&host, site))
    {
        return Some("its site is left to the browser");
    }
    if !rules.file_types.is_empty() {
        let name = item
            .filename
            .clone()
            .or_else(|| last_segment_of(&item.url))
            .unwrap_or_default();
        let ending = name
            .rsplit_once('.')
            .map(|(_, ending)| ending.to_ascii_lowercase());
        let is_captured = ending.is_some_and(|ending| rules.file_types.contains(&ending));
        if !is_captured {
            return Some("its kind is not one that is captured");
        }
    }
    if let (Some(least), Some(size)) = (rules.min_size, item.size)
        && size < least
    {
        return Some("it is smaller than the least size that is captured");
    }
    None
}

/// The host of an address, in lower case, without a user, a password or a port.
fn host_of(url: &str) -> Option<String> {
    let after_scheme = url.split_once("://")?.1;
    let authority = after_scheme.split(['/', '?', '#']).next()?;
    let host = authority.rsplit_once('@').map_or(authority, |(_, host)| host);
    let host = if host.starts_with('[') {
        host.split_once(']').map_or(host, |(inside, _)| &inside[1..])
    } else {
        host.rsplit_once(':').map_or(host, |(name, port)| {
            if port.chars().all(|digit| digit.is_ascii_digit()) {
                name
            } else {
                host
            }
        })
    };
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    (!host.is_empty()).then_some(host)
}

/// Whether `host` is `site` or below it.
fn is_of_the_site(host: &str, site: &str) -> bool {
    let site = site.trim_end_matches('.').to_ascii_lowercase();
    host == site || host.strip_suffix(&site).is_some_and(|above| above.ends_with('.'))
}

/// The last segment of the path of an address, without a query or a fragment: where the name
/// of a file stands where the browser named none.
fn last_segment_of(url: &str) -> Option<String> {
    let after_scheme = url.split_once("://")?.1;
    let path = after_scheme.split(['?', '#']).next()?;
    let segment = path.rsplit('/').next()?;
    (!segment.is_empty() && segment.contains('.')).then(|| segment.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(url: &str) -> CaptureItem {
        CaptureItem {
            url: url.to_owned(),
            final_url: None,
            referrer: None,
            filename: None,
            mime: None,
            size: None,
            incognito: false,
            cookies: None,
            user_agent: None,
        }
    }

    #[test]
    fn the_host_of_an_address_is_read_without_a_user_a_password_or_a_port() {
        assert_eq!(
            host_of("https://Example.org/a/b.zip").as_deref(),
            Some("example.org")
        );
        assert_eq!(
            host_of("https://user:pass@files.example.org:8443/a").as_deref(),
            Some("files.example.org")
        );
        assert_eq!(host_of("http://[::1]:8080/a").as_deref(), Some("::1"));
        assert_eq!(
            host_of("https://example.org.?x=1").as_deref(),
            Some("example.org")
        );
        assert_eq!(host_of("nothing"), None);
        assert_eq!(host_of("https:///a"), None);
    }

    #[test]
    fn a_site_covers_the_hosts_below_it_and_no_other() {
        assert!(is_of_the_site("example.org", "example.org"));
        assert!(is_of_the_site("files.example.org", "example.org"));
        assert!(is_of_the_site("files.example.org", "Example.ORG"));
        assert!(!is_of_the_site("notexample.org", "example.org"));
        assert!(!is_of_the_site("example.org.evil", "example.org"));
        assert!(!is_of_the_site("org", "example.org"));
    }

    #[test]
    fn the_rules_leave_a_download_to_the_browser_by_its_site_its_kind_and_its_size() {
        let rules = BrowserRules {
            file_types: vec!["zip".to_owned(), "iso".to_owned()],
            min_size: Some(1024),
            excluded_sites: vec!["example.net".to_owned()],
            private_windows: false,
            local_network: false,
        };
        let mut taken = item("https://example.org/file.ZIP");
        taken.size = Some(4096);
        assert_eq!(excluded_by(&rules, &taken), None);

        let mut small = taken.clone();
        small.size = Some(1023);
        assert!(excluded_by(&rules, &small).is_some());
        // A size the browser does not know leaves the download in.
        let mut unknown = taken.clone();
        unknown.size = None;
        assert_eq!(excluded_by(&rules, &unknown), None);

        let other_kind = item("https://example.org/file.exe");
        assert!(excluded_by(&rules, &other_kind).is_some());
        let mut named = item("https://example.org/download?id=5");
        named.filename = Some("Disc.iso".to_owned());
        named.size = Some(1_000_000);
        assert_eq!(excluded_by(&rules, &named), None);
        let no_name = item("https://example.org/download?id=5");
        assert!(excluded_by(&rules, &no_name).is_some());

        let mut of_the_site = item("https://cdn.example.net/file.zip");
        of_the_site.size = Some(4096);
        assert!(excluded_by(&rules, &of_the_site).is_some());

        // No rule at all: everything is captured.
        assert_eq!(excluded_by(&BrowserRules::default(), &no_name), None);
        assert_eq!(excluded_by(&BrowserRules::default(), &of_the_site), None);
    }

    fn stated(size: Option<u64>, mime: Option<&str>, filename: Option<&str>) -> Stated {
        let mut item = item("https://files.example.org/get?id=7");
        item.size = size;
        item.mime = mime.map(str::to_owned);
        item.filename = filename.map(str::to_owned);
        Stated::of(&item)
    }

    #[test]
    fn the_first_answer_is_of_the_file_the_browser_described_or_the_capture_is_left() {
        let archive = stated(Some(73_400_320), Some("application/zip"), Some("file.zip"));
        // The same file: the size the server states of the whole, and a kind that is no page.
        assert_eq!(
            archive.agrees_with(Some(73_400_320), Some("application/zip")),
            Ok(())
        );
        // Kinds differ in the words servers choose for the same bytes: that alone is nothing.
        assert_eq!(
            archive.agrees_with(Some(73_400_320), Some("application/octet-stream")),
            Ok(())
        );
        assert_eq!(archive.agrees_with(Some(73_400_320), None), Ok(()));
        // A size is compared only where both state one above nothing.
        assert_eq!(archive.agrees_with(None, Some("application/zip")), Ok(()));
        assert_eq!(archive.agrees_with(Some(0), Some("application/zip")), Ok(()));
        let unsized_ = stated(None, Some("application/zip"), Some("file.zip"));
        assert_eq!(unsized_.agrees_with(Some(5), Some("application/zip")), Ok(()));
        assert_eq!(stated(Some(0), None, None).agrees_with(Some(5), None), Ok(()));

        // Another size: another file, or the page of an error in the file's name.
        let other = archive
            .agrees_with(Some(5_120), Some("application/zip"))
            .unwrap_err();
        assert!(
            other.contains("5120 bytes") && other.contains("73400320"),
            "{other}"
        );
        assert!(archive.agrees_with(Some(73_400_321), None).is_err());
        assert!(stated(Some(10), None, None).agrees_with(Some(11), None).is_err());
    }

    #[test]
    fn a_page_in_place_of_a_file_is_the_page_of_a_login_and_leaves_the_capture_to_the_browser() {
        let archive = stated(Some(73_400_320), Some("application/zip"), Some("file.zip"));
        for page in [
            "text/html",
            "text/html; charset=utf-8",
            "TEXT/HTML",
            " application/xhtml+xml ",
        ] {
            let why = archive.agrees_with(None, Some(page)).unwrap_err();
            assert!(
                why.contains("a page") && why.contains("application/zip"),
                "{page}: {why}"
            );
            // Whatever its size: the page of a login is no part of the file.
            assert!(
                archive.agrees_with(Some(73_400_320), Some(page)).is_err(),
                "{page}"
            );
        }
        // Where the browser said no kind, the name says what it was downloading; and where it
        // said nothing at all, a page is not what a download is taken to be.
        let by_name = stated(None, None, Some("setup.exe"));
        let why = by_name.agrees_with(None, Some("text/html")).unwrap_err();
        assert!(why.contains("*.exe"), "{why}");
        let by_address = Stated::of(&item("https://files.example.org/disc.iso?mirror=2"));
        assert!(by_address.agrees_with(None, Some("text/html")).is_err());
        let nothing = Stated::of(&item("https://files.example.org/get"));
        assert!(nothing.agrees_with(None, Some("text/html")).is_err());

        // A page the browser was itself downloading as a page is taken as any file: by what
        // the browser said, or by the name where it said no kind.
        let page = stated(Some(2_000), Some("text/html; charset=utf-8"), Some("manual.html"));
        assert_eq!(page.agrees_with(Some(9_000), Some("text/html")), Ok(()));
        for name in ["manual.html", "manual.HTM", "manual.xhtml"] {
            assert_eq!(
                stated(None, None, Some(name)).agrees_with(None, Some("text/html")),
                Ok(()),
                "{name}"
            );
        }
        // But a name is not believed against the kind the browser stated.
        let named_only = stated(None, Some("application/pdf"), Some("report.html"));
        assert!(named_only.agrees_with(None, Some("text/html")).is_err());
    }

    #[test]
    fn two_sizes_of_a_kind_that_is_compressed_on_the_way_say_nothing_of_each_other() {
        // The browser's size is of what travelled, compressed for it; the engine asks for the
        // file as it is.
        for kind in [
            "text/plain",
            "text/csv; charset=utf-8",
            "application/json",
            "application/xml",
            "image/svg+xml",
            "application/ld+json",
            "application/javascript",
            "font/ttf",
        ] {
            let text = stated(Some(1_200), Some(kind), Some("data.bin"));
            assert_eq!(text.agrees_with(Some(5_000), Some(kind)), Ok(()), "{kind}");
            // By the kind of the engine's answer, where it states one; else by the browser's.
            assert_eq!(
                stated(Some(1_200), None, None).agrees_with(Some(5_000), Some(kind)),
                Ok(())
            );
            assert_eq!(text.agrees_with(Some(5_000), None), Ok(()), "{kind}");
        }
        // What is stored compressed is not compressed on the way: the sizes are of the file.
        for kind in [
            "application/zip",
            "application/pdf",
            "video/mp4",
            "application/octet-stream",
            "image/png",
        ] {
            let file = stated(Some(1_200), Some(kind), Some("data.bin"));
            assert!(file.agrees_with(Some(5_000), Some(kind)).is_err(), "{kind}");
        }
        // The engine's kind goes before the browser's: a server that calls the same download
        // an archive for one and text for the other is believed for the answer it gave.
        let said_text = stated(Some(1_200), Some("text/plain"), None);
        assert!(
            said_text
                .agrees_with(Some(5_000), Some("application/zip"))
                .is_err()
        );
    }

    #[test]
    fn what_the_browser_stated_is_read_once_without_its_parameters() {
        assert_eq!(
            stated(Some(0), Some(" Application/ZIP ; x=1"), Some("Archive.TAR.GZ")),
            Stated {
                size: None,
                kind: Some("application/zip".to_owned()),
                ending: Some("gz".to_owned()),
            }
        );
        assert_eq!(
            Stated::of(&item("https://files.example.org/a/b/readme")),
            Stated {
                size: None,
                kind: None,
                ending: None,
            }
        );
        assert_eq!(kind_of("  ;charset=utf-8"), None);
    }
}
