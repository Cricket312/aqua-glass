# Changelog

## 0.14.0 — 2026-12-28 (Comfy look, background mode)

### New default look: Comfy
- **Comfy theme:** recreates the layout of the "Comfy (Legacy)" Spicetify theme by
  Comfy-Themes natively in egui. No CSS, code or images from the theme are used.
  - Slate-navy panels with a periwinkle accent (the theme's "Comfy" colour scheme).
  - A dark player bar with a full-width progress strip along its bottom edge (green
    over periwinkle). The elapsed and total times sit in its corners; click or drag
    the strip to seek.
  - Square, rounded navigation and play buttons.
  - A blurred-cover banner behind playlist, album and artist headers, with an
    uppercase kind label and a large title.
  - Card tiles, a heart column in track lists (red when liked, click to like), a soft
    periwinkle highlight on the open library item, and slim scrollbars.
- **Comfy Nord:** the same layout with the theme's Nord colours.
- **Your theme choice is kept:**
  - Settings still on the previous default ("Aqua Glass Default") move to Comfy once.
  - Any other theme you chose stays.
  - Aqua Glass Default and Aqua Glass Classic are still available under Settings ›
    Themes.
- Theme files can use the new layout with `chrome = "Comfy"` and set the optional
  colours `player`, `card`, `progress` and `heart`.

### Performance
- **Background mode:**
  - While the main window is minimized, the interface is no longer built or drawn.
    Before, it was redrawn twice a second while music played.
  - 20 s after minimizing or hiding to the tray, the app releases cover-art
    textures, the background image, the visualizer analyzer and cached pages other
    than the open one. This happens only when no mini-player or overlay is open.
  - Playback, the EQ and DSP, Discovery Radio, the queue, media keys and the tray
    keep running. Released data reloads when it is shown again.
- **Artwork loading:**
  - Covers for rows you scrolled past are skipped instead of downloaded.
  - The rows now on screen load first.
  - The list prefetch now requests thumbnails, as the rows show, instead of full
    covers that were never used.
  - The list of failed images is bounded.
- **Less copying per frame:**
  - The queue is shared between the player engine, the interface and Discovery
    Radio instead of copied on every player change.
  - Playlist and album pages build their track list once per change instead of
    copying it on every frame.
  - The sidebar library list is rebuilt only when the library changes.
  - Local artist pages are shared instead of copied.
- **Bounded caches:** live playlist and album track lists (at most 8) and local artist
  pages (at most 12).
- `--page` also accepts `playlists`, `albums`, `artists` and `local-files`.

## 0.13.0 — 2026-12-12 (Discovery Radio, Windows installer, automatic updates)

### Windows installer
- **`AquaGlass-Setup-<version>-x64.exe`:**
  - Per-user install with no administrator rights. The default folder is
    `%LOCALAPPDATA%\Programs\Aqua Glass`, and you can choose another.
  - Start menu shortcut, plus an optional desktop shortcut.
  - Listed in *Installed apps*, with an uninstaller.
- **Upgrades:**
  - All data is kept.
  - The exe is replaced atomically, and the old one is restored if anything fails.
  - Downgrades are refused unless confirmed.
- **Portable copies:**
  - Data in `data\` is copied into the installation and never overwrites existing
    settings.
  - The portable folder is kept as a backup.
- **Uninstalling keeps your data** unless you tick "Also delete my Aqua Glass data and
  saved sign-ins".

### Automatic updates from GitHub Releases
- **Checks:**
  - At startup and every 6 hours, Aqua Glass checks GitHub for a newer **signed,
    stable** release.
  - "Check for Updates Automatically" (RAM: LOW) is on by default and can be switched
    off.
  - Drafts, prereleases, ordinary commits and older versions are ignored.
- **Settings › General › Updates:**
  - Shows the installed version, the latest version, the last successful check and the
    release notes.
  - "Check for updates" button.
  - Download with progress, Pause, and resume after interruptions.
  - "Install update and restart", or "Install when I quit".
  - An "Update to X" button appears in the top bar when an update is available.
- **Security:**
  - Ed25519 signatures on the manifest and the installer, checked against keys built
    into the app.
  - SHA-256 and size are checked before running anything.
  - HTTPS only.
  - Tampered, unsigned or corrupt files are rejected and deleted.
  - No tokens are involved.
- **Never interrupts you:**
  - Nothing downloads or installs without a click.
  - If music is playing, Aqua Glass asks before restarting.
  - Offline or GitHub down: the app works normally and tries again later.
- **Releases:**
  - Made by `.github/workflows/release.yml`, only for `vX.Y.Z` tags. It tests, builds,
    signs, verifies, and publishes only when every step succeeds.
  - `scripts/release.sh` and RELEASING.md document the process, including signing-key
    backup and recovery.


### Discovery Radio replaces Similarity Radio
- **Free, open similarity data, no account or key:**
  - ListenBrainz: similar recordings and artists, tags, popularity, MBID → Spotify
    mapping.
  - MusicBrainz: identification by ISRC or search, artist relationships.
  - Last.fm is now optional ("Use Last.fm as Extra Source", only with a key).
- **Fallbacks:**
  - The order is: ListenBrainz track similarity → artist similarity → MusicBrainz
    relationships → recommendations cached for the song → your library and history.
  - The source in use and any failures are shown.
  - Nothing is invented when data is missing.
- **Discovery Strength 0–100 %** replaces the four modes:
  - The slider is in the radio controls and in Settings.
  - Old settings map to 10 / 50 / 75 / 95 %.
  - Measured live: the median listener count of the recommendations falls from ~197,000
    at 0 % to ~475 at 100 %.
- **New rules:**
  - Include Lesser-Known Artists.
  - Maintain Original Genre (shared ListenBrainz tags).
  - Live, remix, cover, karaoke, instrumental, demo and sped-up versions are skipped.
  - "Avoid Duplicate Tracks" is always on now.
- **Learns locally:**
  - Signals: completions, likes, replays, queueing, early skips, *Not interested* and
    removed recommendations.
  - Weights fade with a 45-day half-life, and accidental skips barely count.
  - Stored in `discovery-taste.json`; never synced or exported.
  - Reset learned preferences / Clear history & recommendation cache.
- **Playable only:**
  - Local library first, then Spotify via the ListenBrainz mapping, then a strict
    search.
  - Unplayable tracks are filtered out (`market=from_token`).
  - Playback is never interrupted.
- **UI:**
  - A new Settings › Discovery Radio page: radio, strength and queue, rules,
    personalisation, learned data and cache, providers with live status, and the live
    self-test.
  - 📻 badges on recommendations, with the real reason on hover.
  - Right-click a recommendation: Why this song · Like · Not interested · Explore.
  - Regenerate, Explore from this song, and Start Discovery Radio on any song.
  - The privacy table lists the new hosts.
- **Reliability:**
  - Requests are paced at 1 per second per service and honour rate-limit headers.
  - 10 s timeouts, backoff, single-flight requests with cancellation (a regenerated radio
    stops the old fetch).
  - Bounded, time-limited caches.
  - The user agent `AquaGlass/<version> ( https://github.com/Cricket312/aqua-glass )`
    names the public project page as contact.
- **Measured (docs/BENCHMARKS.md):**
  - +4.2 MB private memory while active (+0.5 MB enabled but idle).
  - 0.0 % CPU in the radio threads at idle.
  - First fill ~10–12 s from a cold start.
- **Fixed:**
  - A radio started before the first library scan finished now retries by itself.
  - A finished fetch returns its memory to the OS.
- Per-PC RAM measurements of the old radio are discarded on upgrade.
- **Tests:**
  - 15 pipeline tests against a fake source, plus parser, pacing and migration tests.
  - An end-to-end test for the late library.
  - Live tests (`discovery_live`, ignored by default; see docs/TESTING-DISCOVERY.md).
- **Not verified here:** resolving recommendations to Spotify tracks, which needs a
  Premium sign-in.

## 0.12.0 — 2026-12-10 (panel layout; full Tidepool EQ)

### Changed — the look
- **New default: panel layout.**
  - Rounded panels float on a near-black window:
    - a sidebar with Home / Search / Discover;
    - **Your Library**: playlists, saved albums and followed artists with covers, chips to
      filter them, and a virtualised list;
    - the page, with a soft accent wash at the top;
    - the right panel.
  - A black player bar with a white play button.
  - Home starts with quick-access tiles (art + name, play on hover) instead of the
    featured banner.
  - Seafoam stays the accent.
  - Theme token `panels`; the previous look is the built-in **Aqua Glass Classic** theme,
    and the theme editor has Panels / Classic. Theme files without the token keep the
    classic frame.
  - Queue and Playlist Transfer are in the "…" menu (also the player bar / Library).
- New optional feature **Page Colour Wash** (RAM: low), on in Balanced and above.
- The window background between panels is the frame's clear colour (no extra full-window
  fill).
- "Show all" and the tile grid stay clear of the floating scroll bar.
- **Measured** (docs/BENCHMARKS.md):
  - private working set unchanged (45.8 vs 45.7 MB);
  - lower on a page of covers (48.5 vs 50.4 MB);
  - Essential Mode unchanged;
  - about +1.5–2 points of one core while playing with software rendering, mostly the wash.

### Tidepool (for Tidepool 0.1 with per-app access)
- **Per-app access:** Aqua Glass reads Tidepool's `access` event.
  - With **"its own channel"** it uses the input Tidepool assigned (an App capture of
    `aqua-glass` or a cable) and never tries to add cables or inputs.
  - With **full control** the automatic setup still works.
  - Waiting / watch-only / blocked are explained in Settings.
  - Channels can be inputs or outputs.
- **Full parametric EQ of the channel** in Settings › Audio › Tidepool:
  - a response curve computed exactly like Tidepool's filters, including the graphic EQ;
  - draggable bands (frequency/gain), wheel for Q, click to add;
  - per band: on/off, type (bell, low/high shelf, low/high-pass, band-pass, notch,
    all-pass), frequency, gain, Q;
  - Flat, and the EQ on/off;
  - edits go out as `set_eq_band` (at most ~30 a second while dragging, identical ones
    skipped).
- **Channel effects** on/off (`set_effect_enabled`).
- **Bass Boost** now drives parametric band 12 (a 120 Hz shelf) instead of band 1, so it
  never overwrites your own bands.
- **Fake-engine tests:** access levels, the assigned channel, refusals outside it, a full
  band edit and the curve, plus tests of the filter maths against textbook values (−3 dB
  Butterworth corner, notch, flat all-pass, …).

## 0.11.0 — 2026-12-02 (Tidepool integration)

### Added
- **Tidepool integration** (Settings › Audio › Tidepool; feature `tidepool`, off by
  default, RAM: low). Aqua Glass is a client of Tidepool's local API: the named pipe
  `\\.\pipe\tidepool-engine-<user>`, JSON lines, protocol 2.
  - It reconnects by itself whenever Tidepool runs, and does nothing while the feature is
    off.
  - It uses overlapped pipe I/O, like Tidepool's own client.
- **Set up the Aqua Glass channel:** an "Aqua Glass" virtual cable and an "Aqua Glass"
  strip hearing it, routed to the first bus that plays to a device.
  - One step at a time, each using the engine's answer.
  - Existing ones are reused by name; nothing else in the mix is changed.
  - Without usbip-win2 it explains why instead of trying.
- **Play through the channel:** Aqua Glass switches its output to "Speakers (Aqua Glass)"
  and reopens it when the cable reappears.
  - Spotify Soloist is found through Tidepool's session list and moved there with
    `set_app_device`. Tidepool asks the user to allow that.
  - Turning it off restores the previous device and Soloist's default.
- **Channel controls in Aqua Glass:** level (strip fader) and mute.
- **EQ in Tidepool:** the EQ page's 10 bands drive the channel's graphic EQ (31.5 Hz…16 kHz,
  one octave — the same bands).
  - Bass boost becomes a 120 Hz low shelf on band 1 of the strip's parametric EQ.
  - Pre-amp becomes strip gain, and balance becomes strip pan.
  - Only changed values are sent.
  - Aqua Glass's own DSP stays flat while Tidepool processes, and takes over again if
    Tidepool goes away. **The EQ now reaches Spotify songs played by Soloist.**

### Tests
- `tests/tidepool_e2e.rs`: the client against a fake engine speaking the documented
  protocol over TCP:
  - setup commands and their order;
  - idempotence (setup again reuses the cable and strip);
  - the cable device found by name;
  - EQ/shelf/gain/pan values on the strip;
  - flattening;
  - cables unavailable;
  - permission prompts;
  - offline reasons.
- The app UI was also driven against a stand-in engine (`AQUA_TIDEPOOL_TCP`, a
  development hook in non-Windows builds only): setup from the button, the output switch
  and the EQ commands.

### Not verified
- Against the real Tidepool engine on Windows: neither Windows nor Tidepool can run in
  this build environment.

## 0.10.2 — 2026-11-25 (search in portrait mode)

### Fixed
- **Portrait mode had no search box.** The Search page said "type in the search box
  above", but that box only existed in landscape's top bar.
  - Portrait's Search page now starts with a full-width search field, using the same
    component as landscape (search icon, service-filter button, Enter to search).
  - Tapping Search in the bottom bar puts the cursor in it.
- Search results on narrow windows no longer squeeze the album name into the play button:
  below 560 px the album column is hidden.

### Added
- A clear (✕) button in the search field, in both layouts.

## 0.10.1 — 2026-11-24 (listener counts on artist pages)

### Added
- **Listener counts on artist pages**, e.g. "6,012,345 listeners · 812,345,678 plays ·
  Last.fm", under the artist's name for Spotify and local artists (with a Last.fm key).
  - They come from the same Last.fm `artist.getInfo` request as the biography, so there
    is no extra request.
  - These are Last.fm's all-time figures, labelled as such, with a tooltip.
- **Why not Spotify's monthly listeners:** the Spotify Web API doesn't provide them, and
  since February 2026 it doesn't return follower counts either. Taking them from
  Spotify's web player would mean scraping, which Aqua Glass doesn't do.

## 0.10.0 — 2026-11-22 (portrait volume, artist pages fixed, Essential Mode)

### Fixed
- **Artist pages didn't load for Spotify artists.** Since Spotify's February 2026 Web API
  changes, *Get Artist's Albums* accepts at most `limit=10`; Aqua Glass asked for 50, so
  the request was rejected and the page stayed empty or showed an error.
  - Albums and Singles & EPs are now fetched separately (`album_group` was removed from
    album objects) in pages of 10.
  - Also corrected to the documented limits: playlist items (50, was 100) and track search
    (≤ 10).
- **Artist pages also load:**
  - artist details (artwork, genres);
  - "Popular on Spotify": the artist's best search matches, because Spotify removed *Top
    Tracks*;
  - with a Last.fm key, similar artists and a biography.

  Related artists, followers and popularity are not shown: Spotify removed or deprecated
  them.
  - Every section loads independently; a failure shows a note and the rest stays.
  - **Retry** reloads the page.
  - Looking an artist up by name now shows an error with Retry instead of spinning
    forever.
  - Pages are cached (at most 12) so revisiting doesn't re-request.
- **Artist names are links everywhere:** Now Playing (landscape), track rows (search,
  playlists, albums, artist pages), the queue, the side panel and album headers. Local
  artists get their own page (songs, albums, Play / Shuffle) instead of a search.

### Added
- **Volume control in portrait mode**, under the transport, sized to the column. It's the
  same control as the player bar, the mini-player (which had none) and Essential Mode:
  - vector speaker icon whose waves follow the level, click to mute;
  - wheel over it to change the volume (5 % per notch on Windows; X11 sends two steps per
    click);
  - percentage shown while hovering or dragging;
  - moving the volume while muted unmutes.

  All layouts read the level from the engine, so they always agree; it reaches the active
  backend (Soloist included).
- **Essential Mode**: a small resizable window with only the song title, shuffle,
  previous, play/pause, next, repeat and volume.
  - Enter or leave it with `Ctrl+Shift+M` (in-app only — not registered globally, because
    other apps such as Discord use it), Settings › Appearance › Layout, the "…" menu or
    the tray.
  - Entering it releases resources:
    - cover and background textures and decoded images;
    - page data, other lyrics and in-memory playlist track lists;
    - the visualizer feed.

    Freed memory is handed back to the OS once the renderer has destroyed the textures.
  - Suspended while it's on: lyrics requests, library auto-sync, animated background,
    animations, mini-player/overlay windows. It redraws only on changes.
  - Playback, queue, Similarity Radio, hotkeys, media keys and history continue.
  - Leaving restores window size/position/maximized, page, theme and animations. No
    setting is changed.
  - Options in Settings › Performance › Essential Mode:
    - auto-enter after N idle minutes, or when minimized (both off);
    - restore layout on exit;
    - always on top;
    - remember size.

    Discord Rich Presence was removed in 0.7.4, so there's no option for it.
- `bench/essential_bench.py`: landscape vs portrait vs Essential under identical playback,
  a browse-then-Essential scenario and a 20-cycle switching test. Results in
  docs/BENCHMARKS.md:
  - Essential **42.9 MB** private working set vs 45.7 MB landscape;
  - **1.65 %** vs 9.3 % of one core;
  - −4.3 MB after browsing covers;
  - no growth over 20 switches.
- Similarity Radio logs each refill / empty result (diagnostic log).

### Changed (polish)
- Settings › Appearance now holds the Layout section (Auto / Landscape / Portrait /
  Essential Mode), followed by its own "Theme and player bar" section; General points there.
- One header style for albums and playlists:
  - larger artwork and title, with a small "Album"/"Playlist" label;
  - album artists are links inside the header.
- One Play / Shuffle pill pair on playlist, album and artist pages. Albums now show a
  loading line, and an error with Retry.
- Provider tags are fixed-size pills (they stretched to the row height in track lists).
- In landscape, pages no longer add their own "‹ Back" button next to the top bar's
  back/forward arrows; portrait keeps it, since it has no arrows.
- Detailed Diagnostics:
  - shows CPU (share of all cores) and Essential Mode status;
  - lists Spotify Soloist as a helper process when it's the backend.
- The default theme already uses the requested palette (`#0B1517` background … `#62D6B2`
  accent); themes, accents, fonts, rounding, spacing and every other customization are
  unchanged.

## 0.9.2 — 2026-11-17 (portrait mode on vertical monitors)

### Changed
- **Auto layout also picks portrait for tall windows**, e.g. maximized on a rotated
  1080×1920 monitor (≈1080×1840 → portrait). Rule: height ≥ 1.4 × width switches to
  portrait; it switches back below 1.25 × width (hysteresis, no flicker while resizing). The
  existing width rule (portrait below 720 px, back above 800 px) is unchanged. Half of a
  vertical monitor (1080×920) or a tall-ish window on a normal monitor stays landscape.
- Choosing *Portrait* in the "…" menu or Settings › General no longer shrinks a window that
  is already tall to 400×860.

## 0.9.1 — 2026-11-16 (EQ controls that silently did nothing; settings never saved while running)

Investigated with a local file playing in the real app (Settings › Audio driven with
xdotool, device output recorded from the PulseAudio monitor and measured by FFT). The DSP
itself worked; two bugs sat around it.

### Fixed
- **EQ presets, band sliders and the bass-boost amount did nothing out of the box.** They
  only reach the audio while the *Equalizer* / *Bass Boost* switches (under "Optional
  audio processing", further down the page) are on, and every preset ships with both off.
  Recorded: clicking "Bass" changed the page but not the output (62 Hz stayed at −21.94 dB).
  Now adjusting a band, choosing a preset other than Flat, or moving the bass-boost amount
  turns the matching switch on, with a toast saying so. It goes through the normal toggle
  path, so the RAM-warning confirmation still applies. The page itself is unchanged. Pre-amp
  and balance were never gated and worked already.
- **Settings were only saved on a clean exit.** The sidebar-width tracker measured the
  panel's inner width + margins, which came out 3 px short of the width it had set. The
  stored width shrank by 3 px per frame down to the 200 px minimum and then marked the
  settings as changed on every frame. The 800 ms "save after changes stop" never fired, so
  a crash, kill or shutdown lost every change since start-up, EQ included. It now measures
  the panel's outer width, the same quantity it sets. Idle, settings are no longer marked
  changed.

### Verified (local file, real GUI)
- Bass preset: +5.53 dB at 62 Hz. Bass boost: a further rise matching the engine's curve
  (predicted vs measured +15.64 dB at 62 Hz for preset + 11 dB shelf). Balance 0.15: left
  −1.41 dB.
- After `kill -9` and a restart the settings file had `eq = true`, `bass_boost = true`, the
  preset, bass amount and balance, and the recorded output was identical.

## 0.9.0 — 2026-11-16 (built-in EQ; Equalizer APO integration removed)

### Changed
- **The equalizer runs entirely inside Aqua Glass** (`src/audio/dsp.rs`). It uses the same
  EQ page, presets, sliders, bass boost, pre-amp and balance as before. The chain is
  pre-amp → 10 peaking bands (Q 1.41) → 120 Hz bass shelf → balance, applied in the
  output callback before the audio goes to Windows.
  - **Lock-free settings:** the UI publishes them through a sequence lock over atomics.
    The audio thread never waits, and the old `Mutex::try_lock` is gone.
  - **Stability:** RBJ biquads in f64 (transposed direct form II). Frequency, Q and gain
    are validated, coefficients are pole-checked, and denormals are flushed.
  - **Click-free changes:** gain, frequency and Q glide over a ≈10 ms time constant in
    32-frame steps. Coefficients are recalculated only for bands that are moving.
    Turning the EQ off fades it to flat, after which processing is skipped and the audio
    is bit-exact.
  - **Device changes:** a new output stream (start-up or another device) starts directly
    at the current settings, at that device's sample rate.
  - **Clipping:** the existing soft clip, for peaks above 0.95 only, is kept. Nothing is
    lowered automatically; Settings › Audio now says how far to lower the pre-amp when
    the boosts exceed it.
- The audio callback's scratch buffer is allocated up front, so it doesn't allocate on
  the real-time thread.

### Removed
- **Equalizer APO integration:** `src/eqapo.rs`, the "Equalizer engine" choice,
  Connect/Disconnect, "Only while playing" and "Flat on exit". Aqua Glass no longer reads,
  writes or detects anything of Equalizer APO's.
- Spotify songs played by **Spotify Soloist** are no longer equalised. Soloist outputs its
  audio itself, and only Equalizer APO could reach it. The settings page says so.

### Migration
- EQ gains, preset, bass, pre-amp, balance and the EQ / bass on-off state load unchanged
  from 0.8 settings files. The `eq_engine`, `apo_only_while_playing` and
  `apo_flat_on_exit` keys are dropped.
- People who had chosen the Equalizer APO engine get a one-time note in Settings › Audio.
  Aqua Glass doesn't touch Equalizer APO's files, so the note explains how to remove the
  `Include: aqua-glass.txt` line from its `config.txt` themselves.

### Tests and measurements
- New DSP tests:
  - measured response vs curve at 44.1, 48 and 96 kHz;
  - stereo separation;
  - click-free changes;
  - fade-to-bypass;
  - stream start at the current settings;
  - invalid values;
  - torn-read-free lock-free hand-over;
  - settings migration.
- `examples/dsp_bench.rs`: CPU per callback and allocation count. Same cost as 0.8
  (≈0.15 % of one core with everything on), zero allocations.
- `bench/eq_bench.py`: records the real output while another app plays on the same
  device. The EQ changes Aqua Glass' tones exactly as predicted (to 0.01 dB) and leaves the
  other app's tone unchanged. App-level CPU and memory with the EQ on vs off are within
  run-to-run noise. See docs/BENCHMARKS.md.

## 0.8.0 — 2026-11-16 (Adaptive Portrait Mode)

### Added
- **Portrait layout** for narrow windows: Auto below 720 px, back above 800 px (hysteresis),
  or forced from the "…" menu / Settings › General. Forcing portrait resizes the window to
  400×860 and leaving it restores the previous size. The minimum window width is now 360 px.
  - Header with RAM indicator, search and settings.
  - **Playing** screen: large artwork; clickable title (album) and artists (artist page);
    like; progress; the vector player controls.
  - Queue / Lyrics / Discover tabs, of which only the active one is built; the choice is
    remembered.
  - A mini player on other pages and a bottom bar (Playing, Home, Search, Library).
- **Memory rules:**
  - Same engine, providers, radio, library and artwork cache as landscape; nothing is
    duplicated and playback continues through layout switches.
  - No sidebar, side panel or visualizer in portrait (the audio tap stays off).
  - The queue is virtualised (`show_rows`), so only visible rows exist and request artwork.
  - Cover textures not shown in the last second are released on every layout switch.
- **Small list thumbnails:** rows in the queue, song lists, playlists and the player bar
  use 128 px textures (`Kind::Thumb`) instead of full 300 px covers, in both layouts.
- **`bench/layout_bench.py`:** landscape vs portrait under identical playback conditions,
  measuring private working set and private bytes, with and without cover art. Results are
  in docs/BENCHMARKS.md:
  - Without covers, portrait is 1.3–1.5 MB smaller.
  - With covers, portrait is 0.3–0.7 MB larger; it shows queue thumbnails that landscape's
    Now Playing doesn't. Before the thumbnail change this was +3.3–3.6 MB.
  - Both layouts use about 43–45 MB.

## 0.7.4 — 2026-11-16

### Removed
- **Discord Rich Presence:** the module, its settings category and toggles, the Application
  ID setting and the `discord-rich-presence` dependency. Older settings files with Discord
  options load normally; those options are dropped.

### Added
- **Equalizer APO: "Only while Aqua Glass is playing"** (on by default). Equalizer APO works
  on the whole output device after Windows mixes all apps, so it can't single out one
  program. With this option the EQ is applied while Aqua Glass plays and set to flat
  when you pause or stop, so other apps are affected only while your music plays.

## 0.7.3 — 2026-11-16 (EQ for Spotify through Equalizer APO)

### Added
- **Equalizer engine: Equalizer APO** (Settings › Audio). Aqua Glass' EQ, bass boost, preamp
  and balance can drive [Equalizer APO](https://sourceforge.net/projects/equalizerapo/), a
  system-wide equalizer, so they also shape Spotify songs played by Spotify Soloist.
  - Finds Equalizer APO through its registry entry (`ConfigPath`) or the default folder.
  - **Connect** adds one line, `Include: aqua-glass.txt`, to Equalizer APO's `config.txt`,
    after a one-time backup (`config.txt.before-aqua-glass`). **Disconnect** removes exactly
    that line; tested to restore `config.txt` byte for byte. Nothing in Equalizer APO's
    folder is touched before Connect.
  - Aqua Glass only rewrites its own `aqua-glass.txt` (peaking filters per band, a
    120 Hz low shelf for bass, preamp, balance via `Copy:`), which Equalizer APO reloads by
    itself. Changes are written 150 ms after a slider stops moving, so dragging doesn't
    make Equalizer APO reload 60 times a second.
  - Headroom: the overall level is lowered by the real peak of the combined EQ and bass
    curve, computed from the filter responses, so boosts don't distort. Settings shows the
    amount.
  - Aqua Glass' own processing turns off while connected, so local files aren't processed
    twice. By default the EQ goes flat when Aqua Glass closes (optional).
- Tests: config rendering, the headroom calculation, connect/disconnect. Under Wine, with a
  simulated Equalizer APO install: detection, Connect, live updates from presets and slider
  drags, flat on exit, re-apply on start and Disconnect.

## 0.7.2 — 2026-11-15

### Fixed
- **EQ, bass boost, preamp and balance now change the sound immediately.** They used to run
  in the decoder, before the ~0.5 s playback buffer, so every change was heard only after
  the buffer drained. They now run in the audio callback on what is about to be heard,
  picking up new settings without blocking (`try_lock`). Per-track ReplayGain stays with
  the track's samples. Test: a +6 dB preamp and a 9 dB bass boost on a 60 Hz tone change
  the very next buffer, with a full second of audio already queued.

### Changed
- Settings › Audio and Quick settings now state that Spotify songs played through Spotify
  Soloist aren't affected by Aqua Glass' EQ, bass, balance, preamp or visualizer: Soloist
  outputs its audio straight to Windows. The provider table says the same.

## 0.7.1 — 2026-11-15

### Fixed
- **Player controls were vertically offset.** Shuffle and previous sat about 4 px higher
  than next and repeat. They were laid out before the 40 px play button set the row height,
  and the emoji glyphs carried their own offsets. The transport icons (shuffle, previous,
  play/pause, next, repeat, repeat one) are now drawn as vector shapes in equally tall
  buttons. Measured on screen: all centres within half a pixel.

### Added
- **Clickable song title and artists in the player bar.**
  - The title opens the song's album (Now Playing when the album is unknown).
  - Each artist name opens that artist's page, with an underline and a tooltip on hover.
  - Older tracks saved without artist ids are looked up by name on Spotify (a failed
    lookup isn't retried in a loop).
  - Local-file artists open a library search.
- Spotify tracks now keep their artist ids (`Track::artist_ids`, omitted when empty, so
  older files still load).

## 0.7.0 — 2026-11-15 (Spotify playback through Spotify Soloist)

### Why
Spotify refuses librespot's audio-decryption keys for many accounts (`error audio key 0 1`,
librespot issue #1649, unresolved). Songs then load, can't be decrypted and skip instantly.
This can't be fixed in Aqua Glass.

### Added
- **Spotify Soloist backend** (default): Spotify's official headless player, used through
  its documented local WebSocket API.
  - Aqua Glass keeps its own queue, so manual picks still play before radio picks and
    Similarity Radio's 15 / refill-at-5 behaviour is unchanged.
  - Play, pause, resume, seek and volume go to Soloist.
  - Track changes, play state and position come back from Soloist's events. When Soloist
    moves on (end of song, autoplay, a skip in the Spotify app), Aqua Glass continues with
    its own next song.
- **Process management:**
  - starts Soloist hidden, with `--ws 127.0.0.1:0`, a private data folder and a 500 MB
    cache cap, and reads the port from `ws.port`;
  - refuses non-loopback endpoints;
  - ties Soloist to a Windows job object so it stops with Aqua Glass, even after a crash;
  - reports exit code 10 as an expired build;
  - optionally attaches to a Soloist you run yourself.
- **Settings › Music Services › Spotify playback:**
  - backend choice and a setup guide with links to Spotify's downloads and API key pages;
  - soloist.exe picker and the build's expiry, read from `--version` (warns at 14 days);
  - API key stored in Windows Credential Manager;
  - device name, data folder and restart button;
  - security notes.
- Performance page: Soloist's memory and the Aqua Glass + Soloist total versus the target.
- Tests:
  - the integration runs against the **real** Soloist binary (process start, endpoint
    discovery, auth_state, "requires authentication" error, loopback bind, shutdown);
  - the engine runs against a protocol-accurate fake Soloist (queue order with manual and
    radio picks, end-of-track detection, pause vs. end, controls, unpaired state).

### Changed
- librespot is now optional (Settings › Music Services). When Spotify refuses its audio
  key, playback stops at once with an explanation instead of skipping through the queue.
- Skip errors stay visible after the next song starts.

## 0.6.2 — 2026-11-15

### Fixed
- **Spotify songs skipped without playing (most visible with Similarity Radio).**
  - When librespot couldn't *preload* the next song, it reported "unavailable" with the
    *current* song's request id, and Aqua Glass skipped the current song. Each skip made
    the radio refill, so it never ended.
  - Failures of the preloaded track are now told apart by track id and ignored.
  - Late events from earlier requests are ignored by request id.
  - "End of track" before any audio arrived now counts as a failure instead of a
    finished song.
- **No more endless skipping:** after 3 Spotify songs in a row fail to play, playback
  stops with an error instead of racing through the queue.
- **The reason is shown:** the player shows librespot's own error message (for example
  an audio-key or fetch error) instead of a generic "unavailable".
- Spotify tracks without a `uri` field (some 2026 API responses) are now played by id.

## 0.6.1 — 2026-11-15

### Fixed
- **Crash right after signing in to Spotify** (found with the 0.4.1 crash report): connecting
  Spotify playback panicked with "there is no reactor running". librespot's `Session::new`
  needs the Tokio runtime context and was created outside it. This affected every
  Spotify playback connection, with or without your own Client ID. The session is now
  created inside the runtime. Player commands and shutdown also run inside it, and the
  runtime is dropped last.
- Added a regression test that connects playback with a dummy token: it reproduced the
  exact panic before the fix, and now fails cleanly while the engine keeps working.

## 0.6.0 — 2026-11-15 (YouTube Music removed)

### Removed
- **YouTube Music support.** Google offers no audio API for third-party apps, so YouTube songs
  could only open in the browser. Removed:
  - the YouTube Data API client;
  - Google sign-in and YouTube library sync;
  - YouTube search and liking;
  - YouTube as a Playlist Transfer destination, a Similarity Radio provider and a
    playback hand-off target;
  - the related settings.

  Aqua Glass is now a Spotify and local-files player.
- The "playing in the browser" player state and its notices.

### Changed
- On the first start of 0.6, Aqua Glass removes:
  - the stored Google credentials (refresh token and client secret) from Windows
    Credential Manager;
  - the cached YouTube library;
  - YouTube plays from the listening history.

  Nothing else is touched. A `youtube-removed` marker file records that this ran.
- Old data still loads:
  - `settings.toml` with YouTube keys loads with every other setting intact;
  - a radio provider or preferred provider of "YouTube" becomes Automatic or Spotify;
  - YouTube entries in a saved queue show "no longer supported";
  - sync data with YouTube tracks still decodes (schema 1 unchanged).
- "Find on the other service…" became "Find on Spotify…" for local files.
- Playlist Transfer copies into Spotify, from local folders or exported JSON/CSV/M3U files.
- The internal track type keeps a legacy `YouTube` value only so older files keep working.

(There is no 0.5 release; the version jumps from 0.4.1 to 0.6.0.)

## 0.4.1 — 2026-11-15 (crash diagnostics)

### Fixed
- With your own Spotify Client ID, the saved Spotify sign-in was not restored at startup:
  the app only looked for the default-app sign-in.

### Added
- **Crash reports.** Release builds used to close silently on an internal error. Now the
  error, where it happened and the thread are written to `crash.log` in the data folder,
  and a message box shows them. Unhandled Windows exceptions (access violation, stack
  overflow) are logged too. On the next start the app mentions the report once and keeps
  it as `crash-last.log`.
- `--safe-mode`: start without restoring the Spotify/YouTube sessions and the saved queue.
- `--debug-log`: diagnostic logging to `aqua-glass.log` for this run, even when the
  "Diagnostic Logging" setting can't be reached.
- `--crash-test`: triggers a deliberate crash to check that reporting works.

## 0.4.0 — 2026-11-14 (architecture preparation for mobile and cross-device sync)

No new user-facing features and no change in behaviour, except that a restored queue now
remembers which songs were added manually and which were Similarity Radio picks. Nothing
new runs in the background; there is no sync server, sync client or device discovery.

### Changed
- **Cargo workspace.** Portable code moved into crates the Windows app re-exports:
  - `aqua-core`: models, queue, history, library, matching, playback interface, sync
    models. It has no UI, audio or OS dependencies and compiles for `aarch64-linux-android`.
  - `aqua-providers`: Spotify, YouTube, Last.fm, lyrics, OAuth and the rate limiter.
  - `aqua-radio`: Similarity Radio.
- Platform hooks: secret store (Windows Credential Manager adapter), data directory and
  browser launcher are installed by the desktop app at startup.
- `PlaybackControl` trait: the desktop engine implements it, and Similarity Radio now
  drives playback only through it.
- Queue entries carry their origin (context / manual / radio). The saved session (v2)
  keeps the origin; v1 session files are still read.
- Radio preferences have a portable form (`RadioPrefs`) shared by the desktop config and
  the runtime radio settings.

### Added
- `aqua_core::sync`: versioned (schema 1), serde-serialisable models for:
  - listening state, queue state and library state (playlists, favourites, saved albums,
    saved recommendations, history);
  - shareable settings and device identity;
  - playback-handoff offers and planning;
  - an offline outbox.

  Merges are deterministic (hybrid logical clocks, last-writer-wins with tombstones,
  item-level playlist merge). Payloads contain no secrets and no local file paths.
- `aqua-glass.exe --export-sync-snapshot [file]`: writes this PC's data in the sync format.
  It runs once and exits, without any network access.
- `scripts/check-portable.sh`, a frozen schema-1 compatibility fixture, and tests for
  serialization, queue-state preservation, conflict handling and handoff.
- Docs: `docs/future-mobile-architecture.md` and `docs/sync-server.md` (a proposed
  self-hosted server; not implemented).

## 0.3.2 — 2026-11-14 (Spotify rate limiting)

### Fixed
- **One shared limiter per service** (`services/ratelimit.rs`): request pacing (Spotify ≈ 3
  req/s, small burst) and a single global cooldown. A 429 now pauses *all* Spotify requests
  for exactly the `Retry-After` time (exponential back-off when absent). Before, each thread
  retried on its own and long waits were capped at 30 s, which tends to prolong Spotify's
  throttling.
- Background work (sync, radio, transfer) yields to interactive actions and waits out
  cooldowns; interactive actions fail fast with "requests resume in N s" instead of freezing.
- Fewer requests:
  - Liked Songs / saved albums / followed artists are re-downloaded only when a
    1-request check shows a change.
  - Similarity Radio is limited to 12 Spotify searches per refill, and remembers lookups
    (hits and misses) across refills.
  - Identical searches are cached for 5 minutes.
  - Automatic sync now runs at most every 15 minutes.
  - A sync that hits a long rate limit pauses and continues next time; transfer matching
    stops instead of marking every remaining song "unmatched".
- **Own Spotify app for the Web API**: with your own Client ID, library/search/sync use your
  app's private quota while Premium playback keeps using librespot (two sign-ins, once). The
  setup steps are now shown prominently in Settings › Music Services, with live rate-limit
  status, and the sidebar shows "Spotify paused N s" during a cooldown.

## 0.3.1 — 2026-11-14

### Fixed
- **Clipboard**: eframe's `clipboard` feature had been disabled together with other default
  features, so "Copy report" (and any copy from Aqua Glass) only reached an internal
  clipboard, and Ctrl+V could not paste text copied from other apps (e.g. a Last.fm API key).
  System clipboard support is re-enabled; verified on Linux/X11 and with the Windows build under Wine.
- "Copy report" now confirms with a notification; added "Open report file".
- Notifications no longer show file paths as `<redacted>` (the token scrubber treated long
  paths as secrets).
- The self-test report area shows the whole report instead of ~4 lines.
- The key-storage message no longer claims Windows Credential Manager on non-Windows dev builds.

## 0.3.0 — 2026-11-14 (reference design + Last.fm live testing)

### Changed — matched to the supplied Aqua Glass concept image
- Sidebar: pill-shaped active item (seafoam tint + border), larger rows, divider before
  Settings, RAM Usage card (chip icon, MB / target, seafoam bar, opens Performance).
  The playlist list in the sidebar is now optional ("Playlists in Sidebar", off by default).
- Top bar: back and **forward** buttons; centred search pill with a filter button (service
  filter + account status) replacing the chips.
- Home: large greeting, featured banner (blurred cover backdrop, sharp cover, Play pill,
  import, pager dots — built only from your own playlists/top mix), art-first cards without
  boxes, landscape cards for Made For You / Top Mixes, "Show all ›".
- Bottom player: seafoam circular play/pause, frameless icons, expand (Now Playing) button.
- Right panel: rounded card with a Queue / Similarity Radio / Lyrics segmented control;
  Now Playing row with like; "Up Next (n)" with shuffle/repeat; artwork rows with durations.
- New optional "Subtle Background Gradient" (static, no textures or repaints; on in
  Balanced and above).

### Added
- `radio::self_test` live check of Similarity Radio against the real Last.fm API, available
  as `aqua-glass.exe --radio-selftest ["Artist" "Title"]` (prints in the terminal, saves a
  report, exit code), as a **Run self-test** button in Settings › Playback › Similarity
  Radio, and as ignored `cargo test --test lastfm_live` tests. Guide: docs/TESTING-LASTFM.md.

## 0.2.0 — 2026-11-14 (redesign + Similarity Radio)

### Changed — interface redesign
- New default palette: dark aqua surfaces (#0B1517 / #101D1F / #172729 / #203436) with
  seafoam (#62D6B2) and aqua (#36B8AC) accents used only for active navigation, progress,
  enabled switches, selected controls, radio indicators and the RAM bar.
- Collapsible icon sidebar with understated branding (small droplet + small name; the
  droplet in collapsed mode is optional), navigation incl. new **Discover** page, a compact
  list of your playlists, and the compact RAM indicator (usage / target / state bar).
- Top bar with a prominent search field, back button and provider filter chips.
- Home: greeting, quick tiles, and card rows (Recently Played, Favorite Playlists, Made For
  You, Recently Added, Your Top Mixes, Discover New Music, Recently Imported Spotify
  Playlists, Local Music) — each shown only when real data exists; 2–8 cards per row
  adapting to the window, sidebar and right panel; hover play buttons.
- Compact bottom player: artwork/title/artist/like · controls + progress · queue,
  lyrics, output device, volume, mini-player, quick settings.
- Optional right panel (Queue & Radio / Lyrics / Now Playing), closed by default.
- Search results with artwork rows; Now Playing centred on large artwork.
- Settings: compact category navigation, grouped cards, switch toggles, RAM badges kept on
  every optional feature; Performance page with summary cards and a collapsible
  "Detailed Diagnostics" section; measured costs listed separately from estimates.
- No social / Friend Activity features exist (none were ever added).

### Added
- **Automatic Similarity Radio**: playing a single song from search starts radio with that
  song as seed (configurable: also from artist/album pages); ~15 recommendations, refilled
  below 5; endless mode; four discovery strengths (Familiar, Balanced, Adventurous, Deep
  Discovery) that use the Last.fm similarity graph differently; rules for unheard songs,
  recently played, duplicates, repeated artists, learning from likes/skips, staying close to
  the original seed; preferred provider. Recommendations are only queued when they resolve
  to a playable track (local library, or Spotify with Premium playback); manual queue items
  always play first; radio never replaces playlist/album playback. Without a Last.fm API key
  it falls back to same-artist/same-album songs and says so. Panel controls: on/off,
  Refresh, More Like This, Stay close, Save queue as playlist.
- Local listening history (500 plays, stays on the PC) powering Recently Played, Top Mixes
  and the radio rules; clearable.
- Embedded cover art for local files.
- Output device menu in the player bar.

### Fixed
- Placeholder artwork glyph was rasterised at up to ~180 px, growing the font atlas; capped
  (Now Playing private memory 50 → 43 MB).
- Similarity rule refinement: three skips drop an artist for the session, but never the
  seed's own artist (found by the end-to-end radio test).

## 0.1.0 — 2026-11-14 (first build)

### Added
- Native egui/eframe (OpenGL) application shell: Home, Search, Library, Playlists, Artists,
  Albums, Now Playing, Queue, Playlist Transfer, Settings; persistent playback bar;
  service filter; application menu; toasts; virtualized track lists.
- Playback engine on its own thread with one shared audio pipeline (cpal/WASAPI):
  queue, shuffle, repeat (off/all/one), seek, gapless hand-off, fades, volume/mute,
  device selection and automatic recovery when a device disappears.
- Spotify: OAuth PKCE sign-in, refresh-token storage in Credential Manager, profile,
  playlists (2026 `items` and legacy `tracks` formats), Liked Songs, saved albums,
  followed artists, recently played, search, album/artist pages, like, playlist creation;
  Premium playback through librespot 0.8 with a custom sink.
- YouTube Music via YouTube Data API v3: OAuth with the user's Google Desktop client,
  playlists, liked music, search, durations, like, playlist creation/insertion,
  revocation on disconnect; playback opens YouTube Music/YouTube in the browser.
- Local files: MP3/FLAC/Ogg/WAV/AAC playback (symphonia), tag scan, albums, ReplayGain,
  command-line / "Open with" support.
- Library import (all / selected / liked / albums / artists), manual and automatic sync
  using snapshot ids, rate-limit handling, conflict detection (removed upstream, large
  shrink) with backups; strictly read-only towards the services.
- Playlist Transfer: matching with ISRC/title/artist/album/duration and version
  detection (live, remix, remaster, acoustic, cover, clean/explicit…), preview with
  matched/ambiguous/unmatched counts, manual replacement, quota warning for YouTube,
  source backups, logs, removal of created playlists; JSON/CSV/M3U export and restore.
- Settings: 17 categories, search, 64 individually toggleable features each with RAM
  rating, estimate vs. on-device measurement, dependencies and reset; presets (Minimal,
  Balanced, Enhanced, Fully Customized, Custom, user presets with export/import);
  Disable All Visual Customizations + restore; export/import/reset of settings;
  versioned TOML with migration.
- Performance dashboard: private working set, peak, private bytes, CPU, caches, FPS,
  background tasks, RAM budget bar and history; configurable soft RAM target (default
  200 MB); RAM warnings; automatic memory optimizer.
- Theme engine (declarative TOML) with 8 built-in themes and live editor (save, duplicate,
  rename, export, import, reset); custom fonts; translucent panels; Windows 11 acrylic.
- Backgrounds: custom image, album art, blur, dimming, opacity, scaling modes,
  animated gradient, parallax, cross-fade transitions.
- Lyrics from LRCLIB: synced/unsynced, word-by-word, offset, fullscreen, mini-player and
  overlay line, prefetch, styling options.
- Audio: 10-band EQ with presets, bass boost, balance, pre-amp, normalization, buffer size,
  streaming quality.
- Visualizer: bars, waveform, circular, minimal; FPS, sensitivity, smoothing, colors, size,
  artwork colors, reduced motion, player-bar spectrum; FFT only while visible.
- Discord Rich Presence with all privacy sub-options and rate limiting.
- Mini-player (3 layouts, opacity, always on top, remembers geometry) and desktop overlay
  (click-through, opacity, position, font size).
- Shortcuts editor with conflict detection, global hotkeys, media keys/SMTC, tray menu,
  minimize/close to tray, start with Windows, toast notifications.
- Tests (unit + audio integration), memory benchmark and soak scripts, docs.

### Fixed during development
- Gapless hand-off re-queued a track when a track was shorter than the output buffer.
- Overlay/mini-player forced continuous repaints while the main window was visible.
- Startup crash when the player-bar visualizer drew before its first FFT frame.
- Missing glyphs with egui 0.37 default fonts (enabled monochrome emoji fonts).
- Saved shuffle/repeat state was not applied to the engine at startup.
