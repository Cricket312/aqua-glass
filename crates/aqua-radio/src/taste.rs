//! Adaptive personalization for Discovery Radio — weighted scoring with decay,
//! no machine-learning model. Stored only on this PC (`discovery-taste.json`),
//! never uploaded, never part of exported settings.
//!
//! Every signal adds a weight to the track and/or its artist. Values decay with a
//! half-life of 45 days, and are turned into a bounded multiplier
//! (0.55 … 1.45) so no single signal can dominate. Accidental skips are tolerated:
//! a skip within the first second is ignored, a single skip counts half, and only
//! repeated skips of an artist push it down hard.

use aqua_core::history::{ident, track_ident};
use aqua_core::model::Track;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

pub const HALF_LIFE_DAYS: f64 = 45.0;
pub const MAX_ARTISTS: usize = 1500;
pub const MAX_TRACKS: usize = 3000;
/// Track values at or below this are never recommended again (dismissed).
pub const BLOCK_TRACK: f32 = -4.0;
/// Artist values at or below this are no longer recommended (except the seed's own artist).
pub const BLOCK_ARTIST: f32 = -3.5;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Signal {
    /// Played to the end (or past half).
    Completed,
    /// Left early. `listened_ms` / `duration_ms` decide how strong.
    Skipped { listened_ms: u64, duration_ms: u64, from_radio: bool },
    Liked,
    /// Completed again within 30 days.
    Replayed,
    /// Added to the queue by hand.
    Queued,
    /// "Not interested" on a recommendation.
    Dismissed,
    /// A recommendation removed from the queue.
    Removed,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Entry {
    /// Value at time `t`.
    pub v: f32,
    pub t: i64,
    /// Skips in a row without a completion in between (escalates artist skips).
    #[serde(default)]
    pub streak: u8,
}

fn decay(e: &Entry, now: i64) -> f32 {
    let days = ((now - e.t).max(0) as f64) / 86400.0;
    (e.v as f64 * 0.5f64.powf(days / HALF_LIFE_DAYS)) as f32
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Taste {
    pub artists: HashMap<String, Entry>,
    pub tracks: HashMap<String, Entry>,
    /// Signals applied since the last save.
    #[serde(skip)]
    pub dirty: u32,
}

pub fn artist_key(name: &str) -> String {
    aqua_core::matching::normalize(name)
}

impl Taste {
    fn path() -> std::path::PathBuf {
        aqua_core::storage::data_dir().join("discovery-taste.json")
    }
    pub fn load() -> Taste {
        std::fs::read(Self::path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }
    pub fn save(&mut self) {
        if let Ok(b) = serde_json::to_vec(self) {
            let _ = aqua_core::storage::atomic_write(&Self::path(), &b);
        }
        self.dirty = 0;
    }
    /// "Reset learned preferences".
    pub fn reset(&mut self) {
        self.artists.clear();
        self.tracks.clear();
        self.dirty = 0;
        let _ = std::fs::remove_file(Self::path());
    }

    fn bump(map: &mut HashMap<String, Entry>, k: String, dv: f32, now: i64, skip: Option<bool>) {
        if k.is_empty() || dv == 0.0 {
            return;
        }
        let e = map.entry(k).or_default();
        let v = decay(e, now) + dv;
        e.v = v.clamp(-12.0, 12.0);
        e.t = now;
        match skip {
            Some(true) => e.streak = e.streak.saturating_add(1),
            Some(false) => e.streak = 0,
            None => {}
        }
    }

    /// Apply one signal for `t`. Returns false when the signal was ignored.
    pub fn apply(&mut self, t: &Track, s: Signal, now: i64) -> bool {
        let Some(artist) = t.artists.first() else { return false };
        let ak = artist_key(artist);
        let tk = track_ident(t);
        let (dt, da, skip) = match s {
            Signal::Completed => (0.6, 0.35, Some(false)),
            Signal::Replayed => (1.2, 0.5, Some(false)),
            Signal::Liked => (3.0, 1.5, Some(false)),
            Signal::Queued => (1.0, 0.5, None),
            Signal::Dismissed => (-6.0, -1.5, None),
            Signal::Removed => (-1.5, -0.5, None),
            Signal::Skipped { listened_ms, duration_ms, from_radio } => {
                if listened_ms < 1000 {
                    return false; // double-press / mis-click
                }
                let frac = if duration_ms > 0 { listened_ms as f32 / duration_ms as f32 } else { 0.5 };
                let early = listened_ms < 30_000 || frac < 0.25;
                let base = if early { 1.0 } else { 0.4 };
                // a skip of something the user picked themselves says less
                let base = if from_radio { base } else { base * 0.5 };
                // repeated skips of one artist escalate: ×0.5, ×1, ×1.5, ×2
                let streak = self.artists.get(&ak).map(|e| e.streak).unwrap_or(0) as f32;
                let artist_w = 0.5 * (1.0 + streak).min(4.0);
                (-1.2 * base, -0.6 * base * artist_w, Some(true))
            }
        };
        Self::bump(&mut self.tracks, tk, dt, now, None);
        Self::bump(&mut self.artists, ak, da, now, skip);
        self.dirty += 1;
        self.prune(now);
        true
    }

    fn prune(&mut self, now: i64) {
        for (map, max) in [(&mut self.artists, MAX_ARTISTS), (&mut self.tracks, MAX_TRACKS)] {
            if map.len() <= max {
                continue;
            }
            // drop the weakest (closest to neutral after decay)
            let mut v: Vec<(String, f32)> = map.iter().map(|(k, e)| (k.clone(), decay(e, now).abs())).collect();
            v.sort_by(|a, b| a.1.total_cmp(&b.1));
            for (k, _) in v.into_iter().take(map.len() - max * 9 / 10) {
                map.remove(&k);
            }
        }
    }

    pub fn artist_value(&self, artist: &str, now: i64) -> f32 {
        self.artists.get(&artist_key(artist)).map(|e| decay(e, now)).unwrap_or(0.0)
    }
    pub fn track_value(&self, artist: &str, title: &str, now: i64) -> f32 {
        self.tracks.get(&ident(artist, title)).map(|e| decay(e, now)).unwrap_or(0.0)
    }

    /// Bounded ranking multiplier from what was learned about this track and artist.
    pub fn factor(&self, artist: &str, title: &str, now: i64) -> f32 {
        let v = self.track_value(artist, title, now) + 0.7 * self.artist_value(artist, now);
        1.0 + 0.45 * (v / 3.0).tanh()
    }

    pub fn blocked(&self, artist: &str, title: &str, now: i64, seed_artist: &str) -> bool {
        self.track_value(artist, title, now) <= BLOCK_TRACK || (self.artist_value(artist, now) <= BLOCK_ARTIST && artist_key(artist) != artist_key(seed_artist))
    }

    /// Short explanation of a learned effect (only when it actually matters).
    pub fn reason(&self, artist: &str, title: &str, now: i64) -> Option<String> {
        let a = self.artist_value(artist, now);
        let t = self.track_value(artist, title, now);
        if t >= 1.5 {
            Some("You've liked or replayed this song".into())
        } else if a >= 1.5 {
            Some(format!("You often listen to {artist} all the way through"))
        } else {
            None
        }
    }

    pub fn len(&self) -> (usize, usize) {
        (self.artists.len(), self.tracks.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tr(a: &str, t: &str) -> Track {
        Track { title: t.into(), artists: vec![a.into()], duration_ms: 200_000, ..Default::default() }
    }
    const NOW: i64 = 1_800_000_000;

    #[test]
    fn positive_and_negative_signals_move_the_factor() {
        let mut m = Taste::default();
        let a = tr("Alpha", "One");
        assert_eq!(m.factor("Alpha", "One", NOW), 1.0);
        m.apply(&a, Signal::Completed, NOW);
        m.apply(&a, Signal::Liked, NOW);
        assert!(m.factor("Alpha", "One", NOW) > 1.2);
        assert!(m.factor("Alpha", "Other song", NOW) > 1.0, "artist affinity carries over");
        let b = tr("Beta", "Two");
        m.apply(&b, Signal::Dismissed, NOW);
        assert!(m.factor("Beta", "Two", NOW) < 0.7);
        assert!(m.blocked("Beta", "Two", NOW, "Seed"), "dismissed songs never come back");
        assert!(!m.blocked("Beta", "Three", NOW, "Seed"), "one dismissal doesn't ban the artist");
        // factors stay bounded
        for _ in 0..50 {
            m.apply(&a, Signal::Liked, NOW);
        }
        assert!(m.factor("Alpha", "One", NOW) <= 1.45 + 1e-6);
    }

    #[test]
    fn accidental_skips_are_tolerated_repeated_ones_escalate() {
        let mut m = Taste::default();
        let skip = |l| Signal::Skipped { listened_ms: l, duration_ms: 200_000, from_radio: true };
        assert!(!m.apply(&tr("C", "x"), skip(400), NOW), "sub-second skip ignored");
        m.apply(&tr("C", "x"), skip(5_000), NOW);
        let one = m.artist_value("C", NOW);
        assert!(one < 0.0 && one > -0.5, "a single skip is mild: {one}");
        m.apply(&tr("C", "y"), skip(5_000), NOW);
        m.apply(&tr("C", "z"), skip(5_000), NOW);
        m.apply(&tr("C", "w"), skip(5_000), NOW);
        m.apply(&tr("C", "v"), skip(5_000), NOW);
        assert!(m.artist_value("C", NOW) < one * 5.0, "streak escalates beyond linear");
        assert!(m.blocked("C", "new", NOW, "Seed"), "an artist skipped over and over stops being recommended");
        assert!(!m.blocked("C", "new", NOW, "C"), "...except when it's the seed's own artist");
        // a late skip counts less than an early one; a completion resets the streak
        let mut n = Taste::default();
        n.apply(&tr("D", "a"), skip(150_000), NOW);
        let mut e = Taste::default();
        e.apply(&tr("D", "a"), skip(10_000), NOW);
        assert!(n.track_value("D", "a", NOW) > e.track_value("D", "a", NOW));
        m.apply(&tr("C", "u"), Signal::Completed, NOW);
        assert_eq!(m.artists[&artist_key("C")].streak, 0);
    }

    #[test]
    fn values_decay_and_storage_is_bounded() {
        let mut m = Taste::default();
        m.apply(&tr("E", "a"), Signal::Liked, NOW);
        let v0 = m.artist_value("E", NOW);
        let later = NOW + (HALF_LIFE_DAYS * 86400.0) as i64;
        assert!((m.artist_value("E", later) - v0 / 2.0).abs() < 1e-3, "half-life");
        for i in 0..(MAX_TRACKS + 200) {
            m.apply(&tr(&format!("A{i}"), "t"), Signal::Completed, NOW);
        }
        assert!(m.tracks.len() <= MAX_TRACKS && m.artists.len() <= MAX_ARTISTS);
        let json = serde_json::to_vec(&m).unwrap();
        assert!(json.len() < 400_000, "{} bytes", json.len());
        m.reset();
        assert_eq!(m.len(), (0, 0));
    }
}
