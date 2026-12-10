//! Discovery Radio pipeline tests against a deterministic fake of the
//! ListenBrainz / MusicBrainz data (no network).

use super::discovery::*;
use super::taste::{Signal, Taste};
use super::*;
use aqua_core::model::ProviderKind;
use aqua_providers::brainz::{BrainzError, Recording, RelatedArtist, SimilarArtist, SimilarRecording};
use std::collections::{HashMap, HashSet};

fn mb(n: u32) -> String {
    format!("00000000-0000-0000-0000-{n:012}")
}

#[derive(Default)]
struct Fake {
    isrc: HashMap<String, Vec<Recording>>,
    search: Vec<Recording>,
    recs: HashMap<String, Recording>,
    sim: HashMap<String, Vec<SimilarRecording>>,
    artists: HashMap<String, Vec<SimilarArtist>>,
    related: HashMap<String, Vec<RelatedArtist>>,
    tags: HashMap<String, Vec<(String, f32)>>,
    pop: HashMap<String, u64>,
    /// Every call fails with this (outage / rate limit simulation).
    fail: Option<BrainzError>,
    /// Only similarity calls fail with this.
    fail_similarity: Option<BrainzError>,
    calls: Mutex<Vec<&'static str>>,
}

impl Fake {
    fn call(&self, what: &'static str) -> discovery::R<()> {
        self.calls.lock().unwrap().push(what);
        match &self.fail {
            Some(e) => Err(e.clone()),
            None => Ok(()),
        }
    }
    fn sim_call(&self, what: &'static str) -> discovery::R<()> {
        self.call(what)?;
        match &self.fail_similarity {
            Some(e) => Err(e.clone()),
            None => Ok(()),
        }
    }
}

impl Source for Fake {
    fn isrc_lookup(&self, isrc: &str) -> discovery::R<Vec<Recording>> {
        self.call("isrc")?;
        Ok(self.isrc.get(isrc).cloned().unwrap_or_default())
    }
    fn recording_search(&self, _a: &str, _t: &str) -> discovery::R<Vec<Recording>> {
        self.call("search")?;
        Ok(self.search.clone())
    }
    fn recording(&self, m: &str) -> discovery::R<Option<Recording>> {
        self.call("recording")?;
        Ok(self.recs.get(m).cloned())
    }
    fn similar_recordings(&self, m: &[String]) -> discovery::R<Vec<SimilarRecording>> {
        self.sim_call("similar_recordings")?;
        Ok(m.iter().flat_map(|x| self.sim.get(x).cloned().unwrap_or_default()).collect())
    }
    fn similar_artists(&self, m: &str) -> discovery::R<Vec<SimilarArtist>> {
        self.sim_call("similar_artists")?;
        Ok(self.artists.get(m).cloned().unwrap_or_default())
    }
    fn related_artists(&self, m: &str) -> discovery::R<Vec<RelatedArtist>> {
        self.call("related")?;
        Ok(self.related.get(m).cloned().unwrap_or_default())
    }
    fn tags(&self, m: &[String]) -> discovery::R<HashMap<String, Vec<(String, f32)>>> {
        self.call("tags")?;
        Ok(m.iter().filter_map(|x| self.tags.get(x).map(|t| (x.clone(), t.clone()))).collect())
    }
    fn popularity(&self, m: &[String]) -> discovery::R<HashMap<String, Option<u64>>> {
        self.call("popularity")?;
        Ok(m.iter().filter_map(|x| self.pop.get(x).map(|n| (x.clone(), Some(*n)))).collect())
    }
    fn spotify_ids(&self, _m: &[String]) -> discovery::R<HashMap<String, Vec<String>>> {
        self.call("spotify_ids")?;
        Ok(HashMap::new())
    }
}

fn srec(mbid: String, artist: &str, title: &str, score: f64, reference: &str) -> SimilarRecording {
    SimilarRecording { mbid, title: title.into(), artist: artist.into(), release: "Album".into(), score, reference: reference.into() }
}

/// Seed "Seed — Song" (MBID 1, artist MBID 1000) with 40 similar recordings by
/// 20 artists (T0 most similar and most popular … T19), second-hop lists, 60
/// similar artists and real-looking tags (odd-numbered songs are jazz).
fn fake() -> Fake {
    let mut f = Fake::default();
    let seed = Recording { mbid: mb(1), title: "Song".into(), artist: "Seed".into(), artist_mbids: vec![mb(1000)], length_ms: Some(200_000), ..Default::default() };
    f.recs.insert(mb(1), seed.clone());
    f.search = vec![
        Recording { mbid: mb(9), title: "Song (Live)".into(), artist: "Seed".into(), release: "Live at X".into(), ..Default::default() },
        Recording { mbid: mb(8), title: "Song".into(), artist: "Someone Else".into(), ..Default::default() },
        Recording { mbid: mb(1), title: "Song".into(), artist: "Seed".into(), release: "Album".into(), ..Default::default() },
    ];
    f.isrc.insert("GBAAA0000001".into(), vec![seed]);
    let mut list = Vec::new();
    for i in 0..40u32 {
        let m = mb(100 + i);
        list.push(srec(m.clone(), &format!("T{}", i % 20), &format!("S{i}"), 1000.0 - 20.0 * i as f64, &mb(1)));
        f.pop.insert(m.clone(), 200_000 / (i as u64 + 1));
        f.tags.insert(m.clone(), if i % 2 == 0 { vec![("rock".into(), 1.0), ("indie".into(), 0.5)] } else { vec![("jazz".into(), 1.0)] });
        // second hop: deeper, less popular songs by H* artists
        let hop: Vec<SimilarRecording> = (0..10u32).map(|k| srec(mb(5000 + i * 10 + k), &format!("H{}", i * 10 + k), &format!("Deep{}", i * 10 + k), 100.0 - k as f64, &m)).collect();
        for h in &hop {
            f.pop.insert(h.mbid.clone(), 300 + k_of(&h.title) as u64);
            f.tags.insert(h.mbid.clone(), vec![("rock".into(), 1.0)]);
        }
        f.sim.insert(m, hop);
    }
    list.push(srec(mb(99), "Seed", "Other", 990.0, &mb(1)));
    list.push(srec(mb(98), "T0", "S0 (Remix)", 980.0, &mb(1)));
    f.sim.insert(mb(1), list);
    f.tags.insert(mb(1), vec![("rock".into(), 1.0), ("indie".into(), 0.6)]);
    f.artists.insert(mb(1000), (0..60u32).map(|i| SimilarArtist { mbid: mb(2000 + i), name: format!("R{i}"), score: 100.0 - i as f64 }).collect());
    f.related.insert(mb(1000), vec![RelatedArtist { mbid: mb(3000), name: "Side Project".into(), relation: "member of band".into(), forward: true }]);
    f
}

fn k_of(title: &str) -> u32 {
    title.trim_start_matches(|c: char| !c.is_ascii_digit()).parse().unwrap_or(0)
}

fn seed() -> Track {
    Track { title: "Song".into(), artists: vec!["Seed".into()], duration_ms: 201_000, ..Default::default() }
}

/// Resolves everything: track candidates to themselves, artist candidates to
/// "<artist> hit 1/2/3" (first not skipped).
struct All;
impl Resolver for All {
    fn resolve(&self, c: &Cand, skip: &dyn Fn(&Track) -> bool) -> Option<Track> {
        if let Some(t) = &c.track {
            return (!skip(t)).then(|| t.clone());
        }
        let mk = |title: String| Track { provider: ProviderKind::Local, id: format!("{}-{}", c.artist, title), title, artists: vec![c.artist.clone()], ..Default::default() };
        if c.title.is_empty() {
            return (1..=3).map(|i| mk(format!("{} hit {i}", c.artist))).find(|t| !skip(t));
        }
        Some(mk(c.title.clone())).filter(|t| !skip(t))
    }
}

struct Run {
    g: Gathered,
    ranked: Vec<Cand>,
}

fn run_with(src: &Fake, prefs: &Prefs, session: &Session, listening: &Listening, taste: Option<&Taste>, cache: &RecCache, local: &[Track]) -> Run {
    let s = seed();
    let ctx = Ctx { seed: &s, current: None, prefs, session, listening, local, now: 1_800_000_000 };
    let g = gather(src, None, &ctx, cache).unwrap();
    let ranked = rank(&g, &ctx, taste, &mut rand::rng());
    Run { g, ranked }
}

fn run(src: &Fake, pct: u8) -> Run {
    run_with(src, &Prefs { strength: pct, ..Prefs::default() }, &Session::default(), &Listening::default(), None, &RecCache::default(), &[])
}

fn batch(r: &Run, prefs: &Prefs, session: &mut Session, res: &dyn Resolver) -> Vec<Rec> {
    build_batch(&r.ranked, 15, res, session, prefs, &Listening::default(), false, 90)
}

fn artists(v: &[Rec]) -> HashSet<String> {
    v.iter().map(|r| r.track.artists[0].clone()).collect()
}

fn median_users(r: &Run, n: usize) -> u64 {
    let mut v: Vec<u64> = r.ranked.iter().take(n).filter_map(|c| c.users).collect();
    v.sort();
    v.get(v.len() / 2).copied().unwrap_or(0)
}

#[test]
fn starting_from_a_song_produces_a_full_batch_with_reasons() {
    let f = fake();
    let p = Prefs::default();
    let r = run(&f, 50);
    assert_eq!(r.g.seed_rec.as_ref().map(|x| x.mbid.clone()), Some(mb(1)), "seed identified (live version and other artist skipped)");
    assert!(r.g.label().contains("ListenBrainz track similarity") && r.g.label().contains("ListenBrainz artist similarity"), "{}", r.g.label());
    let b = batch(&r, &p, &mut Session::default(), &All);
    assert_eq!(b.len(), 15);
    assert!(b.iter().all(|x| !x.reason.is_empty()), "every recommendation explains itself");
    assert!(b.iter().all(|x| x.track.title != "Song"), "seed never recommended");
    // reasons quote real data only
    let joined: Vec<&str> = b.iter().map(|x| x.reason.as_str()).collect();
    assert!(joined.iter().any(|r| r.contains("same session as “Song”") || r.contains("similar to Seed")), "{joined:?}");
    // all scores normalised to a sane range
    assert!(r.ranked.iter().all(|c| c.score.is_finite() && c.score >= 0.0 && c.score < 3.0));
}

#[test]
fn discovery_strength_changes_familiarity_and_obscurity() {
    let f = fake();
    let p = Prefs::default();
    let lo = run(&f, 0);
    let mid = run(&f, 50);
    let hi = run(&f, 100);
    let b_lo = batch(&lo, &p, &mut Session::default(), &All);
    let b_hi = batch(&hi, &p, &mut Session::default(), &All);
    // 0 %: the direct matches (T*) and the seed's own artist; no second hop
    assert!(b_lo.iter().all(|x| x.track.artists[0].starts_with('T') || x.track.artists[0].starts_with('R') || x.track.artists[0] == "Seed"), "{:?}", artists(&b_lo));
    assert!(lo.g.cands.iter().all(|c| !matches!(c.origin, Origin::Track { via: Some(_) })), "no second hop at 0 %");
    // 100 %: second-hop and deeper similar artists; the seed artist effectively gone
    assert!(hi.g.cands.iter().any(|c| matches!(c.origin, Origin::Track { via: Some(_) })));
    assert!(b_hi.iter().all(|x| x.track.artists[0] != "Seed"));
    assert!(b_hi.iter().filter(|x| x.track.artists[0].starts_with('R')).all(|x| x.track.artists[0][1..].parse::<u32>().unwrap() >= 5), "deeper similar artists at 100 %");
    let ov = artists(&b_lo).intersection(&artists(&b_hi)).count();
    assert!(ov * 2 < b_lo.len(), "mostly different artists ({ov} shared)");
    // popularity: the further out, the less-listened
    assert!(median_users(&hi, 15) < median_users(&mid, 15) && median_users(&mid, 15) <= median_users(&lo, 15), "{} {} {}", median_users(&lo, 15), median_users(&mid, 15), median_users(&hi, 15));
    // but the seed keeps its pull: everything stays connected to it (no random drift)
    assert!(hi.ranked.iter().all(|c| c.origin.clone() != Origin::Cached));
}

#[test]
fn refills_never_duplicate_and_space_artists() {
    let f = fake();
    let p = Prefs::default();
    let mut s = Session::default();
    let r1 = run_with(&f, &p, &s, &Listening::default(), None, &RecCache::default(), &[]);
    let b1 = batch(&r1, &p, &mut s, &All);
    assert_eq!(artists(&b1).len(), b1.len(), "one song per artist per batch");
    let r2 = run_with(&f, &p, &s, &Listening::default(), None, &RecCache::default(), &[]);
    let b2 = batch(&r2, &p, &mut s, &All);
    assert!(!b2.is_empty(), "refill produces more");
    let ids1: HashSet<String> = b1.iter().map(|x| track_ident(&x.track)).collect();
    assert!(b2.iter().all(|x| !ids1.contains(&track_ident(&x.track))), "no duplicates across refills");
    // the last artists of batch 1 don't open batch 2
    let tail: Vec<String> = b1.iter().rev().take(4).map(|x| x.track.artists[0].clone()).collect();
    assert!(!tail.contains(&b2[0].track.artists[0]));
    // allowing repeats permits several songs per artist
    let pr = Prefs { allow_repeat_artists: true, ..Prefs::default() };
    let r = run_with(&f, &pr, &Session::default(), &Listening::default(), None, &RecCache::default(), &[]);
    let per_t0 = r.ranked.iter().filter(|c| c.artist == "T0").count();
    assert!((2..=3).contains(&per_t0), "{per_t0}");
}

#[test]
fn unwanted_versions_and_the_seed_are_filtered() {
    let f = fake();
    let r = run(&f, 50);
    assert!(r.ranked.iter().all(|c| !c.title.contains("Remix")));
    assert!(unwanted_version("Song (Live at Wembley)", "", &seed()));
    assert!(unwanted_version("Song - Karaoke Version", "", &seed()));
    assert!(unwanted_version("Song", "Tribute to Seed", &seed()));
    assert!(!unwanted_version("Song (2011 Remaster)", "", &seed()));
    let live_seed = Track { title: "Song (Live)".into(), ..seed() };
    assert!(!unwanted_version("Other (Live)", "", &live_seed), "a live seed may get live songs");
}

#[test]
fn unplayable_candidates_are_dropped_not_faked() {
    struct Even;
    impl Resolver for Even {
        fn resolve(&self, c: &Cand, skip: &dyn Fn(&Track) -> bool) -> Option<Track> {
            if c.title.is_empty() || k_of(&c.title) % 2 == 1 {
                return None;
            }
            All.resolve(c, skip)
        }
    }
    let f = fake();
    let r = run(&f, 25);
    let b = batch(&r, &Prefs::default(), &mut Session::default(), &Even);
    assert!(!b.is_empty());
    assert!(b.iter().all(|x| k_of(&x.track.title) % 2 == 0));
    struct Never;
    impl Resolver for Never {
        fn resolve(&self, _: &Cand, _: &dyn Fn(&Track) -> bool) -> Option<Track> {
            None
        }
    }
    assert!(batch(&r, &Prefs::default(), &mut Session::default(), &Never).is_empty());
}

#[test]
fn outage_falls_back_to_cache_then_library_without_inventing_anything() {
    let mut f = fake();
    // first a normal run fills the recommendation cache
    let ok = run(&f, 50);
    let mut cache = RecCache::default();
    cache.put(track_ident(&seed()), 1_800_000_000, to_cache(&ok.ranked));
    assert!(!cache.is_empty());

    f.fail = Some(BrainzError::Unavailable("timed out".into()));
    let r = run_with(&f, &Prefs::default(), &Session::default(), &Listening::default(), None, &cache, &[]);
    assert_eq!(r.g.label(), "Cached recommendations");
    assert!(!r.g.errors.is_empty() && r.g.errors[0].contains("timed out"));
    assert!(r.ranked.iter().all(|c| c.origin == Origin::Cached));
    assert!(r.ranked.iter().all(|c| c.reason().contains("Saved recommendation")));
    // cached entries are only used for this seed and within their age limit
    assert!(cache.get(&track_ident(&seed()), 1_800_000_000 + 400 * 86400, 7).is_none());

    // no cache: only the user's own library (same artist / album), labelled as such
    let lib = vec![
        Track { provider: ProviderKind::Local, id: "a".into(), title: "Other".into(), artists: vec!["Seed".into()], ..Default::default() },
        Track { provider: ProviderKind::Local, id: "b".into(), title: "Unrelated".into(), artists: vec!["Nobody".into()], ..Default::default() },
    ];
    let r = run_with(&f, &Prefs::default(), &Session::default(), &Listening::default(), None, &RecCache::default(), &lib);
    assert_eq!(r.g.label(), "Your library & history");
    assert_eq!(r.ranked.len(), 1, "unrelated local music is never passed off as a recommendation");
    assert!(r.ranked[0].reason().contains("More Seed from your library"));
    // nothing at all: empty, with the error kept for the UI
    let r = run_with(&f, &Prefs::default(), &Session::default(), &Listening::default(), None, &RecCache::default(), &[]);
    assert!(r.ranked.is_empty() && !r.g.errors.is_empty());
}

#[test]
fn rate_limited_similarity_falls_back_to_relationships() {
    let mut f = fake();
    f.fail_similarity = Some(BrainzError::RateLimited(42));
    let r = run(&f, 50);
    assert!(r.g.errors.iter().any(|e| e.contains("retry in 42 s")), "{:?}", r.g.errors);
    assert_eq!(r.g.label(), "MusicBrainz relationships");
    assert_eq!(r.ranked.len(), 1);
    assert!(r.ranked[0].reason().contains("MusicBrainz: Seed — member of band — Side Project"), "{}", r.ranked[0].reason());
}

#[test]
fn cancellation_stops_the_pipeline() {
    let mut f = fake();
    f.fail = Some(BrainzError::Cancelled);
    let s = seed();
    let p = Prefs::default();
    let (ss, l) = (Session::default(), Listening::default());
    let ctx = Ctx { seed: &s, current: None, prefs: &p, session: &ss, listening: &l, local: &[], now: 0 };
    assert!(matches!(gather(&f, None, &ctx, &RecCache::default()), Err(BrainzError::Cancelled)));
    assert_eq!(f.calls.lock().unwrap().len(), 1, "no further requests after cancellation");
}

#[test]
fn seed_identification_handles_isrc_missing_and_mismatched_metadata() {
    let f = fake();
    // ISRC path: one MusicBrainz lookup, no search
    let t = Track { isrc: "GBAAA0000001".into(), ..seed() };
    assert_eq!(identify(&f, &t).unwrap().unwrap().mbid, mb(1));
    assert_eq!(*f.calls.lock().unwrap(), vec!["isrc"]);
    // no ISRC: search, skipping the live version and the other artist's song
    assert_eq!(identify(&f, &seed()).unwrap().unwrap().mbid, mb(1));
    // duration far off → not the same recording
    let long = Track { duration_ms: 400_000, ..seed() };
    assert!(identify(&f, &long).unwrap().is_none());
    // missing metadata → nothing to identify, no request
    let n = f.calls.lock().unwrap().len();
    assert!(identify(&f, &Track { title: "x".into(), ..Default::default() }).unwrap().is_none());
    assert_eq!(f.calls.lock().unwrap().len(), n);
    // unknown song: falls through to library material only
    let unknown = Fake::default();
    let r = run_with(&unknown, &Prefs::default(), &Session::default(), &Listening::default(), None, &RecCache::default(), &[]);
    assert!(r.g.seed_rec.is_none() && r.ranked.is_empty());
}

#[test]
fn learned_preferences_shape_ranking() {
    let f = fake();
    let p = Prefs::default();
    let now = 1_800_000_000;
    let mut taste = Taste::default();
    let tr = |a: &str, t: &str| Track { title: t.into(), artists: vec![a.into()], duration_ms: 200_000, ..Default::default() };
    // T0's top song dismissed; T5 liked; T1 skipped again and again
    taste.apply(&tr("T0", "S0"), Signal::Dismissed, now);
    for _ in 0..3 {
        taste.apply(&tr("T5", "x"), Signal::Liked, now);
    }
    for i in 0..6 {
        taste.apply(&tr("T1", &format!("y{i}")), Signal::Skipped { listened_ms: 4000, duration_ms: 200_000, from_radio: true }, now);
    }
    let base = run_with(&f, &p, &Session::default(), &Listening::default(), None, &RecCache::default(), &[]);
    let learned = run_with(&f, &p, &Session::default(), &Listening::default(), Some(&taste), &RecCache::default(), &[]);
    assert!(learned.ranked.iter().all(|c| !(c.artist == "T0" && c.title == "S0")), "dismissed song gone");
    assert!(learned.ranked.iter().all(|c| c.artist != "T1"), "repeatedly skipped artist gone");
    let pos = |r: &Run, a: &str| r.ranked.iter().position(|c| c.artist == a).unwrap();
    assert!(pos(&learned, "T5") < pos(&base, "T5"), "liked artist moves up");
    assert!(learned.ranked.iter().find(|c| c.artist == "T5").unwrap().reason().contains("You often listen to T5"));
    // learning off ignores everything learned
    let off = Prefs { learn: false, ..Prefs::default() };
    let r = run_with(&f, &off, &Session::default(), &Listening::default(), None, &RecCache::default(), &[]);
    assert!(r.ranked.iter().any(|c| c.artist == "T1"));
}

#[test]
fn history_rules_avoid_recent_and_prefer_unheard() {
    let f = fake();
    let mut l = Listening::default();
    l.recent.insert(ident("T0", "S0"));
    l.heard.insert(ident("T0", "S0"));
    l.heard.insert(ident("T2", "S2"));
    let p = Prefs::default();
    let r = run_with(&f, &p, &Session::default(), &l, None, &RecCache::default(), &[]);
    assert!(r.ranked.iter().all(|c| !(c.artist == "T0" && c.title == "S0")), "played this week → skipped");
    let off = Prefs { avoid_recent: false, prefer_unheard: false, allow_repeat_artists: true, ..Prefs::default() };
    let r2 = run_with(&f, &off, &Session::default(), &l, None, &RecCache::default(), &[]);
    assert!(r2.ranked.iter().any(|c| c.artist == "T0" && c.title == "S0"));
    // Prefer Unheard: a heard song's score drops well beyond the random variation
    let sc = |r: &Run| r.ranked.iter().find(|c| c.artist == "T2" && c.title == "S2").map(|c| c.score).unwrap();
    let p_on = Prefs { strength: 100, avoid_recent: false, allow_repeat_artists: true, ..Prefs::default() };
    let p_off = Prefs { prefer_unheard: false, ..p_on.clone() };
    let heard = run_with(&f, &p_on, &Session::default(), &l, None, &RecCache::default(), &[]);
    let base = run_with(&f, &p_off, &Session::default(), &l, None, &RecCache::default(), &[]);
    assert!(sc(&heard) < sc(&base) * 0.9, "{} vs {}", sc(&heard), sc(&base));
}

#[test]
fn genre_anchor_keeps_the_seed_style() {
    let f = fake();
    let keep = run_with(&f, &Prefs { keep_genre: true, ..Prefs::default() }, &Session::default(), &Listening::default(), None, &RecCache::default(), &[]);
    let free = run_with(&f, &Prefs { keep_genre: false, ..Prefs::default() }, &Session::default(), &Listening::default(), None, &RecCache::default(), &[]);
    let jazz_share = |r: &Run| r.ranked.iter().take(10).filter(|c| c.tags.first().is_some_and(|t| t.0 == "jazz")).count();
    assert!(jazz_share(&keep) <= jazz_share(&free));
    assert_eq!(jazz_share(&keep), 0, "off-genre songs drop out of the top with Maintain Original Genre");
    assert!(keep.ranked.iter().any(|c| c.reason().contains("Shares tags: rock")));
}

#[test]
fn drifted_seed_is_blended_with_the_original_anchor() {
    let f = fake();
    let s = seed();
    let cur = Track { title: "S3".into(), artists: vec!["T3".into()], ..Default::default() };
    // make the drifted song identifiable
    let mut f = f;
    f.search.push(Recording { mbid: mb(103), title: "S3".into(), artist: "T3".into(), ..Default::default() });
    f.recs.insert(mb(103), Recording { mbid: mb(103), title: "S3".into(), artist: "T3".into(), artist_mbids: vec![mb(4003)], ..Default::default() });
    let p = Prefs::default();
    let (ss, l) = (Session::default(), Listening::default());
    let ctx = Ctx { seed: &s, current: Some(&cur), prefs: &p, session: &ss, listening: &l, local: &[], now: 0 };
    let g = gather(&f, None, &ctx, &RecCache::default()).unwrap();
    // original seed's list present at full weight; the drifted one's at most 0.6
    assert!(g.cands.iter().any(|c| c.artist == "T0" && c.sim > 0.9));
    let drift = |c: &&Cand| c.artist.len() == 3 && c.artist.starts_with("H3");
    assert!(g.cands.iter().filter(drift).count() >= 5);
    assert!(g.cands.iter().filter(drift).all(|c| c.sim <= 0.6 + 1e-6));
    let r = rank(&g, &ctx, None, &mut rand::rng());
    assert!(r.iter().all(|c| !(c.artist == "T3" && c.title == "S3")), "the current song isn't recommended back");
}

#[test]
fn resolver_prefers_local_and_digs_deeper_with_strength() {
    let lib: Vec<Track> = (0..10).map(|i| Track { provider: ProviderKind::Local, id: format!("r{i}"), title: format!("Song {i}"), artists: vec!["R1".into()], ..Default::default() }).collect();
    let cache = Arc::new(Mutex::new(ResolveCache::default()));
    let c = Cand { artist: "R1".into(), title: String::new(), mbid: String::new(), artist_mbid: String::new(), release: String::new(), origin: Origin::Artist { rank: 1 }, sim: 1.0, hits: 1, users: None, tags: vec![], score: 1.0, reasons: vec![], track: None };
    let none = |_: &Track| false;
    let lo = StreamResolver::new(seed(), 0, &lib, None, RadioProvider::Automatic, false, cache.clone(), 5);
    let hi = StreamResolver::new(seed(), 100, &lib, None, RadioProvider::Automatic, false, cache.clone(), 5);
    assert_eq!(lo.resolve(&c, &none).unwrap().title, "Song 0");
    assert_eq!(hi.resolve(&c, &none).unwrap().title, "Song 5");
    // skip rule respected; Spotify-only provider without Spotify → nothing, and no budget used
    assert_eq!(lo.resolve(&c, &|t: &Track| t.title == "Song 0").unwrap().title, "Song 1");
    let sp = StreamResolver::new(seed(), 50, &lib, None, RadioProvider::Spotify, false, cache.clone(), 5);
    assert!(sp.resolve(&c, &none).is_none());
    assert_eq!(sp.budget.get(), 5);
    assert!(sp.take_budget());
    let mut rc = ResolveCache::default();
    for i in 0..RESOLVE_CACHE_MAX + 20 {
        rc.put(format!("k{i}"), vec![]);
    }
    assert_eq!(rc.len(), RESOLVE_CACHE_MAX, "bounded");
}

#[test]
fn recommendation_cache_is_bounded() {
    let mut c = RecCache::default();
    for i in 0..(REC_CACHE_SEEDS + 10) {
        let items = (0..60).map(|k| CachedRec { artist: format!("a{k}"), title: format!("t{k}"), mbid: String::new(), score: 0.5, reason: "r".into() }).collect();
        c.put(format!("seed{i}"), i as i64, items);
    }
    assert_eq!(c.len(), REC_CACHE_SEEDS);
    assert!(c.seeds.values().all(|(_, v)| v.len() <= REC_CACHE_ITEMS));
    assert!(c.get("seed0", 100, 7).is_none(), "oldest evicted");
}

#[test]
fn main_artist_splits_credits() {
    assert_eq!(main_artist("Daft Punk feat. Pharrell Williams"), "Daft Punk");
    assert_eq!(main_artist("Simon & Garfunkel"), "Simon & Garfunkel");
    assert_eq!(main_artist("Radiohead"), "Radiohead");
}
