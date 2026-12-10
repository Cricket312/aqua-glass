# Configuration reference

Settings live in `%APPDATA%\AquaGlass\settings.toml` (or `data\settings.toml` next to the
exe in portable mode). The file is written automatically ~1 s after any change (atomically:
temp file + rename). You never need to edit it by hand — everything is in the Settings UI —
but it is plain TOML and safe to edit while Aqua Glass is closed.

* **Versioning:** `version = 2`. Older files are migrated on load (e.g. v1's top-level
  `ram_target` → `perf.ram_target_mb`, `blur_background` → `bg_blur`).
* **Invalid files:** unparsable files are copied to `settings.toml.bad` and defaults are used
  (you get a notification). Out-of-range values are clamped; unknown feature ids are dropped;
  missing keys get defaults.
* **Secrets are never stored here.** Spotify refresh tokens and the optional Last.fm API key are in Windows Credential Manager under `AquaGlass`. Exported settings are
  therefore safe to share.

Other files in the data folder:

| Path | Contents |
|---|---|
| `settings.toml` | this configuration |
| `measurements.toml` | per-feature RAM deltas measured on this PC |
| `radio-selftest-*.txt` | Discovery Radio live self-test reports |
| `discovery-taste.json` | Discovery Radio's locally learned preferences (artist/song weights; at most 1,500 artists and 3,000 songs; never synced or exported; Settings › Discovery Radio › Reset learned preferences) |
| `discovery-cache.json` | recommendations stored for up to 40 starting songs, used when ListenBrainz is unreachable; expires after `cache_days` (Clear history & recommendation cache) |
| `history.json` | last 500 plays (local only; Settings › Playback › Clear listening history) |
| `cache/local-art/` | cover art extracted from local files |
| `themes/*.toml` | user themes (declarative; no scripts) |
| `library/<provider>/index.json` | imported playlist headers, albums, artists, sync status, conflicts |
| `library/<provider>/pl_<id>.json` | cached tracks of an imported playlist |
| `library/backups/` | copies of cached playlists taken before suspicious changes / removals |
| `transfers/` | transfer logs and JSON backups of transfer sources |
| `exports/` | default location for exported playlists/settings/themes |
| `cache/artwork/` | downscaled cover JPEGs ("Artwork Disk Cache") |
| `session.json` | saved queue ("Restore Queue on Launch"); v2 keeps which entries were manual / radio picks |
| `youtube-removed` | marker: the one-time removal of YouTube Music data (0.6) has run |
| `device.json` | random device id + name, created only by `--export-sync-snapshot` (future sync); no hardware or account data |
| `sync-snapshot-*.json` | output of `--export-sync-snapshot` (no secrets, no local file paths) |
| `crash.log` / `crash-last.log` | crash reports: error message, source location, thread; no tokens or settings |
| `aqua-glass.log` | only when "Diagnostic Logging" is on |
| `update-state.json` | updater: time of the last successful check, the newest release seen, which version you were already told about |
| `install.log` | written by the installer's portable-data import (what was copied from where) |

Downloaded updates go to `%LOCALAPPDATA%\AquaGlass\cache\updates` (installers for versions at or below the running one are deleted automatically).

## Feature toggles (`[features]`)

Every optional feature is a boolean under `[features]`. The table is generated from
`src/features.rs` (`cargo run --example feature_table`). *Estimate* is the engineering
estimate shown in the UI until a measurement on your PC exists. *Visual* features are
switched off by "Disable All Visual Customizations". Preset columns show the value each
preset applies.


### General

| id | Name | RAM impact | Estimate | Requires | Visual | Min | Bal | Enh | Full |
|---|---|---|---|---|---|---|---|---|---|
| `tray` | System Tray Icon | LOW | +0.3–2 MB |  |  | ✔ | ✔ | ✔ | ✔ |
| `minimize_to_tray` | Minimize to Tray | LOW | +0–0 MB | `tray` |  |  |  |  |  |
| `close_to_tray` | Close to Tray | LOW | +0–0 MB | `tray` |  |  |  |  |  |
| `auto_update_check` | Check for Updates Automatically | LOW | +0–0.3 MB |  |  | ✔ | ✔ | ✔ | ✔ |
| `start_with_windows` | Start with Windows | LOW | +0–0 MB |  |  |  |  |  |  |
| `quick_settings` | Quick-Settings Button | LOW | +0–0.2 MB |  |  |  | ✔ | ✔ | ✔ |

### Appearance

| id | Name | RAM impact | Estimate | Requires | Visual | Min | Bal | Enh | Full |
|---|---|---|---|---|---|---|---|---|---|
| `custom_theme` | Custom Theme | LOW | +0.5–2 MB |  | ✔ |  | ✔ | ✔ | ✔ |
| `animations` | Interface Animations | LOW | +0–1 MB |  | ✔ |  | ✔ | ✔ | ✔ |
| `hover_effects` | Hover Highlights | LOW | +0–0.5 MB | `custom_theme` | ✔ |  | ✔ | ✔ | ✔ |
| `shadows` | Window & Popup Shadows | LOW | +0–1 MB | `custom_theme` | ✔ |  |  | ✔ | ✔ |
| `page_wash` | Page Colour Wash | LOW | +0–0.1 MB | `custom_theme` | ✔ |  | ✔ | ✔ | ✔ |
| `translucent_panels` | Translucent Panels | LOW | +0–1 MB | `custom_theme` | ✔ |  |  | ✔ | ✔ |
| `window_backdrop` | Windows 11 Acrylic Backdrop | MODERATE | +2–12 MB | `translucent_panels` | ✔ |  |  |  | ✔ |
| `custom_font` | Custom Font | MODERATE | +0.5–15 MB |  | ✔ |  |  | ✔ | ✔ |
| `artwork_in_lists` | Artwork Thumbnails in Lists | MODERATE | +4–15 MB |  |  |  | ✔ | ✔ | ✔ |
| `sidebar_playlists` | Playlists in Sidebar | LOW | +0–0.5 MB |  |  |  |  |  |  |
| `sidebar_branding` | Show Name in Collapsed Sidebar | LOW | +0–0 MB |  | ✔ |  |  |  |  |

### Backgrounds

| id | Name | RAM impact | Estimate | Requires | Visual | Min | Bal | Enh | Full |
|---|---|---|---|---|---|---|---|---|---|
| `bg_album_art` | Album Artwork Background | MODERATE | +3–10 MB |  | ✔ |  |  | ✔ | ✔ |
| `bg_image` | Custom Background Image | HIGH | +8–35 MB |  | ✔ |  |  |  | ✔ |
| `bg_blur` | Blurred Background | LOW | +0.5–4 MB |  | ✔ |  |  | ✔ | ✔ |
| `bg_dim` | Background Dimming | LOW | +0–0.2 MB |  | ✔ |  | ✔ | ✔ | ✔ |
| `bg_dynamic_colors` | Dynamic Artwork Colors | LOW | +0–1 MB |  | ✔ |  |  | ✔ | ✔ |
| `bg_animated` | Animated Background | LOW | +0–2 MB |  | ✔ |  |  |  | ✔ |
| `bg_parallax` | Parallax Effect | LOW | +0–0.5 MB |  | ✔ |  |  |  | ✔ |
| `bg_transitions` | Background Transitions | MODERATE | +0.5–15 MB |  | ✔ |  |  | ✔ | ✔ |
| `bg_gradient` | Subtle Background Gradient | LOW | +0–0.5 MB |  | ✔ |  | ✔ | ✔ | ✔ |

### Playback

| id | Name | RAM impact | Estimate | Requires | Visual | Min | Bal | Enh | Full |
|---|---|---|---|---|---|---|---|---|---|
| `remember_queue` | Restore Queue on Launch | LOW | +0–1 MB |  |  | ✔ | ✔ | ✔ | ✔ |
| `notifications` | Track Change Notifications | LOW | +0.5–3 MB |  |  |  |  | ✔ | ✔ |

### Discovery Radio

| id | Name | RAM impact | Estimate | Requires | Visual | Min | Bal | Enh | Full |
|---|---|---|---|---|---|---|---|---|---|
| `similarity_radio` | Discovery Radio | LOW | +0.5–5 MB |  |  | ✔ | ✔ | ✔ | ✔ |
| `radio_from_search` | Activate from Search | LOW | +0–0 MB | `similarity_radio` |  | ✔ | ✔ | ✔ | ✔ |
| `radio_from_artist` | Activate from Artist Pages | LOW | +0–0 MB | `similarity_radio` |  |  |  |  |  |
| `radio_from_album` | Activate from Album Pages | LOW | +0–0 MB | `similarity_radio` |  |  |  |  |  |
| `radio_endless` | Automatic Queue Refill | LOW | +0–0.5 MB | `similarity_radio` |  | ✔ | ✔ | ✔ | ✔ |
| `radio_prefer_unheard` | Prioritize Unheard Songs | LOW | +0–0 MB | `similarity_radio` |  | ✔ | ✔ | ✔ | ✔ |
| `radio_avoid_recent` | Avoid Recently Played | LOW | +0–0 MB | `similarity_radio` |  | ✔ | ✔ | ✔ | ✔ |
| `radio_repeat_artists` | Allow Repeated Artists | LOW | +0–0 MB | `similarity_radio` |  |  |  |  |  |
| `radio_lesser_known` | Include Lesser-Known Artists | LOW | +0–0 MB | `similarity_radio` |  |  |  |  |  |
| `radio_keep_genre` | Maintain Original Genre | LOW | +0–0 MB | `similarity_radio` |  | ✔ | ✔ | ✔ | ✔ |
| `radio_learn` | Learn From Likes and Skips | LOW | +0–0.2 MB | `similarity_radio` |  | ✔ | ✔ | ✔ | ✔ |
| `radio_stay_close` | Stay Close to Original | LOW | +0–0 MB | `similarity_radio` |  |  |  |  |  |
| `radio_lastfm` | Use Last.fm as Extra Source | LOW | +0–0.5 MB | `similarity_radio` |  | ✔ | ✔ | ✔ | ✔ |

### Audio

| id | Name | RAM impact | Estimate | Requires | Visual | Min | Bal | Enh | Full |
|---|---|---|---|---|---|---|---|---|---|
| `eq` | Equalizer | LOW | +0–0.5 MB |  |  |  |  |  |  |
| `bass_boost` | Bass Boost | LOW | +0–0.2 MB |  |  |  |  |  |  |
| `tidepool` | Tidepool Integration | LOW | +0.1–0.5 MB |  |  |  |  |  |  |
| `normalization` | Volume Normalization / ReplayGain | LOW | +0–0.5 MB |  |  |  | ✔ | ✔ | ✔ |
| `fades` | Fade In / Fade Out | LOW | +0–0.1 MB |  |  |  | ✔ | ✔ | ✔ |
| `gapless` | Gapless Playback | LOW | +0–2 MB |  |  | ✔ | ✔ | ✔ | ✔ |

### Lyrics

| id | Name | RAM impact | Estimate | Requires | Visual | Min | Bal | Enh | Full |
|---|---|---|---|---|---|---|---|---|---|
| `lyrics` | Lyrics | MODERATE | +1–6 MB |  |  |  | ✔ | ✔ | ✔ |
| `lyrics_synced` | Synchronized Lyrics | LOW | +0–1 MB | `lyrics` |  |  | ✔ | ✔ | ✔ |
| `lyrics_word` | Word-by-Word Highlighting | LOW | +0–0.5 MB | `lyrics_synced` | ✔ |  |  | ✔ | ✔ |
| `lyrics_prefetch` | Prefetch Next Track Lyrics | LOW | +0–1 MB | `lyrics` |  |  |  | ✔ | ✔ |
| `lyrics_fullscreen` | Fullscreen Lyrics Button | LOW | +0–0.5 MB | `lyrics` | ✔ |  | ✔ | ✔ | ✔ |

### Visualizer

| id | Name | RAM impact | Estimate | Requires | Visual | Min | Bal | Enh | Full |
|---|---|---|---|---|---|---|---|---|---|
| `visualizer` | Audio Visualizer | LOW | +0.2–3 MB |  | ✔ |  |  | ✔ | ✔ |
| `vis_artwork_colors` | Artwork-Reactive Visualizer Colors | LOW | +0–0.5 MB | `visualizer` | ✔ |  |  | ✔ | ✔ |
| `vis_reduced_motion` | Reduced Motion | LOW | +0–0.1 MB | `visualizer` |  |  |  |  |  |
| `vis_in_bar` | Visualizer in Player Bar | LOW | +0–1 MB | `visualizer` | ✔ |  |  |  | ✔ |

### Keyboard Shortcuts

| id | Name | RAM impact | Estimate | Requires | Visual | Min | Bal | Enh | Full |
|---|---|---|---|---|---|---|---|---|---|
| `global_hotkeys` | Global Hotkeys | LOW | +0.2–1 MB |  |  |  | ✔ | ✔ | ✔ |
| `media_keys` | Windows Media Controls & Media Keys | LOW | +0.5–3 MB |  |  | ✔ | ✔ | ✔ | ✔ |

### Mini-Player & Overlay

| id | Name | RAM impact | Estimate | Requires | Visual | Min | Bal | Enh | Full |
|---|---|---|---|---|---|---|---|---|---|
| `mini_player` | Mini-Player Window | MODERATE | +4–15 MB |  |  |  | ✔ | ✔ | ✔ |
| `mini_on_top` | Mini-Player Always on Top | LOW | +0–0 MB | `mini_player` |  | ✔ | ✔ | ✔ | ✔ |
| `mini_lyrics` | Lyrics in Mini-Player | LOW | +0–0.5 MB | `mini_player`, `lyrics` |  |  |  | ✔ | ✔ |
| `overlay` | Desktop Overlay | MODERATE | +4–15 MB |  | ✔ |  |  |  | ✔ |
| `overlay_click_through` | Overlay Click-Through | LOW | +0–0 MB | `overlay` |  | ✔ | ✔ | ✔ | ✔ |
| `overlay_artwork` | Overlay Artwork | LOW | +0–1 MB | `overlay` | ✔ |  |  | ✔ | ✔ |
| `overlay_lyrics` | Overlay Lyrics | LOW | +0–0.5 MB | `overlay`, `lyrics` |  |  |  | ✔ | ✔ |
| `overlay_progress` | Overlay Progress Bar | LOW | +0–0 MB | `overlay` |  | ✔ | ✔ | ✔ | ✔ |

### Library & Synchronization

| id | Name | RAM impact | Estimate | Requires | Visual | Min | Bal | Enh | Full |
|---|---|---|---|---|---|---|---|---|---|
| `auto_sync` | Automatic Library Sync | LOW | +0.5–3 MB |  |  |  | ✔ | ✔ | ✔ |
| `metadata_cache` | Persistent Metadata Cache | MODERATE | +2–15 MB |  |  | ✔ | ✔ | ✔ | ✔ |
| `artwork_disk_cache` | Artwork Disk Cache | LOW | +0–1 MB |  |  | ✔ | ✔ | ✔ | ✔ |

### Performance

| id | Name | RAM impact | Estimate | Requires | Visual | Min | Bal | Enh | Full |
|---|---|---|---|---|---|---|---|---|---|
| `artwork_prefetch` | Artwork Prefetching | MODERATE | +3–12 MB | `artwork_in_lists` |  |  |  | ✔ | ✔ |
| `auto_optimizer` | Automatic Memory Optimizer | LOW | +0–0.5 MB |  |  | ✔ | ✔ | ✔ |  |
| `ram_warnings` | RAM Warnings | LOW | +0–0 MB |  |  | ✔ | ✔ | ✔ | ✔ |
| `fps_counter` | FPS Counter | LOW | +0–0.1 MB |  |  |  |  |  |  |

### Privacy

| id | Name | RAM impact | Estimate | Requires | Visual | Min | Bal | Enh | Full |
|---|---|---|---|---|---|---|---|---|---|
| `diagnostic_logging` | Diagnostic Logging | LOW | +0.2–2 MB |  |  |  |  |  |  |

## Other sections

| Section | Keys |
|---|---|
| `[general]` | `last_settings_category`, `window_pos`, `window_size`, `ui_scale` (0.6–2.5), `sidebar_width`, `sidebar_collapsed`, `right_panel` (`Closed`/`Queue`/`Radio`/`Lyrics`/`Info`) |
| `[radio]` | `discovery_strength` (0–100 %, default 50; from 0.13), `target` (5–50, default 15), `threshold` (default 5), `provider` (`Automatic`/`Spotify`/`Local`; a pre-0.6 `YouTube` value loads as `Automatic`), `cache_days` (1–30, default 7). Files from 0.12 and earlier carry `strength` (`Familiar`/`Balanced`/`Adventurous`/`DeepDiscovery`); it is read once and mapped to 10/50/75/95 %, then no longer written |
| `[appearance]` | `theme` (name), `font_path`, `player_bar_layout` (`Classic`/`Centered`/`Compact`), `player_bar_height` |
| `[background]` | `image_path`, `blur_radius` (0–80), `dim` (0–1), `opacity` (0–1), `anim_speed`, `anim_fps` (5–60), `transition_ms`, `scale` (`Fill`/`Fit`/`Stretch`/`Center`), `parallax_px` |
| `[playback]` | `preferred_provider`, `ask_when_both`, `volume`, `muted`, `shuffle`, `repeat` (`Off`/`All`/`One`), `quality` (`Low96`/`Normal160`/`High320`), `fade_ms`, `seek_step_s`, `volume_step` |
| `[tidepool]` | `route_audio` (play into the Aqua Glass cable, Soloist too), `process_dsp` (EQ / bass / pre-amp / balance applied in Tidepool's channel), `previous_device` (restored when routing is turned off). The connection itself is the `tidepool` feature (off by default) |
| `[essential]` | `auto_idle` (false), `idle_minutes` (10, 1–240), `auto_minimized` (false), `restore_layout` (true), `always_on_top` (false), `remember_size` (true), `size` ([520, 150]). Being in Essential Mode is not saved; shortcut `toggle_essential` (default `Ctrl+Shift+M`, in-app only) lives in `[shortcuts]` |
| `[audio]` | `device` (empty = default), `eq_gains_db` (10 bands, ±12 dB at 31 Hz…16 kHz), `eq_preset`, `bass_db` (0–15), `balance` (−1…1), `buffer_ms` (100–3000), `preamp_db` (−12…6), `apo_leftover_notice` (one-time note for former Equalizer APO users). Settings files from 0.7.3–0.8 load unchanged; their `eq_engine` / `apo_*` keys are dropped |
| `[lyrics]` | `font_size`, `bold_current`, `color`, `highlight`, `align`, `line_spacing`, `bg_opacity`, `offset_ms` |
| `[visualizer]` | `mode` (`Bars`/`Waveform`/`Circular`/`Minimal`), `fps`, `sensitivity`, `smoothing`, `bars`, `height`, `color_a`, `color_b` |
| `[mini]` | `pos`, `size`, `opacity`, `layout` (`Horizontal`/`Square`/`Compact`) |
| `[overlay]` | `pos`, `size`, `opacity`, `font_size`, `always_on_top` |
| `[services]` | `spotify_enabled`, `local_enabled`, `spotify_client_id` (empty = librespot default), `spotify_redirect_port`, `local_folders`, `spotify_backend` (`Soloist`/`Librespot`), `soloist_path`, `soloist_device_name`, `soloist_manage`, `soloist_data_dir`. YouTube keys (pre-0.6) and Discord keys (pre-0.7.4) are ignored |
| `[sync]` | `interval_min` (5–1440), `include_followed_playlists` |
| `[perf]` | `ram_target_mb` (default 200), `artwork_max_px`, `artwork_cache_mb`, `idle_fps_cap` |
| `[shortcuts]` | action id → binding, e.g. `play_pause = "Ctrl+Alt+P"` |
| top level | `version`, `preset`, `saved_visual_profile`, `user_presets` |

### Shortcut actions

`play_pause`, `next`, `previous`, `volume_up`, `volume_down`, `mute`, `seek_forward`,
`seek_backward`, `like_song`, `toggle_lyrics`, `toggle_mini_player`, `open_search`,
`open_settings`, `switch_provider`. Key names: `A`–`Z`, `0`–`9`, `F1`–`F24`, `Space`,
`Enter`, `Escape`, `Tab`, `Backspace`, `Insert`, `Delete`, `Home`, `End`, `PageUp`,
`PageDown`, `Left`, `Right`, `Up`, `Down`, `Comma`, `Period`, `Minus`, `Plus`, `Slash`,
`Semicolon`, `MediaPlayPause`, `MediaNext`, `MediaPrevious`, `MediaStop`, `VolumeUp`,
`VolumeDown`, `VolumeMute`; modifiers `Ctrl`, `Alt`, `Shift`, `Win`.

## Themes

A theme is a TOML file; every key is optional (missing keys use the Aqua Glass default) and
numeric values are clamped:

```toml
name = "My Theme"
dark = true
accent = [98, 214, 178]   # seafoam #62D6B2
accent2 = [54, 184, 172]  # aqua #36B8AC
accent_hover = [133, 229, 200]
background = [11, 21, 23] # #0B1517
sidebar = [16, 29, 31]    # #101D1F
panel = [23, 39, 41]      # cards #172729
surface = [32, 52, 54]    # elevated #203436
text = [240, 247, 245]
text_dim = [155, 174, 170]
border = [41, 64, 63]
panel_alpha = 0.92        # panel opacity with "Translucent Panels"
rounding = 8.0            # 0–30
spacing = 8.0             # 2–24
font_size = 14.0          # 9–28
heading_size = 22.0       # 12–48
border_width = 1.0
shadow_intensity = 0.5    # 0–1
hover_strength = 0.6      # 0–1
animation_speed = 1.0     # 0.2–5
blur_intensity = 1.0      # multiplies the background blur radius
button_style = "Filled"   # Filled | Outline | Flat
icon_style = "Solid"      # Solid | Outline | Text
```

Built-in: Aqua Glass Default, Midnight Aqua, AMOLED Black, Minimal Dark, Minimal Light,
Rose Pine, Mocha-inspired, Custom (original palettes).

## Default settings file

<details><summary>Complete default <code>settings.toml</code> (Balanced preset)</summary>

```toml
version = 2
preset = "Balanced"

[features]
animations = true
artwork_disk_cache = true
artwork_in_lists = true
artwork_prefetch = false
auto_optimizer = true
auto_update_check = true
auto_sync = true
bass_boost = false
bg_album_art = false
bg_animated = false
bg_blur = false
bg_dim = true
bg_dynamic_colors = false
bg_image = false
bg_parallax = false
bg_transitions = false
close_to_tray = false
custom_font = false
custom_theme = true
diagnostic_logging = false
eq = false
fades = true
fps_counter = false
gapless = true
global_hotkeys = true
hover_effects = true
lyrics = true
lyrics_fullscreen = true
lyrics_prefetch = false
lyrics_synced = true
lyrics_word = false
media_keys = true
metadata_cache = true
mini_lyrics = false
mini_on_top = true
mini_player = true
minimize_to_tray = false
normalization = true
notifications = false
overlay = false
overlay_artwork = false
overlay_click_through = true
overlay_lyrics = false
overlay_progress = true
quick_settings = true
ram_warnings = true
remember_queue = true
shadows = false
start_with_windows = false
translucent_panels = false
tray = true
vis_artwork_colors = false
vis_in_bar = false
vis_reduced_motion = false
visualizer = false
window_backdrop = false

[user_presets]

[general]
last_settings_category = "General"
ui_scale = 1.0
sidebar_width = 210.0

[appearance]
theme = "Aqua Glass Default"
font_path = "C:\\Windows\\Fonts\\segoeui.ttf"   # Windows default (empty on other OSes)
player_bar_layout = "Classic"
player_bar_height = 84.0

[background]
image_path = ""
blur_radius = 24.0
dim = 0.55
opacity = 0.6
anim_speed = 1.0
anim_fps = 30
transition_ms = 600
scale = "Fill"
parallax_px = 12.0

[playback]
preferred_provider = "Spotify"
ask_when_both = true
volume = 0.7
muted = false
shuffle = false
repeat = "Off"
quality = "Normal160"
fade_ms = 150
seek_step_s = 10
volume_step = 0.05

[audio]
device = ""
eq_gains_db = [
    0.0,
    0.0,
    0.0,
    0.0,
    0.0,
    0.0,
    0.0,
    0.0,
    0.0,
    0.0,
]
eq_preset = "Flat"
bass_db = 6.0
balance = 0.0
buffer_ms = 500
preamp_db = 0.0

[lyrics]
font_size = 22.0
bold_current = true
color = [
    150,
    170,
    185,
]
highlight = [
    94,
    234,
    212,
]
align = "Center"
line_spacing = 10.0
bg_opacity = 0.0
offset_ms = 0

[visualizer]
mode = "Bars"
fps = 30
sensitivity = 1.0
smoothing = 0.6
bars = 48
height = 140.0
color_a = [
    34,
    211,
    238,
]
color_b = [
    59,
    130,
    246,
]

[mini]
size = [
    360.0,
    120.0,
]
opacity = 0.95
layout = "Horizontal"

[overlay]
pos = [
    40.0,
    40.0,
]
size = [
    460.0,
    110.0,
]
opacity = 0.8
font_size = 18.0
always_on_top = true

[services]
spotify_enabled = true
local_enabled = true
spotify_client_id = ""
spotify_redirect_port = 8898
local_folders = []

[sync]
interval_min = 60
include_followed_playlists = true

[perf]
ram_target_mb = 200
artwork_max_px = 300
artwork_cache_mb = 24
idle_fps_cap = 30

[shortcuts]
like_song = "Ctrl+Alt+L"
mute = "Ctrl+Alt+M"
next = "Ctrl+Alt+Right"
open_search = "Ctrl+F"
open_settings = "Ctrl+Comma"
play_pause = "Ctrl+Alt+P"
previous = "Ctrl+Alt+Left"
seek_backward = "Ctrl+Alt+Comma"
seek_forward = "Ctrl+Alt+Period"
switch_provider = "Ctrl+Alt+S"
toggle_lyrics = "Ctrl+Alt+Y"
toggle_mini_player = "Ctrl+Alt+N"
volume_down = "Ctrl+Alt+Down"
volume_up = "Ctrl+Alt+Up"
```
</details>
