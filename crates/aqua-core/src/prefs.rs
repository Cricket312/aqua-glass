//! Portable user preferences that are worth sharing between devices
//! (Discovery Radio). Device-specific settings (audio device, window layout,
//! Windows integrations) are *not* here; see `crate::sync::SettingsState`.

use serde::{Deserialize, Serialize};

/// Discovery strength from settings saved before 0.13 (four fixed modes).
/// Still read so old settings migrate; never written any more.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Strength {
    Familiar,
    #[default]
    Balanced,
    Adventurous,
    DeepDiscovery,
}

impl Strength {
    /// The equivalent position of the 0–100 % Discovery Strength slider.
    pub fn percent(self) -> u8 {
        match self {
            Strength::Familiar => 10,
            Strength::Balanced => 50,
            Strength::Adventurous => 75,
            Strength::DeepDiscovery => 95,
        }
    }
}

/// What the Discovery Strength slider means at a given position.
pub fn strength_label(pct: u8) -> &'static str {
    match pct {
        0..=12 => "Familiar — the closest matches, artists you already know",
        13..=37 => "Mostly familiar, with an occasional discovery",
        38..=62 => "Balanced — familiar and new in equal measure",
        63..=87 => "Unfamiliar but similar artists",
        _ => "Deep cuts — obscure and adjacent, still connected to the seed",
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum RadioProvider {
    /// (`"YouTube"` from settings saved before 0.6 loads as Automatic.)
    #[default]
    #[serde(alias = "YouTube")]
    Automatic,
    Spotify,
    Local,
}

impl RadioProvider {
    pub fn label(self) -> &'static str {
        match self {
            RadioProvider::Automatic => "Automatic",
            RadioProvider::Spotify => "Spotify",
            RadioProvider::Local => "Local files",
        }
    }
}

/// Discovery Radio preferences as the user sets them (no secrets: the optional
/// Last.fm API key stays in the device's secret store; learned preferences stay
/// in `discovery-taste.json` on the device and are never part of these).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RadioPrefs {
    pub enabled: bool,
    /// Playing a song from search starts radio automatically.
    pub start_from_search: bool,
    pub start_from_artist: bool,
    pub start_from_album: bool,
    /// Pre-0.13 setting, read for migration only (see `strength_pct`).
    #[serde(skip_serializing)]
    pub strength: Strength,
    /// Discovery Strength 0–100 % (None = not set yet: derived from `strength`).
    pub discovery_strength: Option<u8>,
    /// Recommendations to keep queued (default 15).
    pub target: usize,
    /// Refill when this many remain (default 5).
    pub threshold: usize,
    pub provider: RadioProvider,
    pub endless: bool,
    pub prefer_unheard: bool,
    pub avoid_recent: bool,
    pub avoid_duplicates: bool,
    pub allow_repeat_artists: bool,
    pub learn: bool,
    pub stay_close: bool,
    /// Favour artists with fewer ListenBrainz listeners.
    pub lesser_known: bool,
    /// Keep recommendations within the seed's genres (tag overlap).
    pub keep_genre: bool,
    /// Use Last.fm as an additional similarity source when a key is configured.
    pub use_lastfm: bool,
    /// How long ListenBrainz / MusicBrainz answers and recommendations are cached.
    pub cache_days: u32,
}

impl RadioPrefs {
    pub fn strength_pct(&self) -> u8 {
        self.discovery_strength.unwrap_or(self.strength.percent()).min(100)
    }
}

impl Default for RadioPrefs {
    fn default() -> Self {
        RadioPrefs {
            enabled: true,
            start_from_search: true,
            start_from_artist: false,
            start_from_album: false,
            strength: Strength::Balanced,
            discovery_strength: None,
            target: 15,
            threshold: 5,
            provider: RadioProvider::Automatic,
            endless: true,
            prefer_unheard: true,
            avoid_recent: true,
            avoid_duplicates: true,
            allow_repeat_artists: false,
            learn: true,
            stay_close: false,
            lesser_known: false,
            keep_genre: true,
            use_lastfm: true,
            cache_days: 7,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_strength_settings_migrate_to_the_slider() {
        // settings JSON as written by 0.12
        let old = r#"{"enabled":true,"strength":"DeepDiscovery","target":20,"threshold":4,"provider":"Spotify","learn":false}"#;
        let p: RadioPrefs = serde_json::from_str(old).unwrap();
        assert_eq!(p.strength_pct(), 95);
        assert_eq!((p.target, p.threshold, p.learn), (20, 4, false), "other settings kept");
        assert!(p.keep_genre && p.cache_days == 7, "new settings get defaults");
        // once saved, the new value wins and the old field is not written again
        let mut p2 = p.clone();
        p2.discovery_strength = Some(30);
        let json = serde_json::to_string(&p2).unwrap();
        assert!(!json.contains("DeepDiscovery"), "{json}");
        let back: RadioPrefs = serde_json::from_str(&json).unwrap();
        assert_eq!(back.strength_pct(), 30);
        assert_eq!(RadioPrefs::default().strength_pct(), 50);
        let fam: RadioPrefs = serde_json::from_str(r#"{"strength":"Familiar"}"#).unwrap();
        assert_eq!(fam.strength_pct(), 10);
    }
}
