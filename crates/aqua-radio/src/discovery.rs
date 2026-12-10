//! Discovery Radio recommendation pipeline (pure logic; all I/O behind traits so
//! it can be tested with fakes).
//!
//! 1. **Identify** the seed: Spotify ISRC → MusicBrainz recording; otherwise a
//!    ListenBrainz metadata search filtered by artist, title, version and duration.
//! 2. **Gather** candidates, in this order of preference:
//!    ListenBrainz track similarity (plus second-hop similarity at higher Discovery
//!    Strength) → ListenBrainz artist similarity → MusicBrainz artist relationships
//!    → cached recommendations for this seed → your library and listening history.
//!    Last.fm adds track/artist similarity when a key is configured (optional).
//! 3. **Enrich** with real tags (genre overlap with the seed) and real listener
//!    counts (popularity); missing data stays missing — it is never invented.
//! 4. **Rank** with weighted, normalised scores: source similarity, consensus
//!    between sources, Discovery Strength, popularity, familiarity, genre anchor,
//!    learned preferences (`taste`), unheard/recent rules and artist spacing.
//! 5. **Resolve** to something playable (local file, or Spotify via the
//!    ListenBrainz MBID→Spotify mapping, then strict search matching).

use crate::taste::Taste;
use aqua_core::history::{ident, track_ident, History};
use aqua_core::matching::{self, normalize, split_qualifiers, version_tags};
use aqua_core::model::Track;
use aqua_core::prefs::RadioProvider;
use aqua_providers::brainz::{self, BrainzError, Recording, RelatedArtist, SimilarArtist, SimilarRecording};
use aqua_providers::lastfm::Similar;
use rand::Rng;
use serde::{Deserialize, Serialize};
use std::cell::Cell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, Mutex};

pub type R<T> = Result<T, BrainzError>;

/// Where recommendation data comes from (ListenBrainz / MusicBrainz in production).
pub trait Source: Send + Sync {
    fn isrc_lookup(&self, isrc: &str) -> R<Vec<Recording>>;
    fn recording_search(&self, artist: &str, title: &str) -> R<Vec<Recording>>;
    fn recording(&self, mbid: &str) -> R<Option<Recording>>;
    fn similar_recordings(&self, mbids: &[String]) -> R<Vec<SimilarRecording>>;
    fn similar_artists(&self, artist_mbid: &str) -> R<Vec<SimilarArtist>>;
    fn related_artists(&self, artist_mbid: &str) -> R<Vec<RelatedArtist>>;
    fn tags(&self, mbids: &[String]) -> R<HashMap<String, Vec<(String, f32)>>>;
    fn popularity(&self, mbids: &[String]) -> R<HashMap<String, Option<u64>>>;
    fn spotify_ids(&self, mbids: &[String]) -> R<HashMap<String, Vec<String>>>;
}

/// The live services through the shared, cached, rate-limited client.
pub struct Live;
impl Source for Live {
    fn isrc_lookup(&self, isrc: &str) -> R<Vec<Recording>> {
        brainz::shared().isrc_lookup(isrc)
    }
    fn recording_search(&self, a: &str, t: &str) -> R<Vec<Recording>> {
        brainz::shared().recording_search(a, t)
    }
    fn recording(&self, m: &str) -> R<Option<Recording>> {
        brainz::shared().recording(m)
    }
    fn similar_recordings(&self, m: &[String]) -> R<Vec<SimilarRecording>> {
        brainz::shared().similar_recordings(m)
    }
    fn similar_artists(&self, m: &str) -> R<Vec<SimilarArtist>> {
        brainz::shared().similar_artists(m)
    }
    fn related_artists(&self, m: &str) -> R<Vec<RelatedArtist>> {
        brainz::shared().related_artists(m)
    }
    fn tags(&self, m: &[String]) -> R<HashMap<String, Vec<(String, f32)>>> {
        brainz::shared().tags(m)
    }
    fn popularity(&self, m: &[String]) -> R<HashMap<String, Option<u64>>> {
        brainz::shared().popularity(m)
    }
    fn spotify_ids(&self, m: &[String]) -> R<HashMap<String, Vec<String>>> {
        brainz::shared().spotify_ids(m)
    }
}

/// Optional Last.fm similarity (only used with a configured API key).
pub trait LastFmLike {
    fn similar_tracks(&self, artist: &str, title: &str, limit: u32) -> anyhow::Result<Vec<Similar>>;
    fn similar_artists(&self, artist: &str, limit: u32) -> anyhow::Result<Vec<(String, f32)>>;
}
impl LastFmLike for aqua_providers::lastfm::LastFm {
    fn similar_tracks(&self, a: &str, t: &str, l: u32) -> anyhow::Result<Vec<Similar>> {
        aqua_providers::lastfm::LastFm::similar_tracks(self, a, t, l)
    }
    fn similar_artists(&self, a: &str, l: u32) -> anyhow::Result<Vec<(String, f32)>> {
        aqua_providers::lastfm::LastFm::similar_artists(self, a, l)
    }
}

// ---------------------------------------------------------------------------
// Settings used by the pipeline

#[derive(Clone, Debug, PartialEq)]
pub struct Prefs {
    /// Discovery Strength 0–100.
    pub strength: u8,
    pub target: usize,
    pub threshold: usize,
    pub provider: RadioProvider,
    pub endless: bool,
    pub prefer_unheard: bool,
    pub avoid_recent: bool,
    pub avoid_duplicates: bool,
    pub allow_repeat_artists: bool,
    pub learn: bool,
    pub stay_close: bool,
    pub lesser_known: bool,
    pub keep_genre: bool,
    pub use_lastfm: bool,
    pub cache_days: u32,
    /// Optional Last.fm key (from the secret store; never persisted with these prefs).
    pub lastfm_key: String,
}

impl Default for Prefs {
    fn default() -> Self {
        Prefs::from_user(&aqua_core::prefs::RadioPrefs::default(), "")
    }
}

impl Prefs {
    pub fn from_user(p: &aqua_core::prefs::RadioPrefs, lastfm_key: &str) -> Prefs {
        Prefs {
            strength: p.strength_pct(),
            target: p.target.clamp(1, 100),
            threshold: p.threshold,
            provider: p.provider,
            endless: p.endless,
            prefer_unheard: p.prefer_unheard,
            avoid_recent: p.avoid_recent,
            avoid_duplicates: p.avoid_duplicates,
            allow_repeat_artists: p.allow_repeat_artists,
            learn: p.learn,
            stay_close: p.stay_close,
            lesser_known: p.lesser_known,
            keep_genre: p.keep_genre,
            use_lastfm: p.use_lastfm,
            cache_days: p.cache_days.clamp(1, 90),
            lastfm_key: lastfm_key.to_string(),
        }
    }
    fn s(&self) -> f32 {
        self.strength.min(100) as f32 / 100.0
    }
    pub fn lastfm_active(&self) -> bool {
        self.use_lastfm && !self.lastfm_key.trim().is_empty()
    }
}

// ---------------------------------------------------------------------------
// Candidates

#[derive(Clone, Debug, PartialEq)]
pub enum Origin {
    /// ListenBrainz similar recording (`via`: found through another similar song).
    Track { via: Option<String> },
    /// ListenBrainz similar artist (1-based rank in the list).
    Artist { rank: usize },
    /// MusicBrainz artist relationship.
    Relation { kind: String, forward: bool },
    LastFmTrack,
    LastFmArtist,
    /// Stored recommendation for this seed (services unreachable).
    Cached,
    Library,
    History,
}

impl Origin {
    fn network(&self) -> bool {
        !matches!(self, Origin::Cached | Origin::Library | Origin::History)
    }
}

#[derive(Clone, Debug)]
pub struct Cand {
    pub artist: String,
    /// Empty for artist-level candidates (a track is picked when resolving).
    pub title: String,
    pub mbid: String,
    pub artist_mbid: String,
    pub release: String,
    pub origin: Origin,
    /// 0..1, normalised within its source list.
    pub sim: f32,
    /// How many sources suggested it.
    pub hits: u8,
    /// Distinct ListenBrainz listeners (None = unknown).
    pub users: Option<u64>,
    pub tags: Vec<(String, f32)>,
    pub score: f32,
    pub reasons: Vec<String>,
    pub track: Option<Track>,
}

impl Cand {
    fn new(artist: &str, title: &str, origin: Origin, sim: f32) -> Cand {
        Cand { artist: artist.to_string(), title: title.to_string(), mbid: String::new(), artist_mbid: String::new(), release: String::new(), origin, sim: sim.clamp(0.0, 1.0), hits: 1, users: None, tags: Vec::new(), score: 0.0, reasons: Vec::new(), track: None }
    }
    pub fn key(&self) -> String {
        if self.title.is_empty() {
            format!("artist:{}", normalize(&self.artist))
        } else {
            ident(&self.artist, &self.title)
        }
    }
    pub fn reason(&self) -> String {
        self.reasons.join(" · ")
    }
}

/// Main artist of a credit ("A feat. B" → "A"; "A & B" stays whole: it may be a duo's name).
pub fn main_artist(credit: &str) -> String {
    let lc = credit.to_lowercase();
    let mut end = credit.len();
    for sep in [" feat. ", " feat ", " ft. ", " featuring ", " with "] {
        if let Some(i) = lc.find(sep) {
            end = end.min(i);
        }
    }
    credit[..end].trim().to_string()
}

pub fn primary_artist(t: &Track) -> String {
    t.artists.first().cloned().unwrap_or_default()
}

fn same_artist(a: &str, b: &str) -> bool {
    let (x, y) = (normalize(&main_artist(a)), normalize(&main_artist(b)));
    !x.is_empty() && x == y
}

/// Versions never recommended unless the seed is one too.
const UNWANTED: &[&str] = &["live", "remix", "cover", "karaoke", "instrumental", "demo", "speed", "acoustic", "orchestral", "piano"];

pub fn unwanted_version(title: &str, album: &str, seed: &Track) -> bool {
    let seed_tags = version_tags(&seed.title, &seed.album);
    let lc = format!("{} {}", title.to_lowercase(), album.to_lowercase());
    // "(Taylor's Version)"-style re-recordings are fine; tribute/karaoke albums aren't
    if ["karaoke", "tribute to", "in the style of", "made famous by", "8-bit", "lullaby"].iter().any(|w| lc.contains(w)) && !seed_tags.contains("karaoke") {
        return true;
    }
    version_tags(title, album).iter().any(|t| UNWANTED.contains(t) && !seed_tags.contains(t))
}

// ---------------------------------------------------------------------------
// Listening history snapshot

#[derive(Default)]
pub struct Listening {
    pub heard: HashSet<String>,
    /// Played in the last 7 days.
    pub recent: HashSet<String>,
    /// Completed plays per artist (normalised name).
    pub artist_plays: HashMap<String, u32>,
    /// Distinct completed tracks, newest first (≤ 200).
    pub tracks: Vec<Track>,
}

impl Listening {
    pub fn from_history(h: &History, now: i64) -> Listening {
        let week = now - 7 * 86400;
        let mut l = Listening::default();
        let mut seen = HashSet::new();
        for e in h.events.iter().rev() {
            let id = track_ident(&e.track);
            if e.at >= week {
                l.recent.insert(id.clone());
            }
            l.heard.insert(id.clone());
            if e.completed {
                if let Some(a) = e.track.artists.first() {
                    *l.artist_plays.entry(normalize(a)).or_default() += 1;
                }
                if l.tracks.len() < 200 && seen.insert(id) {
                    l.tracks.push(e.track.clone());
                }
            }
        }
        l
    }
    fn plays(&self, artist: &str) -> u32 {
        self.artist_plays.get(&normalize(artist)).copied().unwrap_or(0)
    }
}

/// Per radio-session state.
#[derive(Clone, Debug, Default)]
pub struct Session {
    /// Track identities already queued/played this session.
    pub seen: HashSet<String>,
    /// Artists of the last recommendations (spacing).
    pub recent_artists: VecDeque<String>,
}

// ---------------------------------------------------------------------------
// Stored recommendations (fallback when the services are unreachable)

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct CachedRec {
    pub artist: String,
    pub title: String,
    #[serde(default)]
    pub mbid: String,
    pub score: f32,
    pub reason: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct RecCache {
    pub seeds: HashMap<String, (i64, Vec<CachedRec>)>,
}

pub const REC_CACHE_SEEDS: usize = 40;
pub const REC_CACHE_ITEMS: usize = 40;

impl RecCache {
    fn path() -> std::path::PathBuf {
        aqua_core::storage::data_dir().join("discovery-cache.json")
    }
    pub fn load() -> RecCache {
        std::fs::read(Self::path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }
    pub fn save(&self) {
        if let Ok(b) = serde_json::to_vec(self) {
            let _ = aqua_core::storage::atomic_write(&Self::path(), &b);
        }
    }
    pub fn clear(&mut self) {
        self.seeds.clear();
        let _ = std::fs::remove_file(Self::path());
    }
    pub fn get(&self, seed: &str, now: i64, max_age_days: u32) -> Option<&Vec<CachedRec>> {
        self.seeds.get(seed).filter(|(at, _)| now - at <= max_age_days as i64 * 86400).map(|(_, v)| v)
    }
    pub fn put(&mut self, seed: String, now: i64, items: Vec<CachedRec>) {
        self.seeds.insert(seed, (now, items.into_iter().take(REC_CACHE_ITEMS).collect()));
        while self.seeds.len() > REC_CACHE_SEEDS {
            let oldest = self.seeds.iter().min_by_key(|(_, (at, _))| *at).map(|(k, _)| k.clone());
            match oldest {
                Some(k) => self.seeds.remove(&k),
                None => break,
            };
        }
    }
    pub fn len(&self) -> usize {
        self.seeds.len()
    }
    pub fn is_empty(&self) -> bool {
        self.seeds.is_empty()
    }
}

// ---------------------------------------------------------------------------
// 1. Seed identification

fn title_core(t: &str) -> String {
    split_qualifiers(t).0
}

fn durations_agree(a: Option<u64>, b: u64) -> bool {
    match a {
        Some(a) if a > 0 && b > 0 => (a as i64 - b as i64).unsigned_abs() <= 15_000.max(b / 10),
        _ => true, // unknown on either side: can't tell, don't reject
    }
}

/// The MusicBrainz recording for a track (None: not in MusicBrainz / no confident match).
pub fn identify(src: &dyn Source, t: &Track) -> R<Option<Recording>> {
    let artist = primary_artist(t);
    let core = title_core(&t.title);
    if artist.is_empty() || core.is_empty() {
        return Ok(None);
    }
    let seed_versions = version_tags(&t.title, &t.album);
    // Popular songs exist as several MusicBrainz recordings (single, album, radio
    // edit); ListenBrainz' similarity data lives on the one people actually play.
    let by_listeners = |v: &mut Vec<Recording>| -> R<()> {
        if v.len() > 1 {
            match src.popularity(&v.iter().map(|r| r.mbid.clone()).collect::<Vec<_>>()) {
                Ok(p) => v.sort_by_key(|r| std::cmp::Reverse(p.get(&r.mbid).copied().flatten().unwrap_or(0))),
                Err(BrainzError::Cancelled) => return Err(BrainzError::Cancelled),
                Err(_) => {} // keep the service's order
            }
        }
        Ok(())
    };
    if !t.isrc.trim().is_empty() {
        let recs = src.isrc_lookup(&t.isrc)?;
        let mut good: Vec<Recording> = recs.iter().filter(|r| title_core(&r.title) == core && (r.artist.is_empty() || same_artist(&r.artist, &artist) || t.artists.iter().any(|a| same_artist(&r.artist, a)))).cloned().collect();
        if good.is_empty() && recs.len() == 1 {
            good = recs;
        }
        by_listeners(&mut good)?;
        if let Some(r) = good.into_iter().next() {
            return Ok(Some(r));
        }
    }
    let found = src.recording_search(&artist, &core)?;
    let mut matches: Vec<Recording> = found.into_iter().filter(|r| same_artist(&r.artist, &artist) && title_core(&r.title) == core && version_tags(&r.title, &r.release) == seed_versions).take(6).collect();
    by_listeners(&mut matches)?;
    // at most two MusicBrainz lookups per seed
    for r in matches.iter().take(2) {
        if let Some(mut full) = src.recording(&r.mbid)? {
            if durations_agree(full.length_ms, t.duration_ms) {
                if full.release.is_empty() {
                    full.release = r.release.clone();
                }
                return Ok(Some(full));
            }
        }
    }
    Ok(None)
}

// ---------------------------------------------------------------------------
// 2./3. Gathering

pub struct Ctx<'a> {
    /// The song the radio was started from (always the anchor).
    pub seed: &'a Track,
    /// Where the radio has drifted to (None with "Stay Close to Original").
    pub current: Option<&'a Track>,
    pub prefs: &'a Prefs,
    pub session: &'a Session,
    pub listening: &'a Listening,
    pub local: &'a [Track],
    pub now: i64,
}

#[derive(Default)]
pub struct Gathered {
    pub cands: Vec<Cand>,
    pub seed_rec: Option<Recording>,
    pub seed_tags: Vec<(String, f32)>,
    /// Which sources contributed, in order (for the status line).
    pub used: Vec<&'static str>,
    /// Problems worth showing ("ListenBrainz: timed out").
    pub errors: Vec<String>,
    /// At least one similarity service answered.
    pub network_ok: bool,
}

impl Gathered {
    pub fn label(&self) -> String {
        if self.used.is_empty() {
            return "No recommendation source available".into();
        }
        self.used.join(" + ")
    }
    fn used(&mut self, s: &'static str) {
        if !self.used.contains(&s) {
            self.used.push(s);
        }
    }
}

fn merge(into: &mut Vec<Cand>, idx: &mut HashMap<String, usize>, c: Cand) {
    let k = if !c.mbid.is_empty() { c.mbid.clone() } else { c.key() };
    let k2 = c.key();
    if let Some(&i) = idx.get(&k).or_else(|| idx.get(&k2)) {
        let e = &mut into[i];
        if e.origin != c.origin {
            e.hits = e.hits.saturating_add(1);
        }
        e.sim = e.sim.max(c.sim);
        if e.mbid.is_empty() {
            e.mbid = c.mbid;
        }
        return;
    }
    idx.insert(k, into.len());
    idx.insert(k2, into.len());
    into.push(c);
}

fn note_err(g: &mut Gathered, svc: &str, e: &BrainzError) -> Result<(), BrainzError> {
    if *e == BrainzError::Cancelled {
        return Err(BrainzError::Cancelled);
    }
    let m = format!("{svc}: {e}");
    if !g.errors.contains(&m) {
        g.errors.push(m);
    }
    Ok(())
}

/// Collect candidates through the fallback hierarchy. Err only when cancelled.
pub fn gather(src: &dyn Source, lastfm: Option<&dyn LastFmLike>, ctx: &Ctx, cache: &RecCache) -> R<Gathered> {
    let s = ctx.prefs.s();
    let mut g = Gathered::default();
    let mut idx: HashMap<String, usize> = HashMap::new();
    let mut cands: Vec<Cand> = Vec::new();
    let seed_artist = primary_artist(ctx.seed);

    // 1. identify
    let seed_rec = match identify(src, ctx.seed) {
        Ok(r) => {
            g.network_ok = true;
            r
        }
        Err(e) => {
            note_err(&mut g, "ListenBrainz/MusicBrainz", &e)?;
            None
        }
    };
    let cur_rec = match ctx.current.filter(|c| track_ident(c) != track_ident(ctx.seed)) {
        Some(c) if seed_rec.is_some() => identify(src, c).or_else(|e| note_err(&mut g, "ListenBrainz", &e).map(|_| None))?,
        _ => None,
    };

    // 2a. track similarity (seed anchors at full weight, the drifted seed at 0.6)
    let mut refs: Vec<(String, f32)> = Vec::new();
    if let Some(r) = &seed_rec {
        refs.push((r.mbid.clone(), 1.0));
    }
    if let Some(r) = &cur_rec {
        refs.push((r.mbid.clone(), 0.6));
    }
    if !refs.is_empty() {
        match src.similar_recordings(&refs.iter().map(|r| r.0.clone()).collect::<Vec<_>>()) {
            Ok(list) => {
                g.network_ok = true;
                for (rf, w) in &refs {
                    let mine: Vec<&SimilarRecording> = list.iter().filter(|x| &x.reference == rf).collect();
                    let max = mine.iter().map(|x| x.score).fold(0.0f64, f64::max).max(1e-9);
                    for x in mine {
                        let mut c = Cand::new(&x.artist, &x.title, Origin::Track { via: None }, ((x.score / max) as f32).sqrt() * w);
                        c.mbid = x.mbid.clone();
                        c.release = x.release.clone();
                        merge(&mut cands, &mut idx, c);
                    }
                }
                if !cands.is_empty() {
                    g.used("ListenBrainz track similarity");
                }
            }
            Err(e) => note_err(&mut g, "ListenBrainz", &e)?,
        }
    }

    // 2b. second hop: songs similar to the closest matches (wider but connected)
    let hops = if s < 0.45 { 0 } else { (1 + ((s - 0.45) * 6.0) as usize).min(4) };
    if hops > 0 && !cands.is_empty() {
        let mut parents: Vec<&Cand> = Vec::new();
        for c in cands.iter().filter(|c| !same_artist(&c.artist, &seed_artist)) {
            if parents.len() >= hops {
                break;
            }
            if !parents.iter().any(|p| same_artist(&p.artist, &c.artist)) {
                parents.push(c);
            }
        }
        let pm: Vec<(String, String, f32)> = parents.iter().map(|p| (p.mbid.clone(), format!("“{}” by {}", p.title, p.artist), p.sim)).collect();
        if !pm.is_empty() {
            match src.similar_recordings(&pm.iter().map(|p| p.0.clone()).collect::<Vec<_>>()) {
                Ok(list) => {
                    for (m, label, psim) in &pm {
                        let mine: Vec<&SimilarRecording> = list.iter().filter(|x| &x.reference == m).collect();
                        let max = mine.iter().map(|x| x.score).fold(0.0f64, f64::max).max(1e-9);
                        for x in mine {
                            let mut c = Cand::new(&x.artist, &x.title, Origin::Track { via: Some(label.clone()) }, ((x.score / max) as f32).sqrt() * 0.8 * psim.max(0.5));
                            c.mbid = x.mbid.clone();
                            c.release = x.release.clone();
                            merge(&mut cands, &mut idx, c);
                        }
                    }
                }
                Err(e) => note_err(&mut g, "ListenBrainz", &e)?,
            }
        }
    }

    // 2c. artist similarity: the window moves further out with Discovery Strength
    let artist_mbid = seed_rec.as_ref().and_then(|r| r.artist_mbids.first().cloned()).unwrap_or_default();
    if !artist_mbid.is_empty() && (s > 0.1 || cands.len() < 20) {
        match src.similar_artists(&artist_mbid) {
            Ok(list) => {
                g.network_ok = true;
                let start = (s * s * 12.0).round() as usize;
                let len = 6 + (s * 14.0).round() as usize;
                let max = list.iter().map(|a| a.score).fold(0.0f64, f64::max).max(1e-9);
                let mut n = 0;
                for (i, a) in list.iter().enumerate().skip(start.min(list.len().saturating_sub(len))).take(len) {
                    if same_artist(&a.name, &seed_artist) {
                        continue;
                    }
                    let mut c = Cand::new(&a.name, "", Origin::Artist { rank: i + 1 }, ((a.score / max) as f32).sqrt());
                    c.artist_mbid = a.mbid.clone();
                    merge(&mut cands, &mut idx, c);
                    n += 1;
                }
                if n > 0 {
                    g.used("ListenBrainz artist similarity");
                }
            }
            Err(e) => note_err(&mut g, "ListenBrainz", &e)?,
        }
    }

    // 2d. optional Last.fm
    if let Some(lf) = lastfm {
        let mut any = false;
        match lf.similar_tracks(&seed_artist, &ctx.seed.title, 60) {
            Ok(v) => {
                for x in v {
                    merge(&mut cands, &mut idx, Cand::new(&x.artist, &x.title, Origin::LastFmTrack, x.score));
                    any = true;
                }
            }
            Err(e) => g.errors.push(format!("Last.fm: {e}")),
        }
        if s > 0.1 {
            if let Ok(v) = lf.similar_artists(&seed_artist, 40) {
                let start = (s * s * 12.0).round() as usize;
                for (name, m) in v.into_iter().skip(start).take(6 + (s * 14.0).round() as usize) {
                    merge(&mut cands, &mut idx, Cand::new(&name, "", Origin::LastFmArtist, m));
                    any = true;
                }
            }
        }
        if any {
            g.used("Last.fm");
        }
    }

    // 2e. MusicBrainz relationships when there's no similarity data at all
    if cands.is_empty() && !artist_mbid.is_empty() {
        match src.related_artists(&artist_mbid) {
            Ok(list) => {
                for r in list.into_iter().take(20) {
                    let mut c = Cand::new(&r.name, "", Origin::Relation { kind: r.relation.clone(), forward: r.forward }, 0.6);
                    c.artist_mbid = r.mbid;
                    merge(&mut cands, &mut idx, c);
                }
                if !cands.is_empty() {
                    g.used("MusicBrainz relationships");
                }
            }
            Err(e) => note_err(&mut g, "MusicBrainz", &e)?,
        }
    }

    // 3. enrichment: real tags and listener counts (missing data stays missing)
    // the closest first-hop matches and (when gathered) the closest second-hop ones
    let direct = cands.iter().filter(|c| !c.mbid.is_empty() && matches!(c.origin, Origin::Track { via: None } | Origin::LastFmTrack)).take(50);
    let mut hop: Vec<&Cand> = cands.iter().filter(|c| !c.mbid.is_empty() && matches!(c.origin, Origin::Track { via: Some(_) })).collect();
    hop.sort_by(|a, b| b.sim.total_cmp(&a.sim));
    let mut want: Vec<String> = direct.chain(hop.into_iter().take(49)).map(|c| c.mbid.clone()).collect();
    if let Some(r) = &seed_rec {
        want.insert(0, r.mbid.clone());
    }
    if !want.is_empty() {
        match src.tags(&want) {
            Ok(t) => {
                if let Some(r) = &seed_rec {
                    g.seed_tags = t.get(&r.mbid).cloned().unwrap_or_default();
                }
                for c in &mut cands {
                    if let Some(v) = t.get(&c.mbid) {
                        c.tags = v.clone();
                    }
                }
            }
            Err(e) => note_err(&mut g, "ListenBrainz tags", &e)?,
        }
        match src.popularity(&want) {
            Ok(p) => {
                for c in &mut cands {
                    if let Some(Some(n)) = p.get(&c.mbid) {
                        c.users = Some(*n);
                    }
                }
            }
            Err(e) => note_err(&mut g, "ListenBrainz popularity", &e)?,
        }
    }
    g.seed_rec = seed_rec;

    // 4. cached recommendations when the services gave nothing
    let seed_id = track_ident(ctx.seed);
    if !cands.iter().any(|c| c.origin.network()) {
        if let Some(v) = cache.get(&seed_id, ctx.now, ctx.prefs.cache_days.max(1) * 4) {
            for r in v {
                let mut c = Cand::new(&r.artist, &r.title, Origin::Cached, r.score);
                c.mbid = r.mbid.clone();
                c.reasons.push(r.reason.clone());
                merge(&mut cands, &mut idx, c);
            }
            if !v.is_empty() {
                g.used("Cached recommendations");
            }
        }
    }

    // 5. your library and history: same artist/album, and songs by artists the
    //    similarity data pointed to (always available, ranked below network data)
    let network_artists: HashSet<String> = cands.iter().map(|c| normalize(&main_artist(&c.artist))).collect();
    let mut local_n = 0;
    for t in ctx.local {
        let a = primary_artist(t);
        let same = same_artist(&a, &seed_artist) || (!ctx.seed.album.is_empty() && t.album == ctx.seed.album);
        if same || network_artists.contains(&normalize(&main_artist(&a))) {
            let mut c = Cand::new(&a, &t.title, Origin::Library, if same { 0.9 } else { 0.7 });
            c.track = Some(t.clone());
            merge(&mut cands, &mut idx, c);
            local_n += 1;
        }
    }
    for t in &ctx.listening.tracks {
        let a = primary_artist(t);
        if same_artist(&a, &seed_artist) || network_artists.contains(&normalize(&main_artist(&a))) {
            let mut c = Cand::new(&a, &t.title, Origin::History, 0.6);
            c.track = Some(t.clone());
            merge(&mut cands, &mut idx, c);
            local_n += 1;
        }
    }
    if local_n > 0 && g.used.is_empty() {
        g.used("Your library & history");
    }
    g.cands = cands;
    Ok(g)
}

// ---------------------------------------------------------------------------
// 4. Ranking

fn tag_overlap(seed: &[(String, f32)], c: &[(String, f32)]) -> (f32, Vec<String>) {
    let total: f32 = seed.iter().map(|x| x.1).sum();
    if total <= 0.0 || c.is_empty() {
        return (0.0, vec![]);
    }
    let mut shared = Vec::new();
    let mut acc = 0.0;
    for (t, w) in seed {
        if let Some((_, w2)) = c.iter().find(|(x, _)| x == t) {
            acc += w.min(*w2);
            shared.push(t.clone());
        }
    }
    ((acc / total).min(1.0), shared)
}

/// Log-scaled popularity: 0 (≤ 1,000 listeners) … 1 (≥ 300,000). Counts are per
/// MusicBrainz recording, so a tiny count may just be a rarely used duplicate of
/// a famous song: everything under 1,000 is treated alike rather than as "obscure".
fn popularity01(users: u64) -> f32 {
    (((users.max(1) as f32).ln() - 1000f32.ln()) / (300_000f32.ln() - 1000f32.ln())).clamp(0.0, 1.0)
}

fn origin_reason(c: &Cand, seed: &Track) -> String {
    let st = &seed.title;
    let sa = primary_artist(seed);
    match &c.origin {
        Origin::Track { via: None } => format!("ListenBrainz listeners often play this in the same session as “{st}”"),
        Origin::Track { via: Some(v) } => format!("Often played with {v}, a close match for “{st}”"),
        Origin::Artist { rank } => format!("{} is #{rank} among artists similar to {sa} on ListenBrainz", c.artist),
        Origin::Relation { kind, forward } => {
            if *forward {
                format!("MusicBrainz: {sa} — {kind} — {}", c.artist)
            } else {
                format!("MusicBrainz: {} — {kind} — {sa}", c.artist)
            }
        }
        Origin::LastFmTrack => format!("Similar to “{st}” on Last.fm ({:.0}% match)", c.sim * 100.0),
        Origin::LastFmArtist => format!("{} is similar to {sa} on Last.fm", c.artist),
        Origin::Cached => String::new(), // carries its stored reason
        Origin::Library => {
            if same_artist(&c.artist, &sa) {
                format!("More {sa} from your library")
            } else {
                format!("From your library — {} is related to {sa}", c.artist)
            }
        }
        Origin::History => format!("From your listening history ({})", c.artist),
    }
}

/// Score, filter and order candidates. `taste` = learned preferences (None: learning off).
pub fn rank(g: &Gathered, ctx: &Ctx, taste: Option<&Taste>, rng: &mut impl Rng) -> Vec<Cand> {
    let p = ctx.prefs;
    let s = p.s();
    let seed = ctx.seed;
    let seed_artist = primary_artist(seed);
    let seed_id = track_ident(seed);
    let cur_id = ctx.current.map(track_ident);
    let fallback_only = !g.cands.iter().any(|c| c.origin.network() || c.origin == Origin::Cached);
    let jitter = 0.03 + 0.12 * s;
    let mut out: Vec<Cand> = Vec::new();
    for c0 in &g.cands {
        let mut c = c0.clone();
        let id = c.key();
        if !c.title.is_empty() {
            if id == seed_id || Some(&id) == cur_id.as_ref() {
                continue;
            }
            if ctx.session.seen.contains(&id) {
                continue; // never twice in one session
            }
            if p.avoid_recent && ctx.listening.recent.contains(&id) {
                continue;
            }
            if unwanted_version(&c.title, &c.release, seed) {
                continue;
            }
        }
        if let Some(t) = taste {
            if t.blocked(&c.artist, &c.title, ctx.now, &seed_artist) {
                continue;
            }
        }
        let (base, weight) = match &c.origin {
            Origin::Track { via: None } | Origin::LastFmTrack => (0.35 + 0.65 * c.sim, 1.0 - 0.4 * s),
            Origin::Track { via: Some(_) } => (0.35 + 0.65 * c.sim, 0.4 + 0.6 * s),
            Origin::Artist { .. } | Origin::LastFmArtist => (0.3 + 0.6 * c.sim, 0.35 + 0.65 * s),
            Origin::Relation { .. } => (0.45, 0.6),
            Origin::Cached => (c.sim, 0.9),
            Origin::Library => (0.4 * c.sim.max(0.5) / 0.9, 1.0),
            Origin::History => (0.38, 1.0),
        };
        let mut score = base * weight * (1.0 + 0.15 * (c.hits.saturating_sub(1)) as f32);
        let mut reasons = vec![];
        let r0 = origin_reason(&c, seed);
        if !r0.is_empty() {
            reasons.push(r0);
        }
        reasons.append(&mut c.reasons);
        if c.hits > 1 && c.origin.network() {
            reasons.push(format!("Found through {} separate similarity links", c.hits));
        }
        // popularity (only when ListenBrainz has listener counts)
        if let Some(u) = c.users {
            let pop = popularity01(u);
            score *= 1.0 + (0.35 - s) * 0.9 * (pop - 0.5) * 2.0;
            if p.lesser_known {
                score *= 1.2 - 0.4 * pop;
            }
            if (50..2_000).contains(&u) && (s >= 0.5 || p.lesser_known) {
                reasons.push(format!("Lesser-known: {u} listeners on ListenBrainz"));
            }
        }
        // familiarity with the artist from your own history
        let fam = (ctx.listening.plays(&c.artist) as f32 / 5.0).min(1.0);
        score *= 1.0 + (0.4 - s) * 0.6 * fam;
        // the seed's own artist: welcome when familiar, rare when exploring
        if same_artist(&c.artist, &seed_artist) {
            score *= (1.15 - 1.1 * s).max(0.05);
        }
        if p.prefer_unheard && !c.title.is_empty() && ctx.listening.heard.contains(&id) {
            score *= 0.95 - 0.4 * s;
        }
        // genre anchor: tag overlap with the original seed
        if !g.seed_tags.is_empty() {
            if c.tags.is_empty() {
                if p.keep_genre && !c.mbid.is_empty() {
                    score *= 0.9; // tags unknown for this recording
                }
            } else {
                let (ov, shared) = tag_overlap(&g.seed_tags, &c.tags);
                score *= if p.keep_genre { 0.55 + 0.9 * ov } else { 0.85 + 0.3 * ov };
                if ov >= 0.25 && !shared.is_empty() {
                    reasons.push(format!("Shares tags: {}", shared.into_iter().take(3).collect::<Vec<_>>().join(", ")));
                }
            }
        }
        if let Some(t) = taste {
            score *= t.factor(&c.artist, &c.title, ctx.now);
            if let Some(r) = t.reason(&c.artist, &c.title, ctx.now) {
                reasons.push(r);
            }
        }
        score *= 1.0 + rng.random_range(-jitter..=jitter);
        c.score = score.max(0.0);
        c.reasons = reasons;
        out.push(c);
    }
    out.sort_by(|a, b| b.score.total_cmp(&a.score));
    // artist spacing (relaxed when only same-artist fallback material exists)
    let cap = if fallback_only { usize::MAX } else if p.allow_repeat_artists { 3 } else { 1 };
    let mut per: HashMap<String, usize> = HashMap::new();
    out.retain(|c| {
        let a = normalize(&main_artist(&c.artist));
        if !fallback_only && !p.allow_repeat_artists && ctx.session.recent_artists.contains(&a) {
            return false;
        }
        let n = per.entry(a).or_default();
        *n += 1;
        *n <= cap
    });
    out
}

// ---------------------------------------------------------------------------
// 5. Resolving to playable tracks

pub trait Resolver {
    /// A playable track for `c` that `skip` doesn't reject.
    fn resolve(&self, c: &Cand, skip: &dyn Fn(&Track) -> bool) -> Option<Track>;
}

/// Remembered lookups (hits and misses; artist lookups keep their track list).
#[derive(Default)]
pub struct ResolveCache {
    map: HashMap<String, Vec<Track>>,
    order: VecDeque<String>,
}
pub const RESOLVE_CACHE_MAX: usize = 400;

impl ResolveCache {
    pub fn get(&self, k: &str) -> Option<&Vec<Track>> {
        self.map.get(k)
    }
    pub fn put(&mut self, k: String, v: Vec<Track>) {
        if self.map.insert(k.clone(), v).is_none() {
            self.order.push_back(k);
            while self.order.len() > RESOLVE_CACHE_MAX {
                if let Some(o) = self.order.pop_front() {
                    self.map.remove(&o);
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

/// Production resolver: local library first, then Spotify (MBID mapping → track
/// lookup, or strict search), only tracks playable in the user's market.
pub struct StreamResolver {
    pub seed: Track,
    pub strength: u8,
    pub local: HashMap<String, Track>,
    pub local_by_artist: HashMap<String, Vec<Track>>,
    pub spotify: Option<Arc<aqua_providers::spotify::SpotifyApi>>,
    pub provider: RadioProvider,
    pub spotify_playable: bool,
    /// ListenBrainz MBID → Spotify ids (prefetched in one batch).
    pub spotify_ids: HashMap<String, Vec<String>>,
    pub cache: Arc<Mutex<ResolveCache>>,
    /// Spotify requests left for this refill.
    pub budget: Cell<usize>,
}

impl StreamResolver {
    #[allow(clippy::too_many_arguments)]
    pub fn new(seed: Track, strength: u8, local: &[Track], spotify: Option<Arc<aqua_providers::spotify::SpotifyApi>>, provider: RadioProvider, spotify_playable: bool, cache: Arc<Mutex<ResolveCache>>, budget: usize) -> StreamResolver {
        let mut by_artist: HashMap<String, Vec<Track>> = HashMap::new();
        for t in local {
            by_artist.entry(normalize(&main_artist(&primary_artist(t)))).or_default().push(t.clone());
        }
        StreamResolver { seed, strength, local: local.iter().map(|t| (track_ident(t), t.clone())).collect(), local_by_artist: by_artist, spotify, provider, spotify_playable, spotify_ids: HashMap::new(), cache, budget: Cell::new(budget) }
    }
    fn use_local(&self) -> bool {
        matches!(self.provider, RadioProvider::Automatic | RadioProvider::Local)
    }
    fn use_spotify(&self) -> bool {
        matches!(self.provider, RadioProvider::Automatic | RadioProvider::Spotify) && self.spotify_playable && self.spotify.is_some()
    }
    pub fn take_budget(&self) -> bool {
        let b = self.budget.get();
        if b == 0 {
            return false;
        }
        self.budget.set(b - 1);
        true
    }
    fn ok_track(&self, t: &Track, artist: &str, title: Option<&str>) -> bool {
        !t.unavailable
            && t.artists.iter().any(|a| same_artist(a, artist) || normalize(a) == normalize(artist))
            && title.is_none_or(|ti| title_core(&t.title) == title_core(ti))
            && !unwanted_version(&t.title, &t.album, &self.seed)
    }
    fn spotify_err(&self, e: &aqua_providers::ApiError) {
        if matches!(e, aqua_providers::ApiError::RateLimited(_)) {
            self.budget.set(0); // stop for this refill; the shared limiter holds the cooldown
        }
    }
    fn resolve_track(&self, c: &Cand) -> Option<Track> {
        let id = ident(&c.artist, &c.title);
        if self.use_local() {
            if let Some(t) = self.local.get(&id) {
                return Some(t.clone());
            }
        }
        if !self.use_spotify() {
            return None;
        }
        let key = format!("t|{id}");
        if let Some(v) = self.cache.lock().unwrap().get(&key) {
            return v.first().cloned();
        }
        let sp = self.spotify.as_ref()?;
        let mut found: Option<Track> = None;
        let mut definitive = false;
        // a) ListenBrainz' MBID → Spotify mapping, verified against the candidate
        if let Some(ids) = self.spotify_ids.get(&c.mbid) {
            for sid in ids.iter().take(2) {
                if !self.take_budget() {
                    return None;
                }
                match sp.track(sid) {
                    Ok(Some(t)) if self.ok_track(&t, &c.artist, Some(&c.title)) => {
                        found = Some(t);
                        break;
                    }
                    Ok(_) => definitive = true,
                    Err(e) => {
                        self.spotify_err(&e);
                        return None; // transient: not cached
                    }
                }
            }
        }
        // b) strict search (normalised artist/title, versions, duration via matching)
        if found.is_none() {
            if !self.take_budget() {
                return None;
            }
            let q = format!("track:\"{}\" artist:\"{}\"", c.title.replace('"', ""), main_artist(&c.artist).replace('"', ""));
            match sp.search_playable(&q, 5) {
                Ok(r) => {
                    definitive = true;
                    let src = Track { title: c.title.clone(), artists: vec![main_artist(&c.artist)], album: c.release.clone(), ..Default::default() };
                    let ok: Vec<Track> = r.into_iter().filter(|t| self.ok_track(t, &c.artist, Some(&c.title))).collect();
                    let (ranked, st) = matching::rank(&src, ok);
                    found = ranked.into_iter().next().filter(|b| st == matching::MatchStatus::Matched || b.score >= 0.75).map(|b| b.track);
                }
                Err(e) => {
                    self.spotify_err(&e);
                    return None;
                }
            }
        }
        if definitive || found.is_some() {
            self.cache.lock().unwrap().put(key, found.clone().into_iter().collect());
        }
        found
    }
    fn pick<'a>(&self, list: &'a [Track], skip: &dyn Fn(&Track) -> bool) -> Option<&'a Track> {
        let ok: Vec<&Track> = list.iter().filter(|t| !skip(t)).collect();
        if ok.is_empty() {
            return None;
        }
        // Spotify lists an artist's best-known songs first: go deeper with strength
        let i = ((self.strength.min(100) as f32 / 100.0) * 0.6 * (ok.len() - 1) as f32).round() as usize;
        ok.get(i).copied()
    }
    fn resolve_artist(&self, c: &Cand, skip: &dyn Fn(&Track) -> bool) -> Option<Track> {
        let a = normalize(&main_artist(&c.artist));
        if self.use_local() {
            if let Some(v) = self.local_by_artist.get(&a) {
                if let Some(t) = self.pick(v, skip) {
                    return Some(t.clone());
                }
            }
        }
        if !self.use_spotify() {
            return None;
        }
        let key = format!("a|{a}");
        let cached = self.cache.lock().unwrap().get(&key).cloned();
        let list = match cached {
            Some(v) => v,
            None => {
                if !self.take_budget() {
                    return None;
                }
                let q = format!("artist:\"{}\"", main_artist(&c.artist).replace('"', ""));
                match self.spotify.as_ref()?.search_playable(&q, 10) {
                    Ok(r) => {
                        let mut v: Vec<Track> = r.into_iter().filter(|t| self.ok_track(t, &c.artist, None)).collect();
                        let mut seen = HashSet::new();
                        v.retain(|t| seen.insert(track_ident(t)));
                        self.cache.lock().unwrap().put(key, v.clone());
                        v
                    }
                    Err(e) => {
                        self.spotify_err(&e);
                        return None;
                    }
                }
            }
        };
        self.pick(&list, skip).cloned()
    }
}

impl Resolver for StreamResolver {
    fn resolve(&self, c: &Cand, skip: &dyn Fn(&Track) -> bool) -> Option<Track> {
        if let Some(t) = &c.track {
            return (!skip(t)).then(|| t.clone());
        }
        let t = if c.title.is_empty() { self.resolve_artist(c, skip) } else { self.resolve_track(c) };
        t.filter(|t| !skip(t))
    }
}

/// One playable recommendation with its explanation.
#[derive(Clone, Debug)]
pub struct Rec {
    pub track: Track,
    pub reason: String,
}

/// Build one batch of up to `n` playable recommendations from ranked candidates.
#[allow(clippy::too_many_arguments)]
pub fn build_batch(ranked: &[Cand], n: usize, resolver: &dyn Resolver, session: &mut Session, prefs: &Prefs, listening: &Listening, fallback_only: bool, max_attempts: usize) -> Vec<Rec> {
    let mut out: Vec<Rec> = Vec::new();
    let mut per: HashMap<String, usize> = HashMap::new();
    let cap = if fallback_only { usize::MAX } else if prefs.allow_repeat_artists { 3 } else { 1 };
    for (attempts, c) in ranked.iter().enumerate() {
        if out.len() >= n || attempts >= max_attempts {
            break;
        }
        let seen = session.seen.clone();
        let skip = |t: &Track| {
            let id = track_ident(t);
            seen.contains(&id) || (prefs.avoid_recent && listening.recent.contains(&id))
        };
        let Some(t) = resolver.resolve(c, &skip) else { continue };
        let a = normalize(&main_artist(&primary_artist(&t)));
        let k = per.entry(a.clone()).or_default();
        if *k >= cap {
            continue;
        }
        *k += 1;
        session.seen.insert(track_ident(&t));
        if !c.title.is_empty() {
            session.seen.insert(ident(&c.artist, &c.title));
        }
        session.recent_artists.push_back(a);
        while session.recent_artists.len() > 4 {
            session.recent_artists.pop_front();
        }
        out.push(Rec { reason: c.reason(), track: t });
    }
    out
}

/// What gets stored for "cached recommendations" (track-level network results).
pub fn to_cache(ranked: &[Cand]) -> Vec<CachedRec> {
    ranked
        .iter()
        .filter(|c| c.origin.network() && !c.title.is_empty())
        .take(REC_CACHE_ITEMS)
        .map(|c| CachedRec { artist: c.artist.clone(), title: c.title.clone(), mbid: c.mbid.clone(), score: c.score.clamp(0.0, 1.0), reason: format!("Saved recommendation — {}", c.reasons.first().cloned().unwrap_or_default()) })
        .collect()
}
