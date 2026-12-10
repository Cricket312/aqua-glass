//! ListenBrainz + MusicBrainz client for Discovery Radio (free, no account, no key).
//!
//! Endpoints (all documented and verified against the live services, Dec 2026):
//! * ListenBrainz Labs (`labs.api.listenbrainz.org`, no auth):
//!   `similar-recordings`, `similar-artists`, `recording-search`,
//!   `bulk-tag-lookup`, `spotify-id-from-mbid` (JSON POST batches where offered).
//! * ListenBrainz API (`api.listenbrainz.org`, no auth): `POST /1/popularity/recording`.
//! * MusicBrainz WS/2 (`musicbrainz.org/ws/2`, no auth): ISRC lookup, recording
//!   lookup, artist relationships.
//!
//! Etiquette required by both projects:
//! * a meaningful `User-Agent` with the version and a contact URL
//!   (`AquaGlass/<version> ( https://github.com/Cricket312/aqua-glass )`);
//! * at most one request per second per service (ListenBrainz additionally
//!   publishes `X-RateLimit-Remaining` / `X-RateLimit-Reset-In`, which are honoured;
//!   429 and MusicBrainz' 503 throttling pause the service for everyone);
//! * no scheduled background jobs: requests are only made while a radio session
//!   needs recommendations.
//!
//! Results are kept in small, bounded, time-limited in-memory caches (parsed
//! structs, never raw responses). Nothing here needs or sends credentials.

use crate::ratelimit;
use serde_json::{json, Value};
use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

pub const LABS: &str = "https://labs.api.listenbrainz.org";
pub const LB_API: &str = "https://api.listenbrainz.org";
pub const MB: &str = "https://musicbrainz.org/ws/2";
/// Public project page: the contact URL both services ask for in the User-Agent.
pub const CONTACT: &str = "https://github.com/Cricket312/aqua-glass";

/// Session-based similarity over ~20 years of ListenBrainz listens (the default
/// algorithm used by the ListenBrainz website).
pub const RECORDING_ALGORITHM: &str = "session_based_days_7500_session_300_contribution_5_threshold_15_limit_50_skip_30";
pub const ARTIST_ALGORITHM: &str = "session_based_days_7500_session_300_contribution_3_threshold_10_limit_100_filter_True_skip_30";

/// Largest batch sent in one POST.
pub const MAX_BATCH: usize = 50;
const TIMEOUT: Duration = Duration::from_secs(10);
/// A cooldown longer than this ends the current attempt (the radio falls back
/// and retries later) instead of keeping a thread waiting.
const MAX_WAIT: Duration = Duration::from_secs(30);

pub fn user_agent() -> String {
    format!("AquaGlass/{} ( {CONTACT} )", env!("CARGO_PKG_VERSION"))
}

// ---------------------------------------------------------------------------
// Data

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Recording {
    pub mbid: String,
    pub title: String,
    /// Artist credit as printed ("A feat. B").
    pub artist: String,
    pub artist_mbids: Vec<String>,
    pub release: String,
    pub length_ms: Option<u64>,
    pub isrcs: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SimilarRecording {
    pub mbid: String,
    pub title: String,
    pub artist: String,
    pub release: String,
    /// Raw ListenBrainz score (co-occurrence weight; only comparable within one list).
    pub score: f64,
    /// The recording this one is similar to.
    pub reference: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SimilarArtist {
    pub mbid: String,
    pub name: String,
    pub score: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RelatedArtist {
    pub mbid: String,
    pub name: String,
    /// MusicBrainz relationship type and direction, e.g. "member of band".
    pub relation: String,
    /// true: `name` is the target (e.g. "<seed> was a member of <name>").
    pub forward: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum BrainzError {
    /// The request was abandoned because its radio run is no longer current.
    Cancelled,
    /// The service asked us to slow down; usable again in about N seconds.
    RateLimited(u64),
    /// Timeout, connection problem or a 5xx answer.
    Unavailable(String),
    /// Unexpected answer (4xx other than 404/429, or an unparsable body).
    Bad(String),
}

impl std::fmt::Display for BrainzError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BrainzError::Cancelled => write!(f, "cancelled"),
            BrainzError::RateLimited(s) => write!(f, "rate limited, retry in {s} s"),
            BrainzError::Unavailable(m) => write!(f, "unavailable: {m}"),
            BrainzError::Bad(m) => write!(f, "unexpected response: {m}"),
        }
    }
}
impl std::error::Error for BrainzError {}

pub type R<T> = Result<T, BrainzError>;

// ---------------------------------------------------------------------------
// Cancellation (per thread: the radio's fetch thread installs its run check)

thread_local! {
    static CANCEL: RefCell<Option<Arc<dyn Fn() -> bool + Send + Sync>>> = const { RefCell::new(None) };
}

/// Requests made by this thread while the guard lives are abandoned as soon as
/// `cancelled()` returns true (also while waiting for the rate limiter).
pub struct CancelGuard;
pub fn cancel_when(cancelled: Arc<dyn Fn() -> bool + Send + Sync>) -> CancelGuard {
    CANCEL.with(|c| *c.borrow_mut() = Some(cancelled));
    CancelGuard
}
impl Drop for CancelGuard {
    fn drop(&mut self) {
        CANCEL.with(|c| *c.borrow_mut() = None);
    }
}
pub fn is_cancelled() -> bool {
    CANCEL.with(|c| c.borrow().as_ref().is_some_and(|f| f()))
}

/// Sleep in short slices; false if cancelled meanwhile.
fn sleep_cancellable(d: Duration) -> bool {
    let end = Instant::now() + d;
    while Instant::now() < end {
        if is_cancelled() {
            return false;
        }
        std::thread::sleep((end - Instant::now()).min(Duration::from_millis(100)));
    }
    !is_cancelled()
}

// ---------------------------------------------------------------------------
// Bounded TTL cache

pub struct TtlCache<V> {
    map: HashMap<String, (Instant, V)>,
    order: VecDeque<String>,
    max: usize,
}

impl<V: Clone> TtlCache<V> {
    pub fn new(max: usize) -> Self {
        TtlCache { map: HashMap::new(), order: VecDeque::new(), max }
    }
    pub fn get(&self, k: &str, ttl: Duration) -> Option<V> {
        self.map.get(k).filter(|(t, _)| t.elapsed() < ttl).map(|(_, v)| v.clone())
    }
    pub fn put(&mut self, k: String, v: V) {
        if self.map.insert(k.clone(), (Instant::now(), v)).is_none() {
            self.order.push_back(k);
            while self.order.len() > self.max {
                if let Some(old) = self.order.pop_front() {
                    self.map.remove(&old);
                }
            }
        }
    }
    pub fn len(&self) -> usize {
        self.map.len()
    }
    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }
    pub fn clear(&mut self) {
        self.map.clear();
        self.order.clear();
    }
}

#[derive(Default)]
struct Caches {
    isrc: Option<TtlCache<Vec<Recording>>>,
    search: Option<TtlCache<Vec<Recording>>>,
    recording: Option<TtlCache<Option<Recording>>>,
    similar: Option<TtlCache<Vec<SimilarRecording>>>,
    artists: Option<TtlCache<Vec<SimilarArtist>>>,
    related: Option<TtlCache<Vec<RelatedArtist>>>,
    tags: Option<TtlCache<Vec<(String, f32)>>>,
    popularity: Option<TtlCache<Option<u64>>>,
    spotify: Option<TtlCache<Vec<String>>>,
}

fn c<V: Clone>(slot: &mut Option<TtlCache<V>>, max: usize) -> &mut TtlCache<V> {
    slot.get_or_insert_with(|| TtlCache::new(max))
}

// ---------------------------------------------------------------------------
// Status (for Settings › Discovery Radio › Providers)

#[derive(Clone, Debug, Default)]
pub struct ServiceStatus {
    pub requests: u64,
    pub failures: u64,
    pub cache_hits: u64,
    /// Unix seconds of the last successful answer.
    pub last_ok: Option<i64>,
    pub last_error: Option<(i64, String)>,
    pub cooldown_left: Option<Duration>,
    pub total_429: u64,
}

#[derive(Clone, Debug, Default)]
pub struct Status {
    pub listenbrainz: ServiceStatus,
    pub musicbrainz: ServiceStatus,
    pub cached_entries: usize,
}

// ---------------------------------------------------------------------------
// Client

pub struct Brainz {
    caches: Mutex<Caches>,
    /// One request at a time (both services allow 1/s anyway); a request that
    /// waited here re-checks the cache, so identical concurrent requests are
    /// only sent once.
    lane: Mutex<()>,
    ttl_secs: AtomicU64,
    stats: Mutex<(ServiceStatus, ServiceStatus)>,
}

/// The process-wide client (shares caches between radio sessions).
pub fn shared() -> &'static Brainz {
    static B: OnceLock<Brainz> = OnceLock::new();
    B.get_or_init(Brainz::new)
}

enum Svc {
    Lb,
    Mb,
}

fn svc_of(url: &str) -> Svc {
    if url.starts_with(MB) {
        Svc::Mb
    } else {
        Svc::Lb
    }
}

/// Rate-limit group: both ListenBrainz hosts count as one application.
fn group(s: &Svc) -> &'static str {
    match s {
        Svc::Lb => "listenbrainz.org",
        Svc::Mb => "musicbrainz.org",
    }
}

impl Default for Brainz {
    fn default() -> Self {
        Self::new()
    }
}

impl Brainz {
    pub fn new() -> Brainz {
        Brainz { caches: Mutex::new(Caches::default()), lane: Mutex::new(()), ttl_secs: AtomicU64::new(7 * 86400), stats: Mutex::new(Default::default()) }
    }

    /// Cache lifetime (Settings › Discovery Radio › Cache expiry).
    pub fn set_ttl(&self, d: Duration) {
        self.ttl_secs.store(d.as_secs().max(60), Ordering::Relaxed);
    }
    fn ttl(&self) -> Duration {
        Duration::from_secs(self.ttl_secs.load(Ordering::Relaxed))
    }

    pub fn clear_cache(&self) {
        *self.caches.lock().unwrap() = Caches::default();
    }

    pub fn status(&self) -> Status {
        let (mut lb, mut mb) = self.stats.lock().unwrap().clone();
        let a = ratelimit::status("listenbrainz.org");
        lb.cooldown_left = a.cooldown_left;
        lb.total_429 = a.total_429;
        let b = ratelimit::status("musicbrainz.org");
        mb.cooldown_left = b.cooldown_left;
        mb.total_429 = b.total_429;
        let c = self.caches.lock().unwrap();
        fn n<V: Clone>(x: &Option<TtlCache<V>>) -> usize {
            x.as_ref().map_or(0, |c| c.len())
        }
        let cached = n(&c.isrc) + n(&c.search) + n(&c.recording) + n(&c.similar) + n(&c.artists) + n(&c.related) + n(&c.tags) + n(&c.popularity) + n(&c.spotify);
        Status { listenbrainz: lb, musicbrainz: mb, cached_entries: cached }
    }

    fn note(&self, s: &Svc, ok: Result<(), String>) {
        let mut g = self.stats.lock().unwrap();
        let st = match s {
            Svc::Lb => &mut g.0,
            Svc::Mb => &mut g.1,
        };
        st.requests += 1;
        let now = aqua_core::storage::now_unix();
        match ok {
            Ok(()) => st.last_ok = Some(now),
            Err(e) => {
                st.failures += 1;
                st.last_error = Some((now, e));
            }
        }
    }
    fn hit(&self, s: Svc) {
        let mut g = self.stats.lock().unwrap();
        match s {
            Svc::Lb => g.0.cache_hits += 1,
            Svc::Mb => g.1.cache_hits += 1,
        }
    }

    /// One HTTP exchange with pacing, Reset-In/Retry-After handling, bounded
    /// retries with exponential back-off, and cancellation. 404 → Ok(None).
    fn request(&self, url: &str, body: Option<&Value>) -> R<Option<Value>> {
        let svc = svc_of(url);
        let grp = group(&svc);
        let mut attempt = 0u32;
        loop {
            if is_cancelled() {
                return Err(BrainzError::Cancelled);
            }
            // pacing (1 request/s per service) and shared cooldowns
            loop {
                let wait = ratelimit::reserve_now(grp);
                if wait.is_zero() {
                    break;
                }
                if wait > MAX_WAIT {
                    return Err(BrainzError::RateLimited(wait.as_secs().max(1)));
                }
                if !sleep_cancellable(wait) {
                    return Err(BrainzError::Cancelled);
                }
            }
            let rb = match body {
                Some(b) => crate::http().post(url).json(b),
                None => crate::http().get(url),
            };
            let resp = rb.header(reqwest::header::USER_AGENT, user_agent()).header(reqwest::header::ACCEPT, "application/json").timeout(TIMEOUT).send();
            let retry = |attempt: u32| Duration::from_millis(500 << attempt.min(4));
            let resp = match resp {
                Ok(r) => r,
                Err(e) => {
                    let msg = aqua_core::secrets::scrub(&e.to_string());
                    self.note(&svc, Err(msg.clone()));
                    attempt += 1;
                    if attempt > 2 {
                        return Err(BrainzError::Unavailable(if e.is_timeout() { "timed out".into() } else { msg }));
                    }
                    if !sleep_cancellable(retry(attempt)) {
                        return Err(BrainzError::Cancelled);
                    }
                    continue;
                }
            };
            let status = resp.status().as_u16();
            let h = |k: &str| resp.headers().get(k).and_then(|v| v.to_str().ok()).map(|s| s.to_string());
            let reset_in = h("x-ratelimit-reset-in").and_then(|v| v.trim().parse::<f64>().ok()).map(|s| Duration::from_secs_f64(s.clamp(0.0, 3600.0)));
            let remaining = h("x-ratelimit-remaining").and_then(|v| v.trim().parse::<i64>().ok());
            let retry_after = crate::parse_retry_after(h("retry-after").as_deref());
            if remaining == Some(0) {
                // the window is used up: don't send anything until it resets
                ratelimit::defer(grp, reset_in.unwrap_or(Duration::from_secs(10)));
            }
            match status {
                200..=299 => {
                    let text = resp.text().map_err(|e| BrainzError::Unavailable(e.to_string()))?;
                    ratelimit::on_success(grp);
                    self.note(&svc, Ok(()));
                    if text.trim().is_empty() {
                        return Ok(Some(Value::Null));
                    }
                    return serde_json::from_str(&text).map(Some).map_err(|e| BrainzError::Bad(format!("invalid JSON: {e}")));
                }
                404 => {
                    self.note(&svc, Ok(()));
                    return Ok(None);
                }
                429 | 503 => {
                    // 503 is MusicBrainz' "you are sending too fast" answer
                    let w = ratelimit::on_429(grp, reset_in.or(retry_after));
                    self.note(&svc, Err(format!("HTTP {status} (throttled)")));
                    attempt += 1;
                    if attempt > 2 || w > MAX_WAIT {
                        return Err(BrainzError::RateLimited(w.as_secs().max(1)));
                    }
                }
                500..=599 => {
                    self.note(&svc, Err(format!("HTTP {status}")));
                    attempt += 1;
                    if attempt > 2 {
                        return Err(BrainzError::Unavailable(format!("HTTP {status}")));
                    }
                    if !sleep_cancellable(retry(attempt)) {
                        return Err(BrainzError::Cancelled);
                    }
                }
                _ => {
                    let text: String = resp.text().unwrap_or_default().chars().take(200).collect();
                    let msg = format!("HTTP {status}: {}", aqua_core::secrets::scrub(&text));
                    self.note(&svc, Err(msg.clone()));
                    return Err(BrainzError::Bad(msg));
                }
            }
        }
    }

    /// Cached single-key request: `get` reads the cache, `fetch` performs the request.
    fn cached<V: Clone>(&self, svc: Svc, read: impl Fn(&mut Caches) -> Option<V>, fetch: impl FnOnce() -> R<V>, write: impl FnOnce(&mut Caches, V)) -> R<V> {
        if let Some(v) = read(&mut self.caches.lock().unwrap()) {
            self.hit(svc);
            return Ok(v);
        }
        let _lane = self.lane.lock().unwrap();
        if let Some(v) = read(&mut self.caches.lock().unwrap()) {
            self.hit(svc);
            return Ok(v); // fetched by another thread while we waited
        }
        let v = fetch()?;
        write(&mut self.caches.lock().unwrap(), v.clone());
        Ok(v)
    }

    // --- MusicBrainz ---------------------------------------------------------

    /// Recordings carrying this ISRC (with artist credits).
    pub fn isrc_lookup(&self, isrc: &str) -> R<Vec<Recording>> {
        let isrc = isrc.trim().to_uppercase();
        if isrc.len() != 12 || !isrc.chars().all(|c| c.is_ascii_alphanumeric()) {
            return Ok(vec![]);
        }
        let ttl = self.ttl();
        self.cached(
            Svc::Mb,
            |c| c.isrc.as_ref().and_then(|x| x.get(&isrc, ttl)),
            || Ok(self.request(&format!("{MB}/isrc/{isrc}?inc=artist-credits&fmt=json"), None)?.map(|v| parse_mb_recordings(&v["recordings"])).unwrap_or_default()),
            |c, v| self::c(&mut c.isrc, 256).put(isrc.clone(), v),
        )
    }

    /// One recording with artist credits and ISRCs (None = unknown MBID).
    pub fn recording(&self, mbid: &str) -> R<Option<Recording>> {
        if !is_mbid(mbid) {
            return Ok(None);
        }
        let ttl = self.ttl();
        self.cached(
            Svc::Mb,
            |c| c.recording.as_ref().and_then(|x| x.get(mbid, ttl)),
            || Ok(self.request(&format!("{MB}/recording/{mbid}?inc=artist-credits+isrcs&fmt=json"), None)?.and_then(|v| parse_mb_recording(&v))),
            |c, v| self::c(&mut c.recording, 256).put(mbid.to_string(), v),
        )
    }

    /// Artists related through MusicBrainz relationships (members, groups,
    /// collaborations, side projects) — used when similarity data is missing.
    pub fn related_artists(&self, artist_mbid: &str) -> R<Vec<RelatedArtist>> {
        if !is_mbid(artist_mbid) {
            return Ok(vec![]);
        }
        let ttl = self.ttl();
        self.cached(
            Svc::Mb,
            |c| c.related.as_ref().and_then(|x| x.get(artist_mbid, ttl)),
            || Ok(self.request(&format!("{MB}/artist/{artist_mbid}?inc=artist-rels&fmt=json"), None)?.map(|v| parse_mb_relations(&v)).unwrap_or_default()),
            |c, v| self::c(&mut c.related, 32).put(artist_mbid.to_string(), v),
        )
    }

    // --- ListenBrainz ----------------------------------------------------------

    /// Labs metadata search (includes covers/live versions: callers must filter).
    pub fn recording_search(&self, artist: &str, title: &str) -> R<Vec<Recording>> {
        let q = format!("{} {}", artist.trim(), title.trim());
        let key = q.to_lowercase();
        let ttl = self.ttl();
        self.cached(
            Svc::Lb,
            |c| c.search.as_ref().and_then(|x| x.get(&key, ttl)),
            || {
                let u = url::Url::parse_with_params(&format!("{LABS}/recording-search/json"), &[("query", q.as_str())]).map_err(|e| BrainzError::Bad(e.to_string()))?;
                Ok(self.request(u.as_str(), None)?.map(|v| parse_labs_search(&v)).unwrap_or_default())
            },
            |c, v| self::c(&mut c.search, 256).put(key.clone(), v),
        )
    }

    /// Recordings listened to in the same sessions as each of `mbids` (one batch request).
    pub fn similar_recordings(&self, mbids: &[String]) -> R<Vec<SimilarRecording>> {
        let ttl = self.ttl();
        let mut out = Vec::new();
        let mut missing = Vec::new();
        {
            let c = self.caches.lock().unwrap();
            for m in mbids.iter().filter(|m| is_mbid(m)) {
                match c.similar.as_ref().and_then(|x| x.get(m, ttl)) {
                    Some(v) => out.extend(v),
                    None => missing.push(m.clone()),
                }
            }
        }
        if mbids.len() > missing.len() {
            self.hit(Svc::Lb);
        }
        if missing.is_empty() {
            return Ok(out);
        }
        let _lane = self.lane.lock().unwrap();
        let body = json!([{ "recording_mbids": missing, "algorithm": RECORDING_ALGORITHM }]);
        let v = self.request(&format!("{LABS}/similar-recordings/json"), Some(&body))?.unwrap_or(Value::Null);
        let got = parse_similar_recordings(&v);
        let mut c = self.caches.lock().unwrap();
        for m in &missing {
            let mine: Vec<SimilarRecording> = got.iter().filter(|r| &r.reference == m).cloned().collect();
            self::c(&mut c.similar, 48).put(m.clone(), mine);
        }
        out.extend(got);
        Ok(out)
    }

    /// Artists listened to in the same sessions as `artist_mbid`.
    pub fn similar_artists(&self, artist_mbid: &str) -> R<Vec<SimilarArtist>> {
        if !is_mbid(artist_mbid) {
            return Ok(vec![]);
        }
        let ttl = self.ttl();
        self.cached(
            Svc::Lb,
            |c| c.artists.as_ref().and_then(|x| x.get(artist_mbid, ttl)),
            || {
                let body = json!([{ "artist_mbids": [artist_mbid], "algorithm": ARTIST_ALGORITHM }]);
                let mut v = self.request(&format!("{LABS}/similar-artists/json"), Some(&body))?.map(|v| parse_similar_artists(&v)).unwrap_or_default();
                v.truncate(60);
                Ok(v)
            },
            |c, v| self::c(&mut c.artists, 32).put(artist_mbid.to_string(), v),
        )
    }

    /// Batched per-recording lookups through `read`/`write` cache slots.
    fn batched<V: Clone>(&self, mbids: &[String], slot: fn(&mut Caches) -> &mut Option<TtlCache<V>>, max: usize, fetch: impl Fn(&[String]) -> R<HashMap<String, V>>, absent: V) -> R<HashMap<String, V>> {
        let ttl = self.ttl();
        let mut out = HashMap::new();
        let mut missing: Vec<String> = Vec::new();
        {
            let mut c = self.caches.lock().unwrap();
            let s = slot(&mut c);
            for m in mbids.iter().filter(|m| is_mbid(m)) {
                match s.as_ref().and_then(|x| x.get(m, ttl)) {
                    Some(v) => {
                        out.insert(m.clone(), v);
                    }
                    None if !missing.contains(m) => missing.push(m.clone()),
                    None => {}
                }
            }
        }
        if !out.is_empty() {
            self.hit(Svc::Lb);
        }
        for chunk in missing.chunks(MAX_BATCH) {
            let _lane = self.lane.lock().unwrap();
            let got = fetch(chunk)?;
            let mut c = self.caches.lock().unwrap();
            let s = self::c(slot(&mut c), max);
            for m in chunk {
                // remember misses too (the answer simply has no entry for them)
                let v = got.get(m).cloned().unwrap_or_else(|| absent.clone());
                s.put(m.clone(), v.clone());
                out.insert(m.clone(), v);
            }
            break_if_cancelled()?;
        }
        Ok(out)
    }

    /// Top tags (recording, else artist / release-group tags) per recording, weight 0..1.
    pub fn tags(&self, mbids: &[String]) -> R<HashMap<String, Vec<(String, f32)>>> {
        self.batched(
            mbids,
            |c| &mut c.tags,
            1500,
            |chunk| {
                let body: Vec<Value> = chunk.iter().map(|m| json!({ "recording_mbid": m })).collect();
                let v = self.request(&format!("{LABS}/bulk-tag-lookup/json"), Some(&Value::Array(body)))?.unwrap_or(Value::Null);
                Ok(parse_tags(&v))
            },
            Vec::new(),
        )
    }

    /// Distinct ListenBrainz listeners per recording (None = no data).
    pub fn popularity(&self, mbids: &[String]) -> R<HashMap<String, Option<u64>>> {
        self.batched(
            mbids,
            |c| &mut c.popularity,
            3000,
            |chunk| {
                let body = json!({ "recording_mbids": chunk });
                let v = self.request(&format!("{LB_API}/1/popularity/recording"), Some(&body))?.unwrap_or(Value::Null);
                Ok(parse_popularity(&v).into_iter().map(|(k, n)| (k, Some(n))).collect())
            },
            None,
        )
    }

    /// Spotify track ids mapped from recording MBIDs by ListenBrainz.
    pub fn spotify_ids(&self, mbids: &[String]) -> R<HashMap<String, Vec<String>>> {
        self.batched(
            mbids,
            |c| &mut c.spotify,
            1500,
            |chunk| {
                let body: Vec<Value> = chunk.iter().map(|m| json!({ "recording_mbid": m })).collect();
                let v = self.request(&format!("{LABS}/spotify-id-from-mbid/json"), Some(&Value::Array(body)))?.unwrap_or(Value::Null);
                Ok(parse_spotify_ids(&v))
            },
            Vec::new(),
        )
    }
}

fn break_if_cancelled() -> R<()> {
    if is_cancelled() {
        Err(BrainzError::Cancelled)
    } else {
        Ok(())
    }
}

pub fn is_mbid(s: &str) -> bool {
    s.len() == 36 && s.chars().enumerate().all(|(i, c)| if [8, 13, 18, 23].contains(&i) { c == '-' } else { c.is_ascii_hexdigit() })
}

// ---------------------------------------------------------------------------
// Parsing (pure; unit tested with real response shapes)

fn st(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_string()
}

fn credit_line(ac: &Value) -> (String, Vec<String>) {
    let mut name = String::new();
    let mut ids = Vec::new();
    for c in ac.as_array().into_iter().flatten() {
        name.push_str(c["name"].as_str().or(c["artist"]["name"].as_str()).unwrap_or_default());
        name.push_str(c["joinphrase"].as_str().unwrap_or_default());
        let id = st(&c["artist"]["id"]);
        if !id.is_empty() {
            ids.push(id);
        }
    }
    (name, ids)
}

pub fn parse_mb_recording(v: &Value) -> Option<Recording> {
    let mbid = st(&v["id"]);
    if mbid.is_empty() {
        return None;
    }
    let (artist, artist_mbids) = credit_line(&v["artist-credit"]);
    Some(Recording {
        mbid,
        title: st(&v["title"]),
        artist,
        artist_mbids,
        release: String::new(),
        length_ms: v["length"].as_u64(),
        isrcs: v["isrcs"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(|s| s.to_string())).collect(),
    })
}

pub fn parse_mb_recordings(v: &Value) -> Vec<Recording> {
    v.as_array().into_iter().flatten().filter_map(parse_mb_recording).collect()
}

pub fn parse_mb_relations(v: &Value) -> Vec<RelatedArtist> {
    let mut out: Vec<RelatedArtist> = Vec::new();
    for r in v["relations"].as_array().into_iter().flatten() {
        let a = &r["artist"];
        let mbid = st(&a["id"]);
        let kind = st(&r["type"]);
        // name changes are the same act, not a related one
        if mbid.is_empty() || kind == "artist rename" || out.iter().any(|x| x.mbid == mbid) {
            continue;
        }
        out.push(RelatedArtist { mbid, name: st(&a["name"]), relation: kind, forward: r["direction"].as_str() == Some("forward") });
    }
    out
}

pub fn parse_labs_search(v: &Value) -> Vec<Recording> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| {
            let mbid = st(&r["recording_mbid"]);
            (!mbid.is_empty()).then(|| Recording { mbid, title: st(&r["recording_name"]), artist: st(&r["artist_credit_name"]), release: st(&r["release_name"]), ..Default::default() })
        })
        .take(25)
        .collect()
}

pub fn parse_similar_recordings(v: &Value) -> Vec<SimilarRecording> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| {
            let mbid = st(&r["recording_mbid"]);
            (!mbid.is_empty()).then(|| SimilarRecording {
                mbid,
                title: st(&r["recording_name"]),
                artist: st(&r["artist_credit_name"]),
                release: st(&r["release_name"]),
                score: r["score"].as_f64().unwrap_or(0.0),
                reference: st(&r["reference_mbid"]),
            })
        })
        .collect()
}

pub fn parse_similar_artists(v: &Value) -> Vec<SimilarArtist> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|a| {
            let mbid = st(&a["artist_mbid"]);
            (!mbid.is_empty()).then(|| SimilarArtist { mbid, name: st(&a["name"]), score: a["score"].as_f64().unwrap_or(0.0) })
        })
        .collect()
}

/// Weight per tag: recording tags count fully, artist / release-group tags half;
/// normalised to the strongest tag; top 10 kept.
pub fn parse_tags(v: &Value) -> HashMap<String, Vec<(String, f32)>> {
    let mut acc: HashMap<String, HashMap<String, f32>> = HashMap::new();
    for t in v.as_array().into_iter().flatten() {
        let m = st(&t["recording_mbid"]);
        let tag = st(&t["tag"]).trim().to_lowercase();
        if m.is_empty() || tag.is_empty() {
            continue;
        }
        let n = t["tag_count"].as_f64().unwrap_or(1.0).max(1.0) as f32;
        let w = if t["source"].as_str() == Some("recording") { 1.0 } else { 0.5 };
        *acc.entry(m).or_default().entry(tag).or_default() += n.ln_1p() * w;
    }
    acc.into_iter()
        .map(|(m, tags)| {
            let mut v: Vec<(String, f32)> = tags.into_iter().collect();
            v.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
            v.truncate(10);
            let top = v.first().map(|x| x.1).unwrap_or(1.0).max(1e-6);
            for x in &mut v {
                x.1 /= top;
            }
            (m, v)
        })
        .collect()
}

pub fn parse_popularity(v: &Value) -> HashMap<String, u64> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| Some((st(&r["recording_mbid"]), r["total_user_count"].as_u64()?)))
        .filter(|(m, _)| !m.is_empty())
        .collect()
}

pub fn parse_spotify_ids(v: &Value) -> HashMap<String, Vec<String>> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| {
            let ids: Vec<String> = r["spotify_track_ids"].as_array()?.iter().filter_map(|x| x.as_str()).filter(|s| s.len() == 22 && s.chars().all(|c| c.is_ascii_alphanumeric())).map(|s| s.to_string()).collect();
            Some((st(&r["recording_mbid"]), ids))
        })
        .filter(|(m, _)| !m.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn user_agent_has_version_and_contact() {
        let ua = user_agent();
        assert!(ua.starts_with("AquaGlass/") && ua.contains(env!("CARGO_PKG_VERSION")) && ua.contains("( https://github.com/Cricket312/aqua-glass )"), "{ua}");
    }

    #[test]
    fn mbid_validation() {
        assert!(is_mbid("9e2ad5bc-c6f9-40d2-a36f-3122ee2072a3"));
        assert!(!is_mbid("9e2ad5bc-c6f9-40d2-a36f-3122ee2072a"));
        assert!(!is_mbid("../../etc/passwd-aaaaaaaaaaaaaaaaaaaaa"));
    }

    #[test]
    fn parses_real_shapes() {
        // shapes captured from the live services (trimmed)
        let mb: Value = serde_json::from_str(r#"{"id":"9e2ad5bc-c6f9-40d2-a36f-3122ee2072a3","title":"Karma Police","length":262426,
            "isrcs":["GBAYE9701368"],"artist-credit":[{"name":"Radiohead","joinphrase":"","artist":{"id":"a74b1b7f-71a5-4011-9441-d0b5e4122711","name":"Radiohead"}}]}"#).unwrap();
        let r = parse_mb_recording(&mb).unwrap();
        assert_eq!((r.title.as_str(), r.artist.as_str(), r.length_ms), ("Karma Police", "Radiohead", Some(262426)));
        assert_eq!(r.artist_mbids, vec!["a74b1b7f-71a5-4011-9441-d0b5e4122711"]);
        assert_eq!(r.isrcs, vec!["GBAYE9701368"]);

        let sim: Value = serde_json::from_str(r#"[{"recording_mbid":"d201070b-ff15-49ce-877b-f91032617faf","recording_name":"Where Is My Mind?","artist_credit_name":"Pixies","artist_credit_mbids":null,"release_name":"Surfer Rosa","release_mbid":"9aebe9d4-18ac-4a43-9b00-19e2003aa076","caa_id":3350498477,"score":1198,"reference_mbid":"9e2ad5bc-c6f9-40d2-a36f-3122ee2072a3"}]"#).unwrap();
        let s = parse_similar_recordings(&sim);
        assert_eq!(s[0].artist, "Pixies");
        assert_eq!(s[0].score, 1198.0);

        let tags: Value = serde_json::from_str(r#"[{"recording_mbid":"m","tag":"Rock","tag_count":12,"percent":0.1,"source":"artist"},{"recording_mbid":"m","tag":"alternative rock","tag_count":5,"percent":0.1,"source":"recording"},{"recording_mbid":"m","tag":"rock","tag_count":3,"source":"recording"}]"#).unwrap();
        let t = parse_tags(&tags);
        assert_eq!(t["m"][0].0, "rock");
        assert!((t["m"][0].1 - 1.0).abs() < 1e-6 && t["m"][1].1 < 1.0);

        let pop: Value = serde_json::from_str(r#"[{"recording_mbid":"a","total_listen_count":5,"total_user_count":3},{"recording_mbid":"b","total_listen_count":null,"total_user_count":null}]"#).unwrap();
        let p = parse_popularity(&pop);
        assert_eq!(p.get("a"), Some(&3));
        assert!(!p.contains_key("b"), "missing data is not turned into a zero");

        let sp: Value = serde_json::from_str(r#"[{"recording_mbid":"x","spotify_track_ids":["4ATqRSUOTSCRAVTHVL05qg","bad id"]}]"#).unwrap();
        assert_eq!(parse_spotify_ids(&sp)["x"], vec!["4ATqRSUOTSCRAVTHVL05qg"]);

        let rel: Value = serde_json::from_str(r#"{"relations":[{"type":"artist rename","direction":"backward","artist":{"id":"c74f4726-2671-4011-81b6-f70da905c05a","name":"On a Friday"}},
            {"type":"member of band","direction":"backward","artist":{"id":"e9fcfbbf-1743-4f73-8744-ada8da7394ea","name":"Jonny Greenwood"}},
            {"type":"member of band","direction":"backward","artist":{"id":"e9fcfbbf-1743-4f73-8744-ada8da7394ea","name":"Jonny Greenwood"}}]}"#).unwrap();
        let r = parse_mb_relations(&rel);
        assert_eq!(r.len(), 1, "renames and duplicates dropped");
        assert_eq!(r[0].name, "Jonny Greenwood");
    }

    #[test]
    fn ttl_cache_is_bounded_and_expires() {
        let mut c: TtlCache<u32> = TtlCache::new(3);
        for i in 0..5 {
            c.put(format!("k{i}"), i);
        }
        assert_eq!(c.len(), 3);
        assert!(c.get("k0", Duration::from_secs(60)).is_none());
        assert_eq!(c.get("k4", Duration::from_secs(60)), Some(4));
        assert!(c.get("k4", Duration::ZERO).is_none(), "expired entries are not served");
    }

    #[test]
    fn cancellation_is_scoped_to_the_thread() {
        assert!(!is_cancelled());
        {
            let _g = cancel_when(Arc::new(|| true));
            assert!(is_cancelled());
            assert!(!sleep_cancellable(Duration::from_secs(5)), "returns immediately when cancelled");
            assert_eq!(shared().recording("9e2ad5bc-c6f9-40d2-a36f-3122ee2072a3").unwrap_err(), BrainzError::Cancelled, "no request is sent");
        }
        assert!(!is_cancelled());
    }
}
