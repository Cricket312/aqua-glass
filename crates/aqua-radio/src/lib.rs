//! Discovery Radio (portable: no Windows or UI code).
//!
//! Play one song and Aqua Glass keeps going with recommendations from
//! ListenBrainz and MusicBrainz (free, no account), shaped by Discovery Strength
//! and by what you like, finish and skip. Only playable tracks are queued, after
//! everything you queued yourself; playback is never interrupted.
//!
//! * `discovery` — the recommendation pipeline (identify → gather → rank → resolve).
//! * `taste` — local, private preference learning.
//! * this module — the background worker that keeps the queue filled.

pub mod discovery;
pub mod taste;

pub use aqua_core::history::{ident, track_ident, History};
pub use aqua_core::prefs::{RadioProvider, Strength};
pub use discovery::{Cand, Prefs, Rec, Session};

use aqua_core::model::Track;
use aqua_core::playback::{PlayRecord, PlaybackControl, SpotifyStatus};
use discovery::{Listening, RecCache, ResolveCache, Source, StreamResolver};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};
use taste::{Signal, Taste};

/// Spotify requests one refill may make (keeps far below Spotify's limits).
pub const SPOTIFY_BUDGET: usize = 20;
/// Most explanations kept (one per queued recommendation).
const MAX_REASONS: usize = 300;

#[derive(Clone, Debug, Default)]
pub struct Status {
    pub active: bool,
    pub seed: Option<Track>,
    pub original_seed: Option<Track>,
    /// Sources that produced the last batch ("ListenBrainz track similarity + …").
    pub source: String,
    pub fetching: bool,
    pub message: Option<String>,
    pub error: Option<String>,
    pub generated: usize,
    pub batches: usize,
    /// Why each recommendation was queued (by `Track::key()`), from real data only.
    pub reasons: HashMap<String, String>,
    /// MusicBrainz recording the seed was identified as.
    pub seed_mbid: Option<String>,
    /// Learned artists / tracks (Settings).
    pub learned: (usize, usize),
    /// Seeds with stored recommendations.
    pub cached_seeds: usize,
}

impl Status {
    pub fn reason(&self, t: &Track) -> Option<&str> {
        self.reasons.get(&t.key()).map(|s| s.as_str())
    }
}

#[allow(clippy::large_enum_variant)]
pub enum Msg {
    Start(Track),
    Stop,
    /// Regenerate the upcoming recommendations.
    Refresh,
    /// Explore: re-seed from this track.
    MoreLike(Track),
    Liked(Track),
    /// Tracks the user added to the queue by hand.
    Queued(Vec<Track>),
    /// A recommendation removed from the queue.
    Removed(Track),
    /// "Not interested" on a recommendation (also removed from the queue by the UI).
    Dismissed(Track),
    ResetLearned,
    /// Clear stored recommendations and the service caches.
    ClearCaches,
    Prefs(Prefs),
    Tick { current: Option<Track>, upcoming: usize, queue: std::sync::Arc<Vec<Track>>, last: Option<PlayRecord>, current_is_radio: bool },
    Fetched { run: u64, res: Result<Vec<Rec>, String>, source: String, session: Box<Session>, seed_mbid: Option<String>, retry_in: Option<Duration> },
    Shutdown,
}

pub struct Deps {
    /// The platform's playback controller (desktop: `audio::engine::Engine`).
    pub engine: Arc<dyn PlaybackControl>,
    pub spotify: Arc<aqua_providers::spotify::SpotifyApi>,
    /// Local music the radio may play (desktop: the scanned local-files library).
    pub local_tracks: Arc<dyn Fn() -> Vec<Track> + Send + Sync>,
    pub history: Arc<Mutex<History>>,
    pub wake: Arc<dyn Fn() + Send + Sync>,
    /// Recommendation data (production: `discovery::Live`).
    pub source: Arc<dyn Source>,
}

pub struct Radio {
    tx: mpsc::Sender<Msg>,
    pub status: Arc<Mutex<Status>>,
}

impl Radio {
    pub fn start(deps: Deps, prefs: Prefs) -> Radio {
        let (tx, rx) = mpsc::channel();
        let status = Arc::new(Mutex::new(Status::default()));
        let st = status.clone();
        let tx2 = tx.clone();
        // engine changes drive the worker (no polling); the listener stops when the worker is gone
        let fwd = Arc::new(Mutex::new(Some(tx.clone())));
        let f2 = fwd.clone();
        deps.engine.add_listener(Box::new(move |s| {
            let mut g = f2.lock().unwrap();
            if let Some(t) = g.as_ref() {
                let cur_radio = s.queue_pos.is_some_and(|p| s.is_radio(p));
                let m = Msg::Tick { current: s.current.clone(), upcoming: s.radio_upcoming, queue: s.queue.clone(), last: s.last_played.clone(), current_is_radio: cur_radio };
                if t.send(m).is_err() {
                    *g = None;
                }
            }
        }));
        std::thread::Builder::new().name("discovery-radio".into()).spawn(move || worker(rx, tx2, st, deps, prefs)).expect("radio thread");
        Radio { tx, status }
    }
    pub fn send(&self, m: Msg) {
        let _ = self.tx.send(m);
    }
}

impl Drop for Radio {
    fn drop(&mut self) {
        let _ = self.tx.send(Msg::Shutdown);
    }
}

struct W {
    deps: Deps,
    prefs: Prefs,
    status: Arc<Mutex<Status>>,
    tx: mpsc::Sender<Msg>,
    session: Session,
    /// Current run; bumping it cancels in-flight requests of older runs.
    run: Arc<AtomicU64>,
    retry_at: Option<Instant>,
    stalled: bool,
    last_seq: u64,
    upcoming: usize,
    current: Option<Track>,
    resolve_cache: Arc<Mutex<ResolveCache>>,
    taste: Arc<Mutex<Taste>>,
    rec_cache: Arc<Mutex<RecCache>>,
}

fn apply_ttl(p: &Prefs) {
    aqua_providers::brainz::shared().set_ttl(Duration::from_secs(p.cache_days.max(1) as u64 * 86400));
}

fn worker(rx: mpsc::Receiver<Msg>, tx: mpsc::Sender<Msg>, status: Arc<Mutex<Status>>, deps: Deps, prefs: Prefs) {
    apply_ttl(&prefs);
    let taste = Taste::load();
    let rec_cache = RecCache::load();
    {
        let mut s = status.lock().unwrap();
        s.learned = taste.len();
        s.cached_seeds = rec_cache.len();
    }
    let mut w = W {
        deps,
        prefs,
        status,
        tx,
        session: Session::default(),
        run: Arc::new(AtomicU64::new(0)),
        retry_at: None,
        stalled: false,
        last_seq: 0,
        upcoming: 0,
        current: None,
        resolve_cache: Arc::new(Mutex::new(ResolveCache::default())),
        taste: Arc::new(Mutex::new(taste)),
        rec_cache: Arc::new(Mutex::new(rec_cache)),
    };
    loop {
        // Idle: block until the engine or the UI sends something. With a retry pending
        // (network error, no playable source yet), wake once when it is due instead.
        let m = match w.retry_at {
            Some(t) => match rx.recv_timeout(t.saturating_duration_since(Instant::now())) {
                Ok(m) => m,
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    w.retry_at = None;
                    w.maybe_refill();
                    continue;
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            },
            None => match rx.recv() {
                Ok(m) => m,
                Err(_) => break,
            },
        };
        match m {
            Msg::Shutdown => break,
            Msg::Prefs(p) => {
                apply_ttl(&p);
                w.prefs = p;
            }
            Msg::Start(seed) => w.start(seed),
            Msg::Stop => {
                w.bump_run();
                let (learned, cached) = { (w.taste.lock().unwrap().len(), w.rec_cache.lock().unwrap().len()) };
                *w.status.lock().unwrap() = Status { learned, cached_seeds: cached, ..Default::default() };
                w.deps.engine.clear_radio_upcoming();
                w.save_taste();
            }
            Msg::Refresh => {
                if w.status.lock().unwrap().active {
                    w.regenerate(None);
                }
            }
            Msg::MoreLike(t) => {
                if !w.status.lock().unwrap().active {
                    w.start(t);
                } else {
                    w.regenerate(Some(t));
                }
            }
            Msg::Liked(t) => {
                w.learn(&t, Signal::Liked);
                if !w.prefs.stay_close && w.status.lock().unwrap().active {
                    w.status.lock().unwrap().seed = Some(t);
                }
            }
            Msg::Queued(ts) => {
                for t in ts {
                    w.learn(&t, Signal::Queued);
                }
            }
            Msg::Removed(t) => {
                w.learn(&t, Signal::Removed);
                w.upcoming = w.upcoming.saturating_sub(1);
                w.maybe_refill();
            }
            Msg::Dismissed(t) => {
                w.learn(&t, Signal::Dismissed);
                w.session.seen.insert(track_ident(&t));
                w.upcoming = w.upcoming.saturating_sub(1);
                w.maybe_refill();
            }
            Msg::ResetLearned => {
                let mut t = w.taste.lock().unwrap();
                t.reset();
                w.status.lock().unwrap().learned = t.len();
                drop(t);
                log::info!("discovery radio: learned preferences reset");
                (w.deps.wake)();
            }
            Msg::ClearCaches => {
                w.rec_cache.lock().unwrap().clear();
                w.resolve_cache.lock().unwrap().clear();
                aqua_providers::brainz::shared().clear_cache();
                w.status.lock().unwrap().cached_seeds = 0;
                log::info!("discovery radio: recommendation caches cleared");
                (w.deps.wake)();
            }
            Msg::Tick { current, upcoming, queue, last, current_is_radio } => {
                w.upcoming = upcoming;
                let changed = current.as_ref().map(|t| t.key()) != w.current.as_ref().map(|t| t.key());
                if changed {
                    w.stalled = false;
                }
                w.current = current.clone();
                if w.status.lock().unwrap().active {
                    for t in queue.iter() {
                        w.session.seen.insert(track_ident(t));
                    }
                }
                if let Some(r) = last {
                    if r.seq != w.last_seq {
                        w.last_seq = r.seq;
                        w.learn_from_play(&r);
                    }
                }
                // drift: follow the radio as it plays (the original seed stays the anchor)
                if changed && current_is_radio && !w.prefs.stay_close {
                    if let Some(c) = current {
                        w.status.lock().unwrap().seed = Some(c);
                    }
                }
                w.maybe_refill();
            }
            Msg::Fetched { run, res, source, session, seed_mbid, retry_in } => {
                if run != w.run.load(Ordering::SeqCst) {
                    continue; // stale (stopped / regenerated meanwhile)
                }
                w.session.seen.extend(session.seen);
                w.session.recent_artists = session.recent_artists;
                let mut s = w.status.lock().unwrap();
                s.fetching = false;
                if !source.is_empty() {
                    s.source = source;
                }
                if seed_mbid.is_some() {
                    s.seed_mbid = seed_mbid;
                }
                s.cached_seeds = w.rec_cache.lock().unwrap().len();
                match res {
                    Ok(t) if !t.is_empty() => {
                        s.generated += t.len();
                        s.batches += 1;
                        s.error = None;
                        s.message = None;
                        w.upcoming += t.len();
                        if s.reasons.len() > MAX_REASONS {
                            s.reasons.clear();
                        }
                        for r in &t {
                            if !r.reason.is_empty() {
                                s.reasons.insert(r.track.key(), r.reason.clone());
                            }
                        }
                        log::info!("discovery radio: added {} recommendations ({} upcoming, {} in total) from {}", t.len(), w.upcoming, s.generated, s.source);
                        w.deps.engine.append_radio(t.into_iter().map(|r| r.track).collect());
                        w.retry_at = None;
                    }
                    Ok(_) => {
                        log::info!("discovery radio: no new recommendations from {} ({} upcoming)", s.source, w.upcoming);
                        if s.generated > 0 {
                            s.message = Some("No more new songs for this seed right now — trying again after the next song.".into());
                        } else {
                            s.error = Some("No playable recommendations found for this song with the current settings and sources.".into());
                        }
                        w.stalled = true;
                    }
                    Err(e) => {
                        log::info!("discovery radio: fetch failed: {e}");
                        s.error = Some(e);
                        w.retry_at = Some(Instant::now() + retry_in.unwrap_or(Duration::from_secs(60)));
                    }
                }
                drop(s);
                (w.deps.wake)();
            }
        }
    }
    w.bump_run();
    w.save_taste();
}

impl W {
    fn bump_run(&mut self) -> u64 {
        self.run.fetch_add(1, Ordering::SeqCst) + 1
    }

    fn save_taste(&self) {
        let mut t = self.taste.lock().unwrap();
        if t.dirty > 0 {
            t.save();
        }
    }

    fn learn(&mut self, t: &Track, s: Signal) {
        if !self.prefs.learn {
            return;
        }
        let mut m = self.taste.lock().unwrap();
        if m.apply(t, s, aqua_core::storage::now_unix()) {
            self.status.lock().unwrap().learned = m.len();
            if m.dirty >= 10 {
                m.save();
            }
        }
    }

    fn learn_from_play(&mut self, r: &PlayRecord) {
        if !self.prefs.learn {
            return;
        }
        let from_radio = self.status.lock().unwrap().reasons.contains_key(&r.track.key());
        if r.completed {
            // completed again within 30 days (earlier than this play) = replay
            let now = aqua_core::storage::now_unix();
            let id = track_ident(&r.track);
            let before = now - (r.listened_ms / 1000) as i64 - 60;
            let replay = self.deps.history.lock().unwrap().events.iter().any(|e| e.completed && e.at < before && e.at > now - 30 * 86400 && track_ident(&e.track) == id);
            self.learn(&r.track, if replay { Signal::Replayed } else { Signal::Completed });
        } else if r.skipped {
            self.learn(&r.track, Signal::Skipped { listened_ms: r.listened_ms, duration_ms: r.track.duration_ms, from_radio });
        }
    }

    fn start(&mut self, seed: Track) {
        self.bump_run();
        self.session = Session::default();
        self.session.seen.insert(track_ident(&seed));
        self.stalled = false;
        self.retry_at = None;
        let (learned, cached) = { (self.taste.lock().unwrap().len(), self.rec_cache.lock().unwrap().len()) };
        *self.status.lock().unwrap() = Status { active: true, seed: Some(seed.clone()), original_seed: Some(seed), learned, cached_seeds: cached, ..Default::default() };
        self.upcoming = 0;
        self.fetch(true);
    }

    /// Replace the upcoming recommendations (Regenerate / Explore).
    fn regenerate(&mut self, new_seed: Option<Track>) {
        self.deps.engine.clear_radio_upcoming();
        self.upcoming = 0;
        self.bump_run();
        {
            let mut s = self.status.lock().unwrap();
            if let Some(t) = new_seed {
                s.seed = Some(t.clone());
                s.original_seed = Some(t);
            }
            s.fetching = false;
            s.error = None;
        }
        self.stalled = false;
        self.retry_at = None;
        self.fetch(true);
    }

    fn maybe_refill(&mut self) {
        let (active, fetching, batches) = {
            let s = self.status.lock().unwrap();
            (s.active, s.fetching, s.batches)
        };
        if !active || fetching || self.stalled {
            return;
        }
        if batches > 0 && !self.prefs.endless {
            return;
        }
        if self.retry_at.is_some_and(|t| Instant::now() < t) {
            return;
        }
        if self.upcoming < self.prefs.threshold.max(1) {
            self.fetch(false);
        }
    }

    fn fetch(&mut self, first: bool) {
        let (seed, current) = {
            let mut s = self.status.lock().unwrap();
            s.fetching = true;
            (s.original_seed.clone(), if self.prefs.stay_close { None } else { s.seed.clone() })
        };
        let Some(seed) = seed else { return };
        let want = self.prefs.target.saturating_sub(if first { 0 } else { self.upcoming }).max(1);
        let run = self.run.load(Ordering::SeqCst);
        let run_flag = self.run.clone();
        let prefs = self.prefs.clone();
        let mut session = self.session.clone();
        let tx = self.tx.clone();
        let spotify = self.deps.spotify.clone();
        let local_tracks = self.deps.local_tracks.clone();
        let history = self.deps.history.clone();
        let source = self.deps.source.clone();
        let spotify_playable = self.deps.engine.snapshot().spotify == SpotifyStatus::Ready && spotify.is_signed_in();
        let cache = self.resolve_cache.clone();
        let taste = self.taste.clone();
        let rec_cache = self.rec_cache.clone();
        std::thread::Builder::new()
            .name("discovery-fetch".into())
            .spawn(move || {
                let _bg = aqua_providers::ratelimit::background();
                let cancelled = run_flag.clone();
                let _cancel = aqua_providers::brainz::cancel_when(Arc::new(move || cancelled.load(Ordering::SeqCst) != run));
                let now = aqua_core::storage::now_unix();
                let local: Vec<Track> = local_tracks();
                if !spotify_playable && local.is_empty() {
                    // Checked before any request: nothing could be queued anyway. Retried soon,
                    // since the local library may still be scanning (e.g. right after launch).
                    let _ = tx.send(Msg::Fetched { run, res: Err("No playable source yet: sign in to Spotify (Premium) or add local music.".into()), source: String::new(), session: Box::new(session), seed_mbid: None, retry_in: Some(Duration::from_secs(3)) });
                    return;
                }
                let listening = Listening::from_history(&history.lock().unwrap(), now);
                let lastfm = prefs.lastfm_active().then(|| aqua_providers::lastfm::LastFm::new(&prefs.lastfm_key));
                let ctx = discovery::Ctx { seed: &seed, current: current.as_ref(), prefs: &prefs, session: &session, listening: &listening, local: &local, now };
                let g = {
                    let rc = rec_cache.lock().unwrap().clone();
                    discovery::gather(&*source, lastfm.as_ref().map(|l| l as &dyn discovery::LastFmLike), &ctx, &rc)
                };
                let g = match g {
                    Ok(g) => g,
                    Err(_) => return, // cancelled: a newer run took over
                };
                let mut rng = rand::rng();
                let ranked = {
                    let t = taste.lock().unwrap();
                    discovery::rank(&g, &ctx, if prefs.learn { Some(&*t) } else { None }, &mut rng)
                };
                let label = g.label();
                let seed_mbid = g.seed_rec.as_ref().map(|r| r.mbid.clone());
                let mut resolver = StreamResolver::new(seed.clone(), prefs.strength, &local, Some(spotify.clone()), prefs.provider, spotify_playable, cache, SPOTIFY_BUDGET.max(want + 4));
                if spotify_playable {
                    let mbids: Vec<String> = ranked.iter().filter(|c| !c.mbid.is_empty() && c.track.is_none()).take(want * 3).map(|c| c.mbid.clone()).collect();
                    if !mbids.is_empty() {
                        if let Ok(m) = source.spotify_ids(&mbids) {
                            resolver.spotify_ids = m;
                        }
                    }
                }
                if aqua_providers::brainz::is_cancelled() {
                    return;
                }
                let fallback_only = !g.cands.iter().any(|c| !matches!(c.origin, discovery::Origin::Library | discovery::Origin::History));
                let batch = discovery::build_batch(&ranked, want, &resolver, &mut session, &prefs, &listening, fallback_only, want * 6);
                if g.network_ok {
                    let items = discovery::to_cache(&ranked);
                    if !items.is_empty() {
                        let mut rc = rec_cache.lock().unwrap();
                        rc.put(track_ident(&seed), now, items);
                        rc.save();
                    }
                }
                let res = if batch.is_empty() && ranked.is_empty() && !g.errors.is_empty() {
                    Err(format!("Recommendation services unavailable ({}) and nothing cached or local to fall back on.", g.errors.join("; ")))
                } else {
                    Ok(batch)
                };
                let retry_in = g.errors.iter().find_map(|e| e.split("retry in ").nth(1).and_then(|x| x.trim_end_matches(" s").parse::<u64>().ok())).map(Duration::from_secs);
                let source_label = if g.errors.is_empty() { label } else { format!("{label} (some requests failed: {})", g.errors.join("; ")) };
                let _ = tx.send(Msg::Fetched { run, res, source: source_label, session: Box::new(session), seed_mbid, retry_in });
                // Free this thread's buffers (responses, candidates, the library snapshot) and
                // hand them back to the OS, so a finished fetch leaves no retained heap behind.
                drop(resolver);
                drop(ranked);
                drop(g);
                drop(listening);
                drop(local);
                aqua_core::platform::release_free_memory();
            })
            .ok();
    }
}

// ---------------------------------------------------------------------------
// Live self-test against the real services (Settings button and `--radio-selftest`)

#[derive(Debug, Clone)]
pub struct SelfTest {
    pub report: String,
    pub passed: usize,
    pub failed: usize,
}

impl SelfTest {
    pub fn ok(&self) -> bool {
        self.failed == 0 && self.passed > 0
    }
}

/// Query ListenBrainz / MusicBrainz for real, run the pipeline at five Discovery
/// Strength settings and check the response shapes and the strength behaviour.
/// No Spotify calls; `local` (optional) shows what is playable from the library.
pub fn self_test(src: &dyn Source, artist: &str, title: &str, local: &[Track]) -> SelfTest {
    use std::collections::HashSet;
    use std::fmt::Write;
    let mut r = String::new();
    let (mut passed, mut failed) = (0usize, 0usize);
    let mut check = |r: &mut String, ok: bool, what: &str| {
        let _ = writeln!(r, "  [{}] {what}", if ok { "PASS" } else { "FAIL" });
        if ok {
            passed += 1;
        } else {
            failed += 1;
        }
    };
    let _ = writeln!(r, "Aqua Glass {} — Discovery Radio live self-test", env!("CARGO_PKG_VERSION"));
    let _ = writeln!(r, "User-Agent: {}", aqua_providers::brainz::user_agent());
    let _ = writeln!(r, "Seed: {artist} — {title}\n");
    let seed = Track { title: title.into(), artists: vec![artist.into()], ..Default::default() };

    let _ = writeln!(r, "1. Seed identification (ListenBrainz search → MusicBrainz lookup)");
    let t0 = Instant::now();
    let rec = discovery::identify(src, &seed);
    let _ = writeln!(r, "  {:?} in {} ms", rec.as_ref().map(|o| o.as_ref().map(|x| format!("{} — {} [{}] artists {:?}", x.artist, x.title, x.mbid, x.artist_mbids))), t0.elapsed().as_millis());
    let rec = match rec {
        Ok(Some(x)) => x,
        Ok(None) => {
            check(&mut r, false, "seed found in MusicBrainz");
            return SelfTest { report: r, passed, failed };
        }
        Err(e) => {
            let _ = writeln!(r, "  services unreachable: {e}");
            check(&mut r, false, "ListenBrainz / MusicBrainz reachable");
            return SelfTest { report: r, passed, failed };
        }
    };
    check(&mut r, true, "seed found in MusicBrainz");
    check(&mut r, !rec.artist_mbids.is_empty(), "seed has artist MBIDs");

    let _ = writeln!(r, "\n2. Raw data");
    let sim = src.similar_recordings(std::slice::from_ref(&rec.mbid)).unwrap_or_default();
    let _ = writeln!(r, "  similar recordings: {}", sim.len());
    check(&mut r, !sim.is_empty(), "ListenBrainz returned similar recordings");
    check(&mut r, sim.iter().all(|s| s.reference == rec.mbid && s.score > 0.0), "similar recordings reference the seed with positive scores");
    if let Some(a) = rec.artist_mbids.first() {
        let sa = src.similar_artists(a).unwrap_or_default();
        let _ = writeln!(r, "  similar artists: {} (first: {})", sa.len(), sa.iter().take(5).map(|x| x.name.as_str()).collect::<Vec<_>>().join(", "));
        check(&mut r, !sa.is_empty(), "ListenBrainz returned similar artists");
    }
    let tags = src.tags(std::slice::from_ref(&rec.mbid)).unwrap_or_default();
    let _ = writeln!(r, "  seed tags: {}", tags.get(&rec.mbid).map(|v| v.iter().take(6).map(|x| format!("{} {:.2}", x.0, x.1)).collect::<Vec<_>>().join(", ")).unwrap_or_default());
    let pop = src.popularity(std::slice::from_ref(&rec.mbid)).unwrap_or_default();
    let _ = writeln!(r, "  seed listeners: {:?}", pop.get(&rec.mbid).cloned().flatten());
    let sp = src.spotify_ids(std::slice::from_ref(&rec.mbid)).unwrap_or_default();
    // informational: without a mapping the resolver uses strict Spotify search instead
    let _ = writeln!(r, "  Spotify ids for the seed (ListenBrainz mapping): {}", sp.get(&rec.mbid).filter(|v| !v.is_empty()).map(|v| v.join(", ")).unwrap_or_else(|| "none mapped — Spotify search is used instead".into()));

    let _ = writeln!(r, "\n3. Discovery Strength (ranking only, empty history)");
    let mut sets: Vec<(u8, HashSet<String>, Vec<u64>)> = Vec::new();
    let mut rng = rand::rng();
    let listening = Listening::default();
    let session = Session::default();
    for pct in [0u8, 25, 50, 75, 100] {
        let prefs = Prefs { strength: pct, ..Prefs::default() };
        let ctx = discovery::Ctx { seed: &seed, current: None, prefs: &prefs, session: &session, listening: &listening, local, now: aqua_core::storage::now_unix() };
        let t = Instant::now();
        match discovery::gather(src, None, &ctx, &RecCache::default()) {
            Ok(g) => {
                let ranked = discovery::rank(&g, &ctx, None, &mut rng);
                let top: Vec<&Cand> = ranked.iter().take(15).collect();
                let artists: HashSet<String> = top.iter().map(|c| aqua_core::matching::normalize(&c.artist)).collect();
                let users: Vec<u64> = top.iter().filter_map(|c| c.users).collect();
                let _ = writeln!(r, "  {pct:>3}%  {} candidates from {} · top 15 from {} artists · {} ms", g.cands.len(), g.label(), artists.len(), t.elapsed().as_millis());
                for c in &top {
                    let _ = writeln!(r, "      {:.2}  {} — {}{}", c.score, c.artist, if c.title.is_empty() { "(artist)" } else { &c.title }, c.users.map(|u| format!("  ({u} listeners)")).unwrap_or_default());
                    let _ = writeln!(r, "            why: {}", c.reason());
                }
                check(&mut r, top.len() >= 10, &format!("{pct}%: at least 10 recommendations"));
                check(&mut r, top.iter().all(|c| c.key() != track_ident(&seed)), &format!("{pct}%: seed not recommended"));
                check(&mut r, top.iter().all(|c| !c.reason().is_empty()), &format!("{pct}%: every recommendation has a data-backed reason"));
                check(&mut r, top.iter().all(|c| c.title.is_empty() || !discovery::unwanted_version(&c.title, &c.release, &seed)), &format!("{pct}%: no live/remix/cover versions"));
                sets.push((pct, artists, users));
            }
            Err(e) => {
                let _ = writeln!(r, "  {pct:>3}%  error: {e}");
                check(&mut r, false, &format!("{pct}%: gather succeeded"));
            }
        }
    }
    let _ = writeln!(r, "\n4. Strength behaviour");
    let get = |p: u8| sets.iter().find(|x| x.0 == p).cloned();
    if let (Some(lo), Some(hi)) = (get(0), get(100)) {
        let j = lo.1.intersection(&hi.1).count() as f32 / lo.1.union(&hi.1).count().max(1) as f32;
        let med = |v: &Vec<u64>| {
            let mut v = v.clone();
            v.sort();
            v.get(v.len() / 2).copied()
        };
        let _ = writeln!(r, "  artist overlap 0% ↔ 100%: {j:.2}; median listeners 0%: {:?}, 100%: {:?}", med(&lo.2), med(&hi.2));
        check(&mut r, j < 0.5, "0% and 100% recommend mostly different artists");
        if let (Some(a), Some(b)) = (med(&lo.2), med(&hi.2)) {
            check(&mut r, b <= a, "100% leans to less-listened recordings than 0%");
        }
    }
    let _ = writeln!(r, "\nResult: {passed} passed, {failed} failed");
    SelfTest { report: r, passed, failed }
}

#[cfg(test)]
mod tests;
