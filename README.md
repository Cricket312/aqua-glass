# Aqua Glass

A native, lightweight music client for Windows 11 written in Rust (egui/eframe + OpenGL).
It combines your **Spotify** library (with Premium playback) and **local files** in one
interface, with a
searchable settings menu where every optional feature can be switched off and shows its
RAM impact.

* No Electron, no Chromium, no embedded browser, no helper processes.
* Measured: **~41–42 MB private memory idle / during playback, ~43–45 MB with the richest
  presets**, Discovery Radio ≈ +4 MB while active (Linux development environment, see
  [Benchmarks](docs/BENCHMARKS.md)). The default soft target is 200 MB.
* **Discovery Radio**: play one song and recommendations keep coming, from free and open
  ListenBrainz / MusicBrainz data (no account or key), with a Discovery Strength slider and
  preferences learned locally.
* No telemetry, no analytics, no ads. Tokens live in Windows Credential Manager.

> **Status — please read.** Everything listed under "Verified" below was compiled, run and
> tested in this repository's development environment (Linux, virtual display, null audio
> sink). The Windows `.exe` is cross-compiled from Linux and was smoke-tested under
> **Wine 9** (UI, portable mode, tray icon, global hotkeys, local playback via WASAPI,
> auto-advance, command-line files) but has **not yet been run on a real Windows 11
> machine**; Spotify sign-in/playback has **not been tested
> against the live services** (no accounts or network access to those services were
> available while building). See [Known limitations](#known-limitations).

---

![Home](docs/screenshot-home.png)

![Discovery Radio](docs/screenshot-radio.png)

## Contents

1. [Installing](#installing)
2. [Connecting your services](#connecting-your-services)
3. [What works with which service](#what-works-with-which-service)
4. [Using Aqua Glass](#using-aqua-glass)
5. [Discovery Radio](#discovery-radio)
6. [Settings, RAM ratings and presets](#settings-ram-ratings-and-presets)
7. [Privacy and security](#privacy-and-security)
8. [Building from source](#building-from-source)
9. [Testing and benchmarking](#testing-and-benchmarking)
10. [Architecture](#architecture)
11. [Known limitations](#known-limitations)

Further reading: [Configuration reference](docs/CONFIGURATION.md) · [Testing Discovery Radio live](docs/TESTING-DISCOVERY.md) ·
[Benchmarks](docs/BENCHMARKS.md) · [Changelog](CHANGELOG.md)

---

## Installing

Download **`AquaGlass-Setup-<version>-x64.exe`** from the
[Releases page](https://github.com/Cricket312/aqua-glass/releases) and run it.

* **Install:** per-user, no administrator rights.
  * Choose the folder (default `%LOCALAPPDATA%\Programs\Aqua Glass`), and whether you
    want a desktop shortcut.
  * Aqua Glass appears in the Start menu and in *Settings → Apps → Installed apps*,
    where it can be uninstalled.
* **First run:** the installer isn't Authenticode-signed (that needs a paid certificate),
  so Windows SmartScreen may show *"Windows protected your PC"*. Click **More info → Run
  anyway**.
  * Updates installed from inside the app are verified with Aqua Glass's own signatures
    instead (see below).
* **Your data** (settings, library cache, themes, EQ presets, history) lives in
  `%APPDATA%\AquaGlass`, separate from the program files.
  * Sign-ins are in Windows Credential Manager.
  * Upgrades never touch them.
  * Uninstalling keeps them unless you tick *"Also delete my Aqua Glass data and saved
    sign-ins"*.
* **Coming from the portable version:** run the installer from the portable folder, or
  choose that folder on the "Portable copy" page.
  * Data in its `data` folder is copied over, without overwriting existing settings.
  * The portable folder is left as a backup.

**Portable alternative:**
1. Unzip `aqua-glass-<version>-windows-x64.zip` anywhere.
2. Run `aqua-glass.exe`.
3. To keep data next to the exe, create an empty `portable.txt` beside it; data then goes
   to a `data` folder there.

### Updates

* **Checking:** Aqua Glass checks GitHub Releases for a newer **stable, signed** version
  at startup (after 10 s) and every 6 hours.
  * Each check is two small HTTPS requests that send nothing about you.
  * Turn it off with *Check for Updates Automatically* in Settings › General. "Check for
    updates" still works by hand.
* **When an update exists:**
  * An "Update to X" button appears in the top bar.
  * *Settings › General › Updates* shows the release notes, a download with progress
    (pausable and resumable) and *Install update and restart*.
  * If music is playing, Aqua Glass asks first. You can also choose *Install when I quit*.
  * Nothing is downloaded or installed without your click.
* **What is accepted:**
  * Only versions newer than yours.
  * Only files whose Ed25519 signature matches the keys built into the app, and whose
    SHA-256 matches the signed manifest.
  * Drafts, prereleases and development commits are never offered.
* **When GitHub is unreachable:** Aqua Glass simply tries again later.
* **Portable copies** are offered the installer, which imports their data. **Development
  builds** only show that an update exists.

How releases are made and signed: [RELEASING.md](RELEASING.md).

Command line:

| Argument | Effect |
|---|---|
| `aqua-glass.exe song.mp3 other.flac` | Play these files (works with "Open with…") |
| `--minimized` | Start in the tray (or minimized if the tray is off); used by "Start with Windows" |
| `--page <home\|search\|library\|playlists\|albums\|artists\|local-files\|now-playing\|queue\|transfer\|settings\|performance>` | Start page |
| `--import-portable <folder>` / `--repair-autostart` / `--remove-user-data --confirm` | used by the installer and uninstaller (no window) |

## Connecting your services

### Spotify

Settings → Music Services → **Sign in with Spotify**. Your browser opens Spotify's normal
login page (OAuth 2.0 with PKCE, redirect to `http://127.0.0.1:8898/login`). No passwords or
cookies are ever entered into Aqua Glass.

* **Playback requires Spotify Premium** — this is enforced by Spotify. Library import,
  synchronization, search, export and transfer also work with Free accounts.
* **Playback goes through Spotify Soloist** (default since 0.7), Spotify's official
  headless player. See [Spotify playback with Soloist](#spotify-playback-with-soloist) below.
  The older built-in [librespot](https://github.com/librespot-org/librespot) player
  remains as an option. It is unofficial, and since late 2025 Spotify refuses its audio
  keys for many accounts, so songs skip without playing; Aqua Glass now detects this and
  says so. There is no DRM circumvention in Aqua Glass.
* **Rate limiting.** Spotify limits Web API requests *per app*. By default Aqua Glass uses
  librespot's public app, whose quota is shared with every librespot-based player, so heavy
  use elsewhere can get it throttled. Aqua Glass:
  * paces its requests;
  * pauses all Spotify calls for exactly as long as Spotify asks (`Retry-After`), showing
    "Spotify paused N s" in the sidebar;
  * skips unchanged playlists and collections when syncing, and caches lookups.

  If you still see throttling, **use your own Spotify app** (next point): library, search
  and sync then use your private quota. Playback isn't affected by Web API rate limits.
* Optional, recommended: use your own Spotify Developer app (Settings › Music Services ›
  "Use your own Spotify app"). Aqua Glass then signs in twice once: your app for the Web
  API, librespot's for playback.
  Register `http://127.0.0.1:8898/login` as redirect URI. Since **February 2026** Spotify
  Development-Mode apps need a Premium owner, are limited to 5 users, and have a reduced
  endpoint set (e.g. playlist `tracks` renamed to `items`; some catalog endpoints
  removed). Aqua Glass understands both the old and new response formats. librespot
  playback may reject tokens from custom client ids.
* Disconnecting deletes the stored refresh token. Spotify has no API to revoke a grant;
  remove the app at <https://www.spotify.com/account/apps/> to revoke it fully.

### YouTube Music (removed in 0.6)

YouTube Music support was removed in version 0.6. Google offers no audio API for
third-party apps, so YouTube songs could only open in the browser. On the first start of
0.6, Aqua Glass deletes the stored Google credentials, the cached YouTube library and
YouTube plays from the listening history. To keep YouTube Music playlists, *before*
upgrading use Playlist Transfer in 0.4.x to copy them to Spotify or export them as
JSON/CSV; 0.6's Playlist Transfer can import those files and match them on Spotify.
(Google Takeout's playlist CSVs contain only video ids, not titles, so they can't be
matched.)

### Spotify playback with Soloist

[Spotify Soloist](https://developer.spotify.com/documentation/soloist) is Spotify's
official headless Spotify Connect player. It runs as a separate background program
(no window) and plays the audio. Aqua Glass stays your only music interface: it keeps
its own queue, manual-queue priority and Discovery Radio, and tells Soloist which song
to play over Soloist's local WebSocket API.

Setup, once (Settings › Music Services › Spotify playback):

1. Download the **Windows x86_64** build from Spotify's
   [downloads page](https://developer.spotify.com/documentation/soloist/reference/downloads-and-updates)
   and extract the ZIP. Aqua Glass never bundles or redistributes Soloist.
2. Generate your **Soloist API key** at <https://developer.spotify.com/dashboard/soloist>
   (needs Premium; the key is for you only).
3. In Aqua Glass choose `soloist.exe`, paste the key and click **Save securely**. The key is
   stored in Windows Credential Manager. Aqua Glass starts Soloist in the background.
4. **Pair once:** open Spotify on your phone or PC (same network), tap the devices icon and
   choose **Aqua Glass**. Soloist remembers the pairing in its data folder
   (`<Aqua Glass data>\soloist`).

Details:

* **Updates:** Soloist builds stop working **90 days** after their build date (exit code
  10). Settings shows the days left and warns two weeks ahead. To update, download the
  new ZIP and replace `soloist.exe`. Keep the same data folder and it stays paired.
* **Security:**
  * Aqua Glass always starts Soloist with `--ws 127.0.0.1:0` and refuses to connect to a
    non-local address; Soloist's control socket has no authentication of its own.
  * Soloist accepts its API key only on the command line, so other programs on the PC
    that can list processes could read it while Soloist runs (a Soloist limitation).
  * Soloist announces itself on the local network for Spotify Connect pairing.
  * Aqua Glass ties Soloist to a Windows job object, so it also stops if Aqua Glass
    crashes.
* **What differs from in-app playback:**
  * Soloist outputs audio itself, so Aqua Glass' EQ, visualizer, normalization and
    crossfade don't apply to Spotify songs.
  * Songs don't play gaplessly: there is a short gap between songs.
  * The volume slider sets Soloist's volume.
  * Pausing or skipping from the Spotify app is reflected in Aqua Glass.
* **Memory:** Soloist is a separate process. The Performance page shows its memory and the
  combined total next to the 200 MB target. Measured here with the official Linux x86_64
  build, idle and unpaired: about 25 MB resident (≈3 MB of it private). Memory while
  streaming and on Windows has **not been measured yet**.

### Portrait mode

When the window is narrower than 720 px, or clearly taller than it is wide (height at
least 1.4 × width, e.g. maximized on a vertical 1080×1920 monitor), Aqua Glass switches
to a single-column **portrait layout** (Auto). It switches back above 800 px wide or below
1.25 × width tall. You can also force *Landscape* or
*Portrait* in the "…" menu or Settings › General; forcing portrait resizes the window to a
phone-like column and restores the previous size afterwards. The portrait screen has:

* a header with the RAM indicator, search and settings;
* the **Playing** screen: large artwork, clickable title (album) and artist (artist page),
  like, progress, the player controls, and one **Queue / Lyrics / Discover** tab at a time;
* a mini player on other pages, and a bottom bar (Playing, Home, Search, Library).
* a full-width search field at the top of the Search page (tapping Search puts the cursor
  in it).

It is the same app underneath: the player, music services, Discovery Radio, library and
artwork cache are shared, so switching never starts anything twice and playback continues
uninterrupted. Only what is visible is built:

* no sidebar, side panel or visualizer (the audio tap stays off);
* only the active tab is drawn, and the tab you picked is remembered;
* the queue is virtualised: only visible rows exist and load artwork, even with 500 songs
  queued;
* covers not on screen are released whenever the layout switches.

Measured memory for both layouts is in [docs/BENCHMARKS.md](docs/BENCHMARKS.md).

### Equalizer

The EQ is built into Aqua Glass and needs no other software. Settings › Audio has:

* the 10-band EQ (31 Hz–16 kHz, ±12 dB) and its presets;
* bass boost (a 120 Hz shelf);
* pre-amp and balance.

Processing runs as `pre-amp → EQ bands → bass shelf → balance`, inside Aqua Glass' own
audio output, before the audio is handed to Windows:

* Changes are heard within one audio callback (about 10 ms) and glide over about 10 ms,
  so dragging a slider doesn't click.
* With the EQ off and everything flat, the audio is passed through untouched.
* It only affects Aqua Glass' own audio, never other apps, the microphone or system
  settings. Measured on a shared device: another app's sound was unchanged to 0.01 dB.

What it doesn't cover:

* **Spotify songs played by Spotify Soloist.** Soloist sends its audio straight to Windows,
  so no EQ inside Aqua Glass can reach it. The EQ applies to local files, and to Spotify
  with the optional librespot backend.
* **Clipping protection lowers nothing by itself.** If the boosts push peaks over full
  scale, those peaks are gently soft-clipped. The settings page tells you how far to lower
  the pre-amp to avoid that.

Aqua Glass no longer reads or changes Equalizer APO's files (versions 0.7.3–0.8 could
drive it). If you connected Equalizer APO earlier, its `config.txt` still contains the
line `Include: aqua-glass.txt`. Settings › Audio shows a one-time note about it. To
remove it, delete the line in Equalizer APO's Configuration Editor, or restore
`config.txt.before-aqua-glass`.

### Local files

Settings → Music Services → Local files → add a folder. MP3, FLAC, Ogg Vorbis, WAV and
AAC/M4A are decoded natively. ReplayGain track gain is applied when "Volume
Normalization" is on.

## What works with which service

| Capability | Spotify | Local |
|---|---|---|
| Sign-in | OAuth PKCE (browser) | — |
| Playlists (own + followed), order, descriptions, artwork | ✔ | folder scan |
| Liked songs | ✔ | — |
| Saved albums, followed artists | ✔ | albums from tags |
| Recently played | ✔ | — |
| Search | ✔ | ✔ |
| Artist / album pages | ✔ | albums |
| **Playback inside Aqua Glass** | ✔ **Premium**, via librespot | ✔ |
| Play / pause / seek / next / previous / queue / shuffle / repeat | ✔ | ✔ |
| Like a track | ✔ | — |
| Create playlist / add tracks (transfer target) | ✔ | — |
| Lyrics (LRCLIB) | ✔ | ✔ (needs artist tag) |
| EQ, visualizer, normalization, gapless | ✔ | ✔ |

For a local file, **"Find on Spotify…"** looks up the same recording on Spotify. You always
choose; recordings are never swapped silently.

## Using Aqua Glass

* **Layout** (after the Aqua Glass concept design):
  * a collapsible sidebar with pill navigation (Home, Search, Library, Playlists, Artists,
    Albums, Discover, Queue, Playlist Transfer, Settings) and the RAM Usage card;
  * a top bar with back/forward and a centred search pill (its ⚙ button sets the service
    filter and shows account status);
  * the main content area and the persistent bottom player;
  * an optional right panel with Queue / Discovery Radio / Lyrics tabs, shown only when
    you open it. Click the artwork in the player for the
  Now Playing page. There are no social features.
* **Home** shows a featured banner (from your own playlists or top mix), Recently Played, Favorite Playlists, Made For You (Spotify-made playlists
  you follow), Recently Added, Your Top Mixes, Discover New Music, Recently Imported Spotify
  Playlists and Local Music — each row appears only when there is real data for it.
* **Service filter** (top bar): All / Spotify / Local. Disabled services do no background work.
* **Library import & sync** (Library page / Settings → Library & Synchronization):
  * *Accessing* a playlist reads it live from the service.
  * *Importing* caches it locally (`%APPDATA%\AquaGlass\library`) and keeps it in sync;
    "Import all playlists" or tick individual playlists.
  * *Sync Now* or automatic sync (interval configurable). Unchanged playlists are skipped
    using their snapshot ids; 429 rate limits are honoured with back-off.
  * Sync is **read-only** towards your account. Playlists deleted/unfollowed upstream are
    kept locally and flagged for review; a sudden large shrink is flagged and the previous
    copy is backed up.
* **Playlist Transfer:** choose a source playlist (any service, or restore from a
  JSON/CSV/M3U file), choose a destination, preview matches (matched / ambiguous /
  unmatched with scores and reasons such as "version differs: live"), pick replacements
  manually, rename, and create. The source is never modified; a JSON backup and a log are
  written to `transfers\`, and you can remove a created playlist again from the history.
* **Export:** any playlist to JSON (full metadata, re-importable), CSV or M3U.
* **Volume** is in every layout: player bar, portrait (under the controls), mini-player and
  Essential Mode. Click the speaker to mute, scroll over it to change the volume (a step
  per wheel notch), and hover or drag to see the percentage. All layouts show the same
  level, and it applies to whichever backend is playing (Soloist included).
* **Mini-player** (button in the playback bar, tray menu or `Ctrl+Alt+N`): three
  layouts, opacity, always-on-top, remembers position and size, optional lyric line.
* **Desktop overlay:** transparent always-on-top window with title, artist, artwork,
  current lyric and progress; position/size/opacity/font size; click-through.
* **Keyboard:** `Space` play/pause, `Ctrl+,` settings, `Ctrl+F` search, plus every action
  in Settings → Keyboard Shortcuts (with conflict detection). With "Global Hotkeys" on,
  they work system-wide; macro pads that send key combinations (e.g. F13–F24) work as-is.
  Hardware media keys and the Windows media flyout work via "Windows Media Controls".

### The look

The default theme is **Comfy**, a native recreation of the layout of the
[Comfy (Legacy)](https://github.com/Comfy-Themes/Spicetify/tree/legacy) Spicetify theme
by Comfy-Themes (NYRI4, OhItsTom, kyrie25):
* slate-navy rounded panels with a periwinkle accent;
* a sidebar with Home, Search and Discover, and **Your Library** (your playlists, saved
  albums and followed artists with their covers, filtered by Playlists / Albums /
  Artists). The open item has a soft periwinkle highlight;
* square, rounded navigation buttons and a square play button on pages;
* playlist, album and artist headers on a blurred, darkened copy of the cover;
* a dark player bar with a white play button. A full-width progress strip runs along
  its bottom edge, with the times in its corners: click or drag it to seek;
* card tiles, a heart column in track lists (red when liked), slim scrollbars.

**Credit:** the palette follows the theme's "Comfy" colour scheme. **Comfy Nord** uses
its Nord colours. Nothing from the theme (CSS, scripts or images) is included, because
the theme's repository doesn't state a license. The look is drawn by Aqua Glass's own
egui code.

* **Other looks:**
  * **Aqua Glass Default** is the previous panel layout, with seafoam on near-black.
  * **Aqua Glass Classic** is the edge-to-edge frame.
  * In the theme editor, any theme can use either layout. Theme files set it with
    `chrome = "Comfy"` or `"Standard"`.
* **Upgrading:** settings still on the previous default move to Comfy once. Any other
  theme you picked stays.
* **Library list:** only the rows you can see exist and load artwork.
* **Same memory:** Comfy costs no more memory than the previous look. The blurred
  header is one 160 px texture (see [docs/BENCHMARKS.md](docs/BENCHMARKS.md)).

### Essential Mode

For gaming, working or listening for hours with nothing else on screen. Essential Mode
turns the window into a small bar with **only** the current song title, shuffle,
previous, play/pause, next, repeat and the volume (with mute). The window can be resized;
from about 600 px wide everything sits in one row.

* **Enter it** with `Ctrl+Shift+M` (configurable in Settings › Keyboard Shortcuts), from
  Settings › Appearance › Layout, the "…" menu next to the logo, or the tray menu (Windows).
  **Leave it** with the same shortcut or the ⤢ button in its corner.
  * The shortcut works while Aqua Glass has focus. It is deliberately not a system-wide
    hotkey: `Ctrl+Shift+M` is used by other apps (for example Discord's mute).
* **It releases resources, not just hides them:**
  * cover-art textures and decoded images, and background images;
  * page data (live playlists, artist pages, search results, other songs' lyrics) and
    in-memory playlist track lists (they stay on disk);
  * the visualizer's audio feed.

  It also suspends lyrics requests, library auto-sync, the animated background, UI
  animations and the mini-player/overlay windows. The window only redraws when something
  changes, plus a 5-second housekeeping tick.
* **Everything that plays keeps working:** playback and track changes, the queue,
  Discovery Radio (it runs on its own thread and keeps refilling), global hotkeys, media
  keys, listening history and the EQ.
* **Leaving restores** the previous window size, position and layout, the page you were
  on, the theme and animations. Covers and pages reload as you look at them. Nothing in
  your settings is changed by entering it.
* **Options** (Settings › Performance › Essential Mode, all off unless noted):
  * enter after N minutes without using the Aqua Glass window;
  * enter when the window is minimized;
  * restore the previous layout on exit (on);
  * always on top;
  * remember the Essential window size (on).
* **Measured:** CPU use drops about 5.6× (1.65 % vs 9.3 % of one core), and memory drops by
  what you had loaded (−2.8 MB from Now Playing, −4.0 to −4.5 MB after browsing a page of
  album covers). The rest of Aqua Glass's ≈45 MB is fixed
  cost: renderer, fonts and audio. See [docs/BENCHMARKS.md](docs/BENCHMARKS.md).

### Tidepool (your audio mixer)

If you use [Tidepool](https://github.com/Cricket312/tidepool), Aqua Glass gets its own
channel in your mix and controls it from Settings › Audio › **Tidepool**: level, mute, a
**full parametric EQ** and the channel's effects. Turn the switch on (it's off by default);
Aqua Glass then connects whenever Tidepool is running.

**Giving Aqua Glass its channel.** Tidepool asks you once what Aqua Glass may do.
* **"Only <its input>" / "Its own channel"** (recommended):
  1. In Tidepool, add an input whose source is **App › `aqua-glass`** (the program's name),
     or a virtual cable Aqua Glass plays into.
  2. When Aqua Glass connects, Tidepool offers "Only that input"; choose it.
  3. Aqua Glass then changes that channel and nothing else in your mix.
* **Full control:** Aqua Glass can also set the channel up itself. "Set up the Aqua Glass
  channel" adds an **Aqua Glass** cable and input, routed to your main output, and plays
  into the cable. Spotify Soloist is moved there too, which Tidepool asks you to allow.
* **Watch only / blocked:** Aqua Glass says so and changes nothing.

An App-capture input hears Aqua Glass wherever it plays, Spotify Soloist included (Aqua
Glass starts it). Tidepool notes that the app is then also still heard on its own output,
so set Aqua Glass's output to a device you don't listen to, or use a cable.

**The channel EQ** (applied in Tidepool, to Aqua Glass's audio only):
* A response curve of everything the channel's EQs do: its 12-band parametric EQ, plus
  the graphic EQ if it has one. The curve is computed with Tidepool's own filter maths, so
  what you see is what's applied.
* Drag a band to move its frequency and gain, use the wheel over it for Q, and click empty
  space to add a band.
* Each band has a type (bell, low/high shelf, low/high-pass, band-pass, notch, all-pass),
  frequency, gain and Q, and can be switched off. **Flat** clears bands 1–11.
* **Apply this page's EQ, bass boost, pre-amp and balance in Tidepool** lets the usual
  Equalizer page drive the channel:
  * the 10 bands drive its graphic EQ;
  * Bass Boost becomes band 12, a 120 Hz shelf, so it never touches your parametric bands;
  * pre-amp and balance drive its gain and pan.

  This is how the EQ reaches Spotify songs played by Soloist. Aqua Glass's own processing
  stays flat meanwhile, and takes over again if Tidepool closes.
* **Channel effects:** every effect in the channel's chain can be switched on and off;
  their settings are in Tidepool.

**Requirements:**
* Both apps running as the same Windows user.
* For cables, Tidepool's usbip-win2. App capture needs nothing extra.

### Artist pages

Click an artist anywhere — the player bar, Now Playing (both layouts), track rows in
search results, playlists, albums and the queue, an album's header, or a search result —
to open the artist page. Spotify artists show:

* artwork, name and genres (Spotify marks genres deprecated, so they may be empty);
* Play / Shuffle;
* **Popular on Spotify** — Spotify removed its "artist top tracks" endpoint in February
  2026, so these are Spotify's best search matches credited to the artist;
* **Albums** and **Singles and EPs**;
* with a Last.fm key: a **listeners and plays** line under the name, **Similar artists**,
  and an **About** biography. These are Last.fm's all-time figures. Spotify's "monthly
  listeners" number isn't available to apps through any official API, and reading it from
  Spotify's website would mean scraping it, so Aqua Glass doesn't show it.

Spotify no longer provides related artists, follower counts or popularity, so they
aren't shown. Each section loads on its own: if one fails, the rest still shows with a
note, and a **Retry** button reloads the page. **Local artists** get a page from your
files: their songs, albums and Play / Shuffle.

## Discovery Radio

Play a single song (from search, or **Start Discovery Radio** in any song's menu, or the
📻 button on a search result) and Aqua Glass keeps the music going with recommendations.
The song plays immediately; ~15 recommended, *playable* songs are added after the songs
you queued yourself and refilled when fewer than 5 remain. Settings › **Discovery Radio**;
every change applies immediately.

* **Free, no account:** similarity comes from [ListenBrainz](https://listenbrainz.org)
  (open listening data: which recordings and artists people play in the same sessions) and
  [MusicBrainz](https://musicbrainz.org) (identification, artist relationships). No API
  key, no subscription, no sign-up. Last.fm is now *optional*: with a free key its similar
  tracks/artists are blended in.
* **What is sent:** only the starting song's title, artist and ISRC, and MusicBrainz IDs.
  Nothing about you, your library or your history. Requests identify themselves as
  `AquaGlass/<version> ( https://github.com/Cricket312/aqua-glass )` (the public project
  page as the contact the services ask for) and are paced at **1 request per second per
  service**, honouring their rate-limit headers, with timeouts, backoff and cancellation.
* **How it works:** identify the song (ISRC, else text search ranked by ListenBrainz
  popularity and checked by duration) → ListenBrainz similar recordings (plus a second hop
  at higher strengths) and similar artists → if those are empty, MusicBrainz artist
  relationships → if the services are unreachable, recommendations cached earlier for the
  song, then your own library and history. The source in use is always shown; nothing is
  invented when data is missing.
* **Discovery Strength 0–100 %:** 0 % familiar (closest, most-played similar songs),
  25 % occasional discoveries, 50 % balanced, 75 % unfamiliar but similar artists, 100 %
  obscure and adjacent (less-listened recordings, further similarity hops, still connected
  to the starting song). Measured live: the median listener count of the recommendations
  for "Karma Police" falls from ~197,000 at 0 % to ~475 at 100 %.
* **Rules:** Prioritize Unheard Songs, Avoid Recently Played (7 days), Allow Repeated
  Artists (off = one per artist per batch, none of the last four), Include Lesser-Known
  Artists, Maintain Original Genre (ListenBrainz tags), Stay Close to Original, Automatic
  Queue Refill, queue length and refill threshold, provider (automatic / local / Spotify).
  Live, remix, cover, karaoke, instrumental, demo, sped-up and similar versions are skipped.
* **Learns locally:** finishing, liking, replaying and queueing a song raises it and its
  artist; early skips, *Not interested* and removed recommendations lower them. Weights
  fade (45-day half-life), and one accidental skip barely counts. Stored only on this PC in
  `discovery-taste.json` (bounded), never synced or exported. *Reset learned preferences*
  and *Clear history & recommendation cache* are in Settings.
* **Playable only, never interrupting:** each recommendation is matched to something you
  can play: your local library first, then Spotify when Premium playback is ready (the
  ListenBrainz MBID → Spotify mapping, else a strict search; unplayable tracks are
  dropped). Recommendations are appended to Aqua Glass' own queue in the background;
  playback is never interrupted.
* **In the queue:** recommendations carry a 📻 badge; hover for *why it was recommended*
  (from the real data: similarity links, shared tags, listener counts, what you liked).
  Right-click for Why this song · Like · Not interested · Explore: more like this. Radio
  controls (Discover page, Queue, right panel): on/off, Discovery Strength slider,
  Regenerate, Explore from this song, Stay close to original. Settings show each service's
  status (requests, failures, cache hits, cooldowns).
* **Footprint (measured, docs/BENCHMARKS.md):** +4.2 MB private memory while active with
  a filled queue (+0.5 MB with the feature on but not started), radio threads at 0.0 % CPU
  when idle, no polling. Caches are bounded: in memory, at most a few hundred responses
  with a time limit; on disk, recommendations for at most 40 starting songs, kept 7 days
  by default.
* Listening history (last 500 plays, `history.json`) stays on your PC and can be cleared.

## Settings, RAM ratings and presets

Open settings with the always-visible **⚙ Settings** button, `Ctrl+,`, the tray menu, the
☰ application menu, or the ⚡ quick-settings button. The last category is remembered, and
the search box finds settings by name, description, category or keywords — e.g. "RAM",
"lyrics", "equalizer", "background".

Every optional feature (79 of them) has its own toggle, description, dependency info and a
RAM badge:

```
[✔] Blurred Background
    RAM: LOW   Estimated: +0.5–4 MB          ← engineering estimate (not yet measured)
[✔] Custom Background Image
    RAM: HIGH  Measured: +16.4 MB             ← measured on *your* PC
```

* **Estimated** values come from the table in `src/features.rs`, calibrated with the
  benchmark in [docs/BENCHMARKS.md](docs/BENCHMARKS.md).
* **Measured** values are recorded automatically on your machine: when you enable a
  feature, Aqua Glass reads the private working set before and ~6 s after, and keeps a
  running mean per feature (Settings → Performance → "Measured feature costs on this PC").
* Ratings: Low ≤ 5 MB · Moderate ≤ 15 MB · High ≤ 35 MB · Very High > 35 MB.
* The Performance page shows live private working set, peak, private bytes, CPU, cache
  sizes, FPS, background tasks, and a combined estimate of enabled features that counts
  shared resources (one background texture) only once.
* **RAM target** (default 200 MB; 100/150/200/250/300/custom) is a *soft* target. With the
  "Automatic Memory Optimizer" on, Aqua Glass halves the artwork cache at 85 %, and above
  100 % lowers artwork resolution, drops caches and hidden track lists, frees the
  visualizer and asks Windows to trim the working set. It never stops playback, kills
  itself or discards data. "RAM Warnings" asks before enabling a feature that may exceed
  the target (*Enable Anyway* / *Cancel*).
* **Presets:** Minimal, Balanced (default), Enhanced, Fully Customized, Custom. Save, apply,
  export and import your own presets. Presets never touch accounts or library data.
* **Disable All Visual Customizations** turns off every visual feature while keeping
  playback, accounts, libraries, playlists and playback preferences; **Restore previous
  customization profile** undoes it.
* Settings save automatically (`settings.toml`), can be exported/imported (never
  containing credentials), reset per feature, per category or completely.

## Privacy and security

* No telemetry, analytics or advertising SDKs. Crash reports (0.4.1+) are written only to
  a local file; nothing is uploaded.
* Network access only to: Spotify (accounts/api/CDN/access points), image CDNs for
  artwork, ListenBrainz and MusicBrainz (Discovery Radio, while it runs: the starting
  song's title/artist/ISRC and MusicBrainz IDs only), Last.fm (optional, when a key is set)
  lrclib.net for lyrics (when Lyrics is on: sends title, artist, album, duration) and
  GitHub for update checks (the signed release manifest; only the app version is sent,
  in the user agent). The full table is in Settings → Privacy.
* OAuth refresh tokens and the optional Last.fm key are stored in **Windows Credential
  Manager** (`AquaGlass/...`), never in files, logs or exports. Error messages are scrubbed
  of token-like strings.
* Diagnostic logging is off by default.
* "Disconnect" deletes stored tokens; optionally deletes
  the cached library.

## Building from source

Requirements: Rust 1.85+.

```bash
# native (Windows, MSVC or GNU toolchain)
cargo build --release
```

Cross-compiling from Linux (how the provided exe is built):

```bash
rustup target add x86_64-pc-windows-gnu
sudo apt-get install mingw-w64
cargo build --release --target x86_64-pc-windows-gnu
```

Note: `vergen` is pinned to 9.0.6 in `Cargo.lock` because librespot-core 0.8's build script
fails with vergen 9.1 (`cargo update -p vergen --precise 9.0.6` if you regenerate the lockfile).

Optional modules are Cargo features, so a build can leave them out entirely (runtime
toggles only stop them):

| Feature | Default | Contents |
|---|---|---|
| `spotify-playback` | ✔ | librespot (Spotify Premium playback) |
| `local-files` | ✔ | symphonia decoders for local files |
| `accessibility` | ✖ | AccessKit screen-reader support |

```bash
# smallest build: local files only
cargo build --release --no-default-features --features local-files
```

`scripts/package-windows.sh` builds the release exe, the installer (with NSIS 3:
`apt-get install nsis`) and the portable zip; `scripts/build-installer.sh` builds only the
installer. Official releases are built by GitHub Actions — see [RELEASING.md](RELEASING.md).

## Testing and benchmarking

```bash
cargo test --workspace           # unit + integration tests (all crates)
scripts/check-portable.sh        # portable crates have no UI/audio/OS deps; aqua-core builds for Android
```

* Unit tests across the workspace, including Discovery Radio against a fake data source
  (strength levels differ, refill without duplicates, artist spacing, unwanted versions and
  unplayable tracks dropped, outage → cache → library fallback, rate limits, cancellation,
  identification, learning with decay, genre and history rules, bounded caches),
  ListenBrainz/MusicBrainz response parsing and pacing, preference migration, plus: config persistence/migration/invalid files, feature registry and
  presets, disable/restore visuals, shortcut parsing and conflicts, theme loading and
  validation, Spotify response parsing (both 2026 and older field names), API
  error classification, OAuth PKCE (RFC 7636 vector), library import/sync/conflicts/
  corrupted cache, track matching (live/remix/cover/remaster/feat.), JSON/CSV/M3U
  round-trips, transfer planning/execution with a fake service, queue logic incl. a
  20,000-track shuffle, DSP (EQ gain at 1 kHz, bass shelf, balance, resampler),
  lyrics parsing (LRC, offsets, word timing), visualizer FFT.
* `tests/radio_e2e.rs` runs the real engine, audio output, library store and radio worker:
  radio starts from a played song, fills to 15, a manually queued song plays before the
  recommendations, the queue refills before running out, no duplicates, Stop clears only
  the recommendations; and a radio started before the library scan finished fills once it
  has.
* `crates/aqua-radio/tests/discovery_live.rs` (ignored by default) runs the pipeline against
  the live services; see [docs/TESTING-DISCOVERY.md](docs/TESTING-DISCOVERY.md).
* `tests/playback.rs` plays generated audio through the real decoder → DSP → audio output →
  engine: auto-advance (gapless and not, including a track shorter than the buffer), seek,
  pause, end of queue, missing files, Spotify without a session. It needs an audio device
  (on Linux CI: PulseAudio with `module-null-sink`); it skips when none exists.
* Sync model (`crates/aqua-core`): serialization round trips, schema-version checks, a frozen
  schema-1 fixture that must keep decoding and re-encoding identically, queue-state
  preservation (manual items stay ahead of radio items after a round trip), deterministic
  merges for like/unlike and two-device playlist edits, reconnect-after-days history merge,
  handoff planning, no secrets or local paths in payloads.
* `bench/run_bench.py` and `bench/soak.py` reproduce the memory benchmarks
  (`bench/discovery_bench.py`: Discovery Radio off / on / active against the live services); see
  [docs/BENCHMARKS.md](docs/BENCHMARKS.md) for the procedure, environment and results.

## Architecture

The repository is a Cargo workspace. The Windows desktop app is the root package; code
that a future Android client (or a sync server) can reuse lives in platform-independent
crates. See [docs/future-mobile-architecture.md](docs/future-mobile-architecture.md).

```
crates/
  aqua-core/         portable core (no UI/audio/OS deps; compiles for aarch64-linux-android)
    model.rs         provider-neutral Track / Playlist / Album / Artist, ProviderKind
    queue.rs         play queue: order, shuffle, repeat, Context/Manual/Radio entry origins
    playback.rs      PlaybackControl trait (platform audio implements it), PlayerState
    history.rs       local listening history (bounded)
    library.rs       import cache, snapshot-based sync, conflicts, backups
    matching.rs      cross-service track matching
    prefs.rs         portable Discovery Radio preferences
    session.rs       saved "remember queue" session (keeps entry origins)
    sync/            versioned cross-device sync + handoff data model (no networking)
    secrets.rs, storage.rs, platform.rs   hooks the platform fills in (secret store,
                     data directory, browser launcher)
  aqua-providers/    oauth (PKCE loopback), spotify (Web API), brainz (ListenBrainz +
                     MusicBrainz, paced and cached), lastfm (optional),
                     lyrics, shared rate limiter — reqwest + rustls, no OS APIs
  aqua-radio/        Discovery Radio: identify → gather (ListenBrainz/MusicBrainz, optional
                     Last.fm, cache, library) → rank (strength, rules, local taste) →
                     resolve to playable tracks → queue refill, via PlaybackControl
src/                 Windows desktop app
  main.rs            entry point (windows_subsystem in release)
  lib.rs             run(): CLI, window options
  util.rs            data directory, platform hook installation, logging
  config.rs          settings.toml model, versioned migration, import/export, presets
  features.rs        registry of every optional feature (id, text, RAM estimate, deps, presets)
  perf.rs            Windows process metrics, per-feature measurement, memory pressure
  security.rs        Windows Credential Manager secret store
  syncprep.rs        desktop ↔ sync model conversion, --export-sync-snapshot
  transfer.rs        JSON/CSV/M3U export/import, transfer plan + execution + logs
  theme.rs           declarative TOML themes → egui style
  shortcuts.rs       actions, binding parser, conflict detection
  artwork.rs         downscaling image loader, LRU texture cache with byte budget, blur
  winint.rs          tray, SMTC media controls, global hotkeys, autostart, toasts, acrylic
  model/history/library/matching/radio/services.rs   re-exports of the portable crates
  audio/
    output.rs        single cpal/WASAPI output: ring buffer, volume, fades, visualizer tap
    dsp.rs           native EQ: lock-free settings, f64 biquads, smoothing; resampler
    engine.rs        playback engine thread (implements PlaybackControl), gapless hand-off
    spotify.rs       librespot session + custom Sink into our output
    local.rs         symphonia decoding, tag probing, folder scan
    visualizer.rs    FFT analyzer (runs only while visible)
  ui/                shell (sidebar/top bar/player/right panel), browse (home/search/discover/
                     now playing/queue), pages (library views), settings, transfer, viewports
```

Key decisions:

* **One audio pipeline.** librespot's decoded PCM goes through a custom `Sink` into the
  same output, DSP and visualizer tap as local files.
* **Playback is independent of the UI.** The engine runs on its own thread, so queue
  advance, media keys, tray actions and notifications keep working while the
  window is minimized or hidden. `App::logic` processes background messages even when the
  window is hidden.
* **Repaint only on change.** Idle UI does not redraw; playback repaints twice a second for
  the progress bar; only visible animations (visualizer, animated background, transitions)
  request higher frame rates.
* **Everything optional is lazily created and dropped**: tray, hotkey
  registrations, media controls, analyzer, background textures, overlay/mini windows.

## Known limitations

Honest list of what is not done or not verified:

* **Not yet run on real Windows 11.** The exe is cross-compiled (MinGW) and imports only
  standard system DLLs. Under Wine 9 the UI, tray icon, global-hotkey registration, WASAPI
  playback and portable mode worked; SMTC/media flyout, Credential Manager, toasts,
  registry autostart and DWM acrylic were not exercised (Wine doesn't implement them
  faithfully), and Wine doesn't report private memory counters (the dashboard says so). The Windows memory figures in
  the app come from Windows itself; the numbers in docs/BENCHMARKS.md are from Linux.
* **Installer and updater were tested under Wine, not on real Windows 11.**
  * The following ran under Wine 9 with the real installer and the real exe:
    * fresh install into a custom folder with spaces;
    * reinstall;
    * the full in-app update (detect, download, verify, silent install, relaunch);
    * downgrade refusal;
    * both portable-migration paths;
    * uninstall with and without data removal.
  * Signature, tamper, resume and offline cases are covered by automated tests against a
    local server.
  * Not exercised: SmartScreen, the real *Installed apps* page, and removal of
    Credential Manager entries.
  * The GitHub Actions release workflow has not run yet. It needs the
    `AQUA_UPDATE_SIGNING_KEY` secret and a release tag (see RELEASING.md).
* **Soloist playback has not been heard end to end here.** The integration was run against
  the real Soloist binary (start, local API, events, refusal before pairing, shutdown), and
  the engine against a protocol-accurate fake. Pairing and actual streaming need a Premium
  account and a Soloist API key, which the build environment doesn't have.
* **Spotify was not tested against the live service** (no credentials or
  network route to them in the build environment). Parsing is tested against fixtures that
  follow the documented response formats, but end-to-end sign-in, sync, playback and
  transfers need verification with real accounts.
* **Discovery Radio → Spotify was not exercised live.** The ListenBrainz/MusicBrainz
  pipeline ran against the live services (see [docs/TESTING-DISCOVERY.md](docs/TESTING-DISCOVERY.md))
  and filled the queue from a local library, but resolving recommendations to Spotify tracks
  needs a Premium sign-in that the build environment doesn't have. ListenBrainz Labs is a
  community service without guarantees; when it is down the radio says so and falls back to
  cached results and your library. The first fill takes ~5–15 s because requests are paced
  at one per second.
* **The Comfy look is a recreation, not the Spicetify theme itself.**
  * Layout, palette and proportions follow the theme's legacy CSS and preview.
  * Things that need a browser engine aren't reproduced: the 84 px cover overlapping
    the player bar, CSS noise textures, the expanded cover slot, the user-avatar
    widget and the Spicetify settings panel.
  * The window keeps the native title bar instead of a frameless rounded window.
* **Background mode on Linux:**
  * After minimizing, the released textures leave the heap (about 6 MB in the
    artwork benchmark, measured with heaptrack).
  * Linux's allocator (glibc) keeps the freed pages, so resident memory there stays
    the same.
  * Windows' heap behaves differently, and its effect was not measured here.
  * On Windows, a minimized window still receives frames, so skipping the interface
    there saves the half-second redraws. Linux/X11 already skipped painting an
    unmapped window, so the Linux CPU numbers can't show this.
* The interface follows the supplied Aqua Glass concept image. The window keeps the native
  Windows title bar (with dark mode) instead of the concept's custom-drawn one.
* Not implemented: crossfade, WASAPI exclusive mode, lyric translations, lyric blur/
  position/animation-speed options, taskbar thumbnail toolbar buttons, raw HID
  macro-pad support (key-sending macro pads work), visualizer placement options other
  than Now Playing / player bar.
* The "Windows 11 Acrylic Backdrop" depends on the GPU driver supporting a transparent
  OpenGL surface; it is experimental and needs a restart.
* Notifications use the PowerShell AppUserModelID because the portable exe isn't
  registered with Windows; the toast therefore shows "Windows PowerShell" as the source.
