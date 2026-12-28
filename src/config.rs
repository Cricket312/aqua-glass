//! Persistent configuration (TOML), versioning/migration, import/export, profiles.
//!
//! Secrets are never stored here: tokens live in the Windows Credential Manager
//! (see `security`). Exported settings therefore never contain credentials.

use crate::features::{self, Preset};
pub use aqua_core::model::{ProviderKind, RepeatMode};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub const CONFIG_VERSION: u32 = 3;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct General {
    pub last_settings_category: String,
    pub window_pos: Option<[f32; 2]>,
    pub window_size: Option<[f32; 2]>,
    pub ui_scale: f32,
    pub sidebar_width: f32,
    pub sidebar_collapsed: bool,
    pub right_panel: RightPanel,
    /// Landscape (sidebar + panels) or portrait (single column) layout.
    pub layout_mode: LayoutMode,
    /// Portrait: which tab under the player is open (kept across restarts).
    pub portrait_tab: PortraitTab,
    /// Window size to return to when leaving a forced portrait window.
    pub landscape_size: Option<[f32; 2]>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum LayoutMode {
    /// Portrait when the window is narrow and tall, landscape otherwise.
    #[default]
    Auto,
    Landscape,
    Portrait,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum PortraitTab {
    #[default]
    Queue,
    Lyrics,
    Discover,
}
impl Default for General {
    fn default() -> Self {
        Self {
            last_settings_category: "General".into(),
            window_pos: None,
            window_size: None,
            ui_scale: 1.0,
            sidebar_width: 220.0,
            sidebar_collapsed: false,
            right_panel: RightPanel::Closed,
            layout_mode: LayoutMode::Auto,
            portrait_tab: PortraitTab::Queue,
            landscape_size: None,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Appearance {
    pub theme: String,
    pub font_path: String,
    pub player_bar_layout: PlayerBarLayout,
    pub player_bar_height: f32,
}
impl Default for Appearance {
    fn default() -> Self {
        Self {
            theme: crate::theme::DEFAULT_THEME.into(),
            font_path: default_font_path(),
            player_bar_layout: PlayerBarLayout::Classic,
            player_bar_height: 84.0,
        }
    }
}

fn default_font_path() -> String {
    if cfg!(windows) {
        r"C:\Windows\Fonts\segoeui.ttf".into()
    } else {
        String::new()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum PlayerBarLayout {
    #[default]
    Classic,
    Centered,
    Compact,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum BgScale {
    #[default]
    Fill,
    Fit,
    Stretch,
    Center,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Background {
    pub image_path: String,
    pub blur_radius: f32,
    pub dim: f32,
    pub opacity: f32,
    pub anim_speed: f32,
    pub anim_fps: u32,
    pub transition_ms: u32,
    pub scale: BgScale,
    pub parallax_px: f32,
}
impl Default for Background {
    fn default() -> Self {
        Self {
            image_path: String::new(),
            blur_radius: 24.0,
            dim: 0.55,
            opacity: 0.6,
            anim_speed: 1.0,
            anim_fps: 30,
            transition_ms: 600,
            scale: BgScale::Fill,
            parallax_px: 12.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Quality {
    Low96,
    #[default]
    Normal160,
    High320,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Playback {
    pub preferred_provider: ProviderKind,
    pub ask_when_both: bool,
    pub volume: f32,
    pub muted: bool,
    pub shuffle: bool,
    pub repeat: RepeatMode,
    pub quality: Quality,
    pub fade_ms: u32,
    pub seek_step_s: u32,
    pub volume_step: f32,
}
impl Default for Playback {
    fn default() -> Self {
        Self {
            preferred_provider: ProviderKind::Spotify,
            ask_when_both: true,
            volume: 0.7,
            muted: false,
            shuffle: false,
            repeat: RepeatMode::Off,
            quality: Quality::Normal160,
            fade_ms: 150,
            seek_step_s: 10,
            volume_step: 0.05,
        }
    }
}

pub const EQ_FREQS: [f32; 10] = [31.0, 62.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0];

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Audio {
    /// Output device name; empty = system default.
    pub device: String,
    pub eq_gains_db: [f32; 10],
    pub eq_preset: String,
    pub bass_db: f32,
    /// -1 (left) .. 1 (right)
    pub balance: f32,
    pub buffer_ms: u32,
    pub preamp_db: f32,
    /// Show the one-time note about the line 0.7.3–0.8 added to Equalizer APO's
    /// config.txt (set when a config that used the Equalizer APO engine is loaded).
    pub apo_leftover_notice: bool,
    /// ≤ 0.8 "eq_engine" ("AquaGlass" / "EqualizerApo"): read once for the
    /// migration above, never written again.
    #[serde(rename = "eq_engine", skip_serializing)]
    pub legacy_eq_engine: Option<String>,
}

impl Default for Audio {
    fn default() -> Self {
        Self {
            device: String::new(),
            eq_gains_db: [0.0; 10],
            eq_preset: "Flat".into(),
            bass_db: 6.0,
            balance: 0.0,
            buffer_ms: 500,
            preamp_db: 0.0,
            apo_leftover_notice: false,
            legacy_eq_engine: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Align {
    Left,
    #[default]
    Center,
    Right,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct LyricsCfg {
    pub font_size: f32,
    pub bold_current: bool,
    pub color: [u8; 3],
    pub highlight: [u8; 3],
    pub align: Align,
    pub line_spacing: f32,
    pub bg_opacity: f32,
    pub offset_ms: i32,
}
impl Default for LyricsCfg {
    fn default() -> Self {
        Self {
            font_size: 22.0,
            bold_current: true,
            color: [150, 170, 185],
            highlight: [94, 234, 212],
            align: Align::Center,
            line_spacing: 10.0,
            bg_opacity: 0.0,
            offset_ms: 0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum VisMode {
    #[default]
    Bars,
    Waveform,
    Circular,
    Minimal,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct VisCfg {
    pub mode: VisMode,
    pub fps: u32,
    pub sensitivity: f32,
    pub smoothing: f32,
    pub bars: usize,
    pub height: f32,
    pub color_a: [u8; 3],
    pub color_b: [u8; 3],
}
impl Default for VisCfg {
    fn default() -> Self {
        Self {
            mode: VisMode::Bars,
            fps: 30,
            sensitivity: 1.0,
            smoothing: 0.6,
            bars: 48,
            height: 140.0,
            color_a: [34, 211, 238],
            color_b: [59, 130, 246],
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct MiniCfg {
    pub pos: Option<[f32; 2]>,
    pub size: [f32; 2],
    pub opacity: f32,
    pub layout: MiniLayout,
}
impl Default for MiniCfg {
    fn default() -> Self {
        Self { pos: None, size: [360.0, 120.0], opacity: 0.95, layout: MiniLayout::Horizontal }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum MiniLayout {
    #[default]
    Horizontal,
    Square,
    Compact,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct OverlayCfg {
    pub pos: [f32; 2],
    pub size: [f32; 2],
    pub opacity: f32,
    pub font_size: f32,
    pub always_on_top: bool,
}
impl Default for OverlayCfg {
    fn default() -> Self {
        Self { pos: [40.0, 40.0], size: [460.0, 110.0], opacity: 0.8, font_size: 18.0, always_on_top: true }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct ServicesCfg {
    pub spotify_enabled: bool,
    pub local_enabled: bool,
    /// Optional own Spotify Developer client id for Web API calls.
    pub spotify_client_id: String,
    pub spotify_redirect_port: u16,
    pub local_folders: Vec<String>,
    /// Which program plays Spotify audio.
    pub spotify_backend: SpotifyBackend,
    /// Full path to soloist.exe (downloaded by the user from Spotify; never bundled).
    pub soloist_path: String,
    /// Spotify Connect device name Soloist announces.
    pub soloist_device_name: String,
    /// Aqua Glass starts Soloist when needed and stops it on exit. Off = connect to a
    /// Soloist you run yourself (its data folder must be the one below).
    pub soloist_manage: bool,
    /// Soloist data folder (device identity + stored Spotify Connect session).
    /// Empty = `<Aqua Glass data>\soloist`.
    pub soloist_data_dir: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum SpotifyBackend {
    /// Spotify's official headless client (separate process, local WebSocket API).
    #[default]
    Soloist,
    /// Built-in librespot (open-source; Spotify refuses audio keys for many accounts).
    Librespot,
}

impl SpotifyBackend {
    pub fn label(self) -> &'static str {
        match self {
            SpotifyBackend::Soloist => "Spotify Soloist (official, recommended)",
            SpotifyBackend::Librespot => "Built-in librespot (unofficial)",
        }
    }
}
impl Default for ServicesCfg {
    fn default() -> Self {
        Self {
            spotify_enabled: true,
            local_enabled: true,
            spotify_client_id: String::new(),
            spotify_redirect_port: 8898,
            local_folders: Vec::new(),
            spotify_backend: SpotifyBackend::Soloist,
            soloist_path: String::new(),
            soloist_device_name: "Aqua Glass".into(),
            soloist_manage: true,
            soloist_data_dir: String::new(),
        }
    }
}


#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct SyncCfg {
    pub interval_min: u32,
    pub include_followed_playlists: bool,
}
impl Default for SyncCfg {
    fn default() -> Self {
        Self { interval_min: 60, include_followed_playlists: true }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct PerfCfg {
    pub ram_target_mb: u32,
    pub artwork_max_px: u32,
    pub artwork_cache_mb: u32,
    pub idle_fps_cap: u32,
}
impl Default for PerfCfg {
    fn default() -> Self {
        Self { ram_target_mb: 200, artwork_max_px: 300, artwork_cache_mb: 24, idle_fps_cap: 30 }
    }
}

/// Tidepool integration (Settings › Audio › Tidepool). The connection itself is
/// the "tidepool" feature (off by default).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
#[serde(default)]
pub struct TidepoolCfg {
    /// Play into the Aqua Glass cable (and move Spotify Soloist there).
    pub route_audio: bool,
    /// Apply the EQ, bass boost, pre-amp and balance in Tidepool's Aqua Glass
    /// channel instead of Aqua Glass (then they reach Spotify Soloist too).
    pub process_dsp: bool,
    /// The output device to go back to when Aqua Glass stops playing into the cable.
    pub previous_device: String,
}

/// Essential Mode (Settings › Performance › Essential Mode). Being *in* Essential
/// Mode is runtime state only — it never changes these or any other saved settings.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct EssentialCfg {
    /// Enter automatically after this long without using the Aqua Glass window.
    pub auto_idle: bool,
    pub idle_minutes: u32,
    /// Enter automatically when the window is minimized.
    pub auto_minimized: bool,
    /// On exit, restore the previous window size, position and layout.
    pub restore_layout: bool,
    pub always_on_top: bool,
    /// Reopen Essential Mode at the size it had last time.
    pub remember_size: bool,
    pub size: [f32; 2],
}
impl Default for EssentialCfg {
    fn default() -> Self {
        Self { auto_idle: false, idle_minutes: 10, auto_minimized: false, restore_layout: true, always_on_top: false, remember_size: true, size: [520.0, 150.0] }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum RightPanel {
    #[default]
    Closed,
    Queue,
    /// Discovery Radio tab.
    Radio,
    Lyrics,
    Info,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct RadioCfg {
    /// Pre-0.13 four-step setting: read to migrate, never written.
    #[serde(skip_serializing)]
    pub strength: crate::radio::Strength,
    /// Discovery Strength 0–100 % (None until set: derived from `strength`).
    pub discovery_strength: Option<u8>,
    pub target: usize,
    pub threshold: usize,
    pub provider: crate::radio::RadioProvider,
    /// Days ListenBrainz / MusicBrainz answers and recommendations stay cached.
    pub cache_days: u32,
}
impl Default for RadioCfg {
    fn default() -> Self {
        RadioCfg { strength: crate::radio::Strength::Balanced, discovery_strength: None, target: 15, threshold: 5, provider: crate::radio::RadioProvider::Automatic, cache_days: 7 }
    }
}
impl RadioCfg {
    pub fn strength_pct(&self) -> u8 {
        self.discovery_strength.unwrap_or(self.strength.percent()).min(100)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Config {
    pub version: u32,
    pub preset: Preset,
    pub features: BTreeMap<String, bool>,
    /// Saved by "Disable All Visual Customizations" so it can be restored.
    pub saved_visual_profile: Option<BTreeMap<String, bool>>,
    pub user_presets: BTreeMap<String, BTreeMap<String, bool>>,
    pub general: General,
    pub appearance: Appearance,
    pub background: Background,
    pub playback: Playback,
    pub audio: Audio,
    pub lyrics: LyricsCfg,
    pub visualizer: VisCfg,
    pub mini: MiniCfg,
    pub overlay: OverlayCfg,
    pub services: ServicesCfg,
    pub sync: SyncCfg,
    pub perf: PerfCfg,
    pub essential: EssentialCfg,
    pub tidepool: TidepoolCfg,
    pub radio: RadioCfg,
    pub shortcuts: BTreeMap<String, String>,
}

impl Default for Config {
    fn default() -> Self {
        let mut c = Config {
            version: CONFIG_VERSION,
            preset: Preset::Balanced,
            features: BTreeMap::new(),
            saved_visual_profile: None,
            user_presets: BTreeMap::new(),
            general: General::default(),
            appearance: Appearance::default(),
            background: Background::default(),
            playback: Playback::default(),
            audio: Audio::default(),
            lyrics: LyricsCfg::default(),
            visualizer: VisCfg::default(),
            mini: MiniCfg::default(),
            overlay: OverlayCfg::default(),
            services: ServicesCfg::default(),
            sync: SyncCfg::default(),
            perf: PerfCfg::default(),
            radio: RadioCfg::default(),
            shortcuts: crate::shortcuts::default_bindings(),
            essential: EssentialCfg::default(),
            tidepool: TidepoolCfg::default(),
        };
        c.fill_missing_features();
        c
    }
}

impl Config {
    /// The portable Discovery Radio preferences (shared model in `aqua_core::prefs`).
    pub fn radio_prefs(&self) -> aqua_core::prefs::RadioPrefs {
        aqua_core::prefs::RadioPrefs {
            enabled: self.on("similarity_radio"),
            start_from_search: self.on("radio_from_search"),
            start_from_artist: self.on("radio_from_artist"),
            start_from_album: self.on("radio_from_album"),
            strength: self.radio.strength,
            discovery_strength: Some(self.radio.strength_pct()),
            target: self.radio.target,
            threshold: self.radio.threshold,
            provider: self.radio.provider,
            endless: self.on("radio_endless"),
            prefer_unheard: self.on("radio_prefer_unheard"),
            avoid_recent: self.on("radio_avoid_recent"),
            avoid_duplicates: true,
            allow_repeat_artists: self.on("radio_repeat_artists"),
            learn: self.on("radio_learn"),
            stay_close: self.on("radio_stay_close"),
            lesser_known: self.on("radio_lesser_known"),
            keep_genre: self.on("radio_keep_genre"),
            use_lastfm: self.on("radio_lastfm"),
            cache_days: self.radio.cache_days,
        }
    }

    /// Apply portable radio preferences (e.g. received from another device).
    pub fn set_radio_prefs(&mut self, p: &aqua_core::prefs::RadioPrefs) {
        for (id, on) in [
            ("similarity_radio", p.enabled),
            ("radio_from_search", p.start_from_search),
            ("radio_from_artist", p.start_from_artist),
            ("radio_from_album", p.start_from_album),
            ("radio_endless", p.endless),
            ("radio_prefer_unheard", p.prefer_unheard),
            ("radio_avoid_recent", p.avoid_recent),
            ("radio_repeat_artists", p.allow_repeat_artists),
            ("radio_learn", p.learn),
            ("radio_stay_close", p.stay_close),
            ("radio_lesser_known", p.lesser_known),
            ("radio_keep_genre", p.keep_genre),
            ("radio_lastfm", p.use_lastfm),
        ] {
            self.set(id, on);
        }
        self.radio.discovery_strength = Some(p.strength_pct());
        self.radio.cache_days = p.cache_days.clamp(1, 90);
        self.radio.target = p.target;
        self.radio.threshold = p.threshold;
        self.radio.provider = p.provider;
        self.sanitize();
    }

    pub fn path() -> PathBuf {
        crate::util::data_dir().join("settings.toml")
    }

    /// Load from disk; invalid or outdated files are migrated or replaced by defaults
    /// (the broken file is kept as `settings.toml.bad` for inspection).
    pub fn load() -> (Config, Option<String>) {
        let path = Self::path();
        match std::fs::read_to_string(&path) {
            Ok(s) => match Self::from_toml_str(&s) {
                Ok(c) => (c, None),
                Err(e) => {
                    let _ = std::fs::copy(&path, path.with_extension("toml.bad"));
                    (Config::default(), Some(format!("Settings file was invalid and has been reset ({e}). A copy was kept as settings.toml.bad.")))
                }
            },
            Err(_) => (Config::default(), None),
        }
    }

    pub fn from_toml_str(s: &str) -> anyhow::Result<Config> {
        let mut raw: toml::Value = toml::from_str(s)?;
        migrate(&mut raw);
        let mut c: Config = raw.try_into()?;
        c.version = CONFIG_VERSION;
        // 0.9: Equalizer APO engine removed — same EQ settings, now processed natively
        if c.audio.legacy_eq_engine.take().as_deref() == Some("EqualizerApo") {
            c.audio.apo_leftover_notice = true;
        }
        c.fill_missing_features();
        c.sanitize();
        Ok(c)
    }

    pub fn to_toml_string(&self) -> String {
        toml::to_string_pretty(self).unwrap_or_default()
    }

    pub fn save(&self) -> std::io::Result<()> {
        crate::util::atomic_write(&Self::path(), self.to_toml_string().as_bytes())
    }

    pub fn export_to(&self, path: &Path) -> std::io::Result<()> {
        // Config holds no secrets by construction; export is the same document.
        crate::util::atomic_write(path, self.to_toml_string().as_bytes())
    }

    pub fn import_from(path: &Path) -> anyhow::Result<Config> {
        let s = std::fs::read_to_string(path)?;
        Self::from_toml_str(&s)
    }

    pub fn fill_missing_features(&mut self) {
        for f in features::FEATURES {
            self.features.entry(f.id.to_string()).or_insert(f.default_value());
        }
        // Drop ids that no longer exist.
        self.features.retain(|k, _| features::get(k).is_some());
        for (k, v) in crate::shortcuts::default_bindings() {
            self.shortcuts.entry(k).or_insert(v);
        }
    }

    /// Clamp values so hand-edited files can't break the app.
    pub fn sanitize(&mut self) {
        let p = &mut self.playback;
        p.volume = p.volume.clamp(0.0, 1.0);
        p.volume_step = p.volume_step.clamp(0.01, 0.25);
        p.seek_step_s = p.seek_step_s.clamp(1, 120);
        p.fade_ms = p.fade_ms.min(3000);
        let a = &mut self.audio;
        for g in a.eq_gains_db.iter_mut() {
            *g = if g.is_finite() { g.clamp(-12.0, 12.0) } else { 0.0 };
        }
        a.bass_db = a.bass_db.clamp(0.0, 15.0);
        a.balance = a.balance.clamp(-1.0, 1.0);
        a.buffer_ms = a.buffer_ms.clamp(100, 3000);
        a.preamp_db = a.preamp_db.clamp(-12.0, 6.0);
        let e = &mut self.essential;
        e.idle_minutes = e.idle_minutes.clamp(1, 240);
        e.size = [if e.size[0].is_finite() { e.size[0].clamp(280.0, 1600.0) } else { 520.0 }, if e.size[1].is_finite() { e.size[1].clamp(96.0, 900.0) } else { 150.0 }];
        let v = &mut self.visualizer;
        v.fps = v.fps.clamp(5, 144);
        v.bars = v.bars.clamp(8, 128);
        v.smoothing = v.smoothing.clamp(0.0, 0.95);
        let pf = &mut self.perf;
        pf.ram_target_mb = pf.ram_target_mb.clamp(50, 4096);
        pf.artwork_max_px = pf.artwork_max_px.clamp(64, 1024);
        pf.artwork_cache_mb = pf.artwork_cache_mb.clamp(2, 512);
        pf.idle_fps_cap = pf.idle_fps_cap.clamp(5, 240);
        self.background.dim = self.background.dim.clamp(0.0, 1.0);
        self.background.opacity = self.background.opacity.clamp(0.0, 1.0);
        self.background.blur_radius = self.background.blur_radius.clamp(0.0, 80.0);
        self.background.anim_fps = self.background.anim_fps.clamp(5, 60);
        self.general.ui_scale = self.general.ui_scale.clamp(0.6, 2.5);
        self.general.sidebar_width = self.general.sidebar_width.clamp(150.0, 400.0);
        self.mini.opacity = self.mini.opacity.clamp(0.2, 1.0);
        self.overlay.opacity = self.overlay.opacity.clamp(0.1, 1.0);
        self.sync.interval_min = self.sync.interval_min.clamp(15, 24 * 60);
        if self.playback.preferred_provider == ProviderKind::YouTube {
            self.playback.preferred_provider = ProviderKind::Spotify; // YouTube Music was removed in 0.6
        }
        self.radio.target = self.radio.target.clamp(5, 50);
        self.radio.threshold = self.radio.threshold.clamp(1, self.radio.target.saturating_sub(1).max(1));
    }

    /// Raw toggle value.
    pub fn on(&self, id: &str) -> bool {
        self.features.get(id).copied().unwrap_or(false)
    }

    /// Toggle value with dependencies taken into account (what subsystems should use).
    pub fn active(&self, id: &str) -> bool {
        match features::get(id) {
            Some(f) => self.on(id) && f.deps.iter().all(|d| self.active(d)),
            None => false,
        }
    }

    pub fn set(&mut self, id: &str, v: bool) {
        if let Some(e) = self.features.get_mut(id) {
            if *e != v {
                *e = v;
                self.preset = Preset::Custom;
            }
        }
    }

    pub fn apply_preset(&mut self, p: Preset) {
        for f in features::FEATURES {
            if let Some(v) = f.preset_value(p) {
                self.features.insert(f.id.to_string(), v);
            }
        }
        self.preset = p;
    }

    pub fn apply_user_preset(&mut self, name: &str) -> bool {
        let Some(map) = self.user_presets.get(name).cloned() else { return false };
        for (k, v) in map {
            if features::get(&k).is_some() {
                self.features.insert(k, v);
            }
        }
        self.preset = Preset::Custom;
        true
    }

    /// Disable all visual customizations, remembering the previous state.
    /// Playback, accounts, library and playback preferences are untouched.
    pub fn disable_all_visual(&mut self) {
        let snapshot: BTreeMap<String, bool> = features::FEATURES
            .iter()
            .filter(|f| f.visual)
            .map(|f| (f.id.to_string(), self.on(f.id)))
            .collect();
        if snapshot.values().any(|v| *v) {
            self.saved_visual_profile = Some(snapshot);
        }
        for f in features::FEATURES.iter().filter(|f| f.visual) {
            self.features.insert(f.id.to_string(), false);
        }
        self.preset = Preset::Custom;
    }

    pub fn restore_visual(&mut self) -> bool {
        match self.saved_visual_profile.take() {
            Some(map) => {
                for (k, v) in map {
                    self.features.insert(k, v);
                }
                self.preset = Preset::Custom;
                true
            }
            None => false,
        }
    }

    pub fn reset_feature(&mut self, id: &str) {
        if let Some(f) = features::get(id) {
            self.features.insert(id.into(), f.default_value());
        }
    }

    pub fn reset_category(&mut self, cat: features::Category) {
        for f in features::FEATURES.iter().filter(|f| f.category == cat) {
            self.features.insert(f.id.into(), f.default_value());
        }
        use features::Category as C;
        let d = Config::default();
        match cat {
            C::General => self.general = d.general,
            C::Appearance | C::Themes => self.appearance = d.appearance,
            C::Backgrounds => self.background = d.background,
            C::Audio => self.audio = d.audio,
            C::Lyrics => self.lyrics = d.lyrics,
            C::Visualizer => self.visualizer = d.visualizer,
            C::MiniPlayer => {
                self.mini = d.mini;
                self.overlay = d.overlay;
            }
            C::Shortcuts => self.shortcuts = d.shortcuts,
            C::Library => self.sync = d.sync,
            C::Playback => {
                self.playback = Playback { volume: self.playback.volume, ..d.playback };
                self.radio = d.radio;
            }
            C::Performance => self.perf = d.perf,
            // Account / service configuration is never reset implicitly.
            _ => {}
        }
    }
}

/// Step-wise migration of older config documents.
fn migrate(raw: &mut toml::Value) {
    let Some(tbl) = raw.as_table_mut() else { return };
    let v = tbl.get("version").and_then(|v| v.as_integer()).unwrap_or(1);
    if v < 2 {
        // v1 stored the RAM target at the top level as `ram_target`.
        if let Some(t) = tbl.remove("ram_target") {
            let perf = tbl
                .entry("perf")
                .or_insert_with(|| toml::Value::Table(Default::default()));
            if let Some(p) = perf.as_table_mut() {
                p.insert("ram_target_mb".into(), t);
            }
        }
        // v1 named the blurred background toggle `blur_background`.
        if let Some(f) = tbl.get_mut("features").and_then(|f| f.as_table_mut()) {
            if let Some(b) = f.remove("blur_background") {
                f.insert("bg_blur".into(), b);
            }
        }
    }
    if v < 3 {
        // 0.14 made the Comfy look the default. Settings still on the previous default
        // theme move to it once; every other choice (and later switching back) stays.
        if let Some(a) = tbl.get_mut("appearance").and_then(|a| a.as_table_mut()) {
            if a.get("theme").and_then(|t| t.as_str()) == Some("Aqua Glass Default") {
                a.insert("theme".into(), toml::Value::String(crate::theme::DEFAULT_THEME.into()));
            }
        }
    }
    tbl.insert("version".into(), toml::Value::Integer(CONFIG_VERSION as i64));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn previous_default_theme_moves_to_comfy_once() {
        let c = Config::from_toml_str("version = 2\n[appearance]\ntheme = \"Aqua Glass Default\"\n").unwrap();
        assert_eq!(c.appearance.theme, "Comfy");
        let c = Config::from_toml_str("version = 2\n[appearance]\ntheme = \"Rose Pine\"\n").unwrap();
        assert_eq!(c.appearance.theme, "Rose Pine", "a chosen theme stays");
        let c = Config::from_toml_str("version = 3\n[appearance]\ntheme = \"Aqua Glass Default\"\n").unwrap();
        assert_eq!(c.appearance.theme, "Aqua Glass Default", "switching back after the upgrade sticks");
    }

    #[test]
    fn roundtrip() {
        let mut c = Config::default();
        c.set("visualizer", true);
        c.perf.ram_target_mb = 150;
        let s = c.to_toml_string();
        let back = Config::from_toml_str(&s).unwrap();
        assert_eq!(back, c);
    }

    #[test]
    fn pre_06_youtube_settings_load_without_losing_anything_else() {
        let old = r#"
            version = 2
            [services]
            spotify_client_id = "abc"
            youtube_enabled = true
            youtube_client_id = "x.apps.googleusercontent.com"
            youtube_open_in = "YouTube"
            [playback]
            preferred_provider = "YouTube"
            fade_ms = 900
            [radio]
            provider = "YouTube"
            target = 20
        "#;
        let c = Config::from_toml_str(old).expect("old settings still load");
        assert_eq!(c.services.spotify_client_id, "abc");
        assert_eq!(c.playback.fade_ms, 900);
        assert_eq!(c.playback.preferred_provider, ProviderKind::Spotify);
        assert_eq!(c.radio.provider, crate::radio::RadioProvider::Automatic);
        assert_eq!(c.radio.target, 20);
        assert!(!c.to_toml_string().contains("youtube"));
    }

    #[test]
    fn pre_074_discord_settings_are_dropped_cleanly() {
        let old = "version = 2\n[services]\ndiscord_app_id = \"123\"\nspotify_client_id = \"keep\"\n[features]\ndiscord = true\ndiscord_title = true\nlyrics = true\n";
        let c = Config::from_toml_str(old).expect("loads");
        assert_eq!(c.services.spotify_client_id, "keep");
        assert!(c.on("lyrics"));
        let out = c.to_toml_string();
        assert!(!out.contains("discord"), "{out}");
    }

    /// 0.9 replaced the Equalizer APO engine with the built-in one: the EQ settings
    /// carry over untouched, the old APO options disappear, and people who used
    /// that engine get the one-time note about the line left in Equalizer APO.
    #[test]
    fn equalizer_apo_engine_settings_migrate_to_native_eq() {
        let old = "version = 2\n[audio]\neq_gains_db = [5.0, 4.0, 3.0, 1.5, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]\neq_preset = \"Bass\"\nbass_db = 9.0\npreamp_db = -4.5\nbalance = 0.2\neq_engine = \"EqualizerApo\"\napo_flat_on_exit = false\napo_only_while_playing = true\n[features]\neq = true\nbass_boost = true\n";
        let c = Config::from_toml_str(old).expect("loads");
        assert_eq!(c.audio.eq_gains_db, [5.0, 4.0, 3.0, 1.5, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
        assert_eq!(c.audio.eq_preset, "Bass");
        assert_eq!((c.audio.bass_db, c.audio.preamp_db, c.audio.balance), (9.0, -4.5, 0.2));
        assert!(c.on("eq") && c.on("bass_boost"));
        assert!(c.audio.apo_leftover_notice);
        let out = c.to_toml_string();
        assert!(!out.contains("eq_engine") && !out.contains("apo_flat") && !out.contains("only_while"), "{out}");
        // saved and loaded again: settings kept, note stays until dismissed
        let again = Config::from_toml_str(&out).unwrap();
        assert_eq!(again.audio, c.audio);
        // people who never used the Equalizer APO engine see nothing
        let plain = Config::from_toml_str("version = 2\n[audio]\neq_engine = \"AquaGlass\"\n").unwrap();
        assert!(!plain.audio.apo_leftover_notice);
    }

    /// Settings files from before 0.10 load with Essential Mode's defaults (automatic
    /// entry off) and gain its shortcut; out-of-range values are clamped.
    #[test]
    fn essential_mode_settings_default_off_and_migrate() {
        let old = "version = 2\n[shortcuts]\nplay_pause = \"Ctrl+Alt+P\"\n";
        let c = Config::from_toml_str(old).expect("loads");
        assert!(!c.essential.auto_idle && !c.essential.auto_minimized, "automatic entry is off by default");
        assert!(c.essential.restore_layout && c.essential.remember_size);
        assert_eq!(c.shortcuts.get("toggle_essential").map(String::as_str), Some("Ctrl+Shift+M"));
        assert_eq!(c.shortcuts.get("play_pause").map(String::as_str), Some("Ctrl+Alt+P"), "user bindings kept");
        let bad = "version = 2\n[essential]\nidle_minutes = 0\nsize = [10.0, 99999.0]\n";
        let c = Config::from_toml_str(bad).unwrap();
        assert_eq!(c.essential.idle_minutes, 1);
        assert_eq!(c.essential.size, [280.0, 900.0]);
        assert!(!c.to_toml_string().contains("essential_active"), "being in Essential Mode is never saved");
    }

    #[test]
    fn migrates_v1() {
        let s = "version = 1\nram_target = 123\n[features]\nblur_background = true\nlyrics = false\n";
        let c = Config::from_toml_str(s).unwrap();
        assert_eq!(c.perf.ram_target_mb, 123);
        assert!(c.on("bg_blur"));
        assert!(!c.on("lyrics"));
        assert_eq!(c.version, CONFIG_VERSION);
    }

    #[test]
    fn invalid_values_are_clamped_and_unknown_ignored() {
        let s = "[playback]\nvolume = 7.0\n[features]\nnot_a_feature = true\n[audio]\neq_gains_db=[99,0,0,0,0,0,0,0,0,-99]\n";
        let c = Config::from_toml_str(s).unwrap();
        assert_eq!(c.playback.volume, 1.0);
        assert!(!c.features.contains_key("not_a_feature"));
        assert_eq!(c.audio.eq_gains_db[0], 12.0);
        assert_eq!(c.audio.eq_gains_db[9], -12.0);
    }

    #[test]
    fn garbage_is_error() {
        assert!(Config::from_toml_str("this is = = not toml").is_err());
    }

    #[test]
    fn disable_and_restore_visual() {
        let mut c = Config::default();
        c.apply_preset(Preset::FullyCustomized);
        let vol = c.playback.volume;
        let before = c.features.clone();
        c.disable_all_visual();
        for f in features::FEATURES.iter().filter(|f| f.visual) {
            assert!(!c.on(f.id), "{} still on", f.id);
        }
        // non-visual untouched
        assert_eq!(c.on("media_keys"), before["media_keys"]);
        assert_eq!(c.playback.volume, vol);
        assert!(c.restore_visual());
        assert_eq!(c.features, before);
    }

    #[test]
    fn presets_and_active_deps() {
        let mut c = Config::default();
        c.apply_preset(Preset::Minimal);
        assert!(!c.on("visualizer"));
        c.apply_preset(Preset::FullyCustomized);
        assert!(c.on("visualizer"));
        c.set("lyrics", false);
        assert_eq!(c.preset, Preset::Custom);
        assert!(c.on("lyrics_synced"));
        assert!(!c.active("lyrics_synced"));
    }

    #[test]
    fn user_presets() {
        let mut c = Config::default();
        let mut m = BTreeMap::new();
        m.insert("visualizer".to_string(), true);
        c.user_presets.insert("Mine".into(), m);
        assert!(c.apply_user_preset("Mine"));
        assert!(c.on("visualizer"));
        assert!(!c.apply_user_preset("Nope"));
    }

    #[test]
    fn export_contains_no_secrets() {
        let c = Config::default();
        let s = c.to_toml_string().to_lowercase();
        assert!(!s.contains("token"));
        assert!(!s.contains("secret"));
    }
}
