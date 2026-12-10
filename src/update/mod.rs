//! Release-based automatic updates from GitHub Releases.
//!
//! * **Where updates come from:** `https://github.com/<REPO>/releases/latest/download/latest.json`
//!   (+ `latest.json.sig`). GitHub resolves `releases/latest` to the newest *published,
//!   non-pre-release* release, so commits, branches, pull requests, drafts and
//!   pre-releases are never seen by installed copies. The release workflow attaches
//!   these files only after the build, tests, packaging and signing all succeeded.
//! * **Trust:** the manifest and the installer are Ed25519-signed with the release key
//!   (a GitHub Actions secret); the app accepts only [`keys::TRUSTED_KEYS`], HTTPS, and
//!   versions newer than itself (no downgrades, no pre-releases).
//! * **Cost:** no background service. A short-lived thread checks at startup (after a
//!   delay) and every [`CHECK_INTERVAL`] while running; downloads stream to disk and
//!   resume after interruptions. Nothing is installed without the user's click, and
//!   playback is never stopped without asking.

pub mod download;
pub mod install;
pub mod keys;
pub mod manifest;
#[cfg(test)]
mod tests;

use download::{FetchError, Progress};
use manifest::{Manifest, Verdict};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The GitHub repository releases are published to.
pub const REPO: &str = "Cricket312/aqua-glass";
pub const CURRENT: &str = env!("CARGO_PKG_VERSION");
pub const CHECK_INTERVAL: Duration = Duration::from_secs(6 * 3600);
pub const STARTUP_DELAY: Duration = Duration::from_secs(10);
const RETRY_AFTER_FAILURE: Duration = Duration::from_secs(3600);

/// Base URL of the update files. `AQUA_GLASS_UPDATE_URL` overrides it for local
/// testing (HTTPS, or `http://127.0.0.1`); the signature check is the same either way.
pub fn base_url() -> String {
    match std::env::var("AQUA_GLASS_UPDATE_URL") {
        Ok(u) if !u.trim().is_empty() => u.trim().trim_end_matches('/').to_string(),
        _ => format!("https://github.com/{REPO}/releases/latest/download"),
    }
}

/// Where downloads go: `%LOCALAPPDATA%\AquaGlass\cache\updates` (not roaming), or the
/// data folder in portable mode / with `AQUA_GLASS_HOME`.
pub fn updates_dir() -> PathBuf {
    let data = crate::util::data_dir();
    let custom = std::env::var_os("AQUA_GLASS_HOME").is_some() || install::exe_dir().is_some_and(|d| d.join("portable.txt").exists());
    if !custom {
        if let Some(d) = directories::ProjectDirs::from("", "", "AquaGlass") {
            return d.cache_dir().join("updates");
        }
    }
    data.join("updates")
}

/// Small persisted state (`update-state.json` in the data folder).
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Saved {
    /// Unix time of the last check that reached the update server.
    #[serde(default)]
    pub last_check: i64,
    /// Newest version seen on the server.
    #[serde(default)]
    pub latest: Option<String>,
    /// Version the user was last told about (one notification per version).
    #[serde(default)]
    pub notified: Option<String>,
}

impl Saved {
    fn path() -> PathBuf {
        crate::util::data_dir().join("update-state.json")
    }
    pub fn load() -> Self {
        std::fs::read(Self::path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }
    pub fn save(&self) {
        if let Ok(b) = serde_json::to_vec_pretty(self) {
            let _ = crate::util::atomic_write(&Self::path(), &b);
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Phase {
    Idle,
    Checking,
    Downloading,
    /// Downloaded and verified; ready to install.
    Ready(PathBuf),
    Installing,
}

/// What the settings page shows.
#[derive(Clone, Debug)]
pub struct Status {
    pub phase: Phase,
    /// A verified newer release, if any.
    pub available: Option<Manifest>,
    /// Outcome of the last check / download, for the user.
    pub message: Option<String>,
    pub error: Option<String>,
    pub saved: Saved,
    /// Install when Aqua Glass quits (chosen by the user).
    pub install_on_quit: bool,
}

/// Outcome of one check.
#[derive(Debug)]
pub enum CheckResult {
    Available(Manifest),
    UpToDate(Option<String>),
    /// Newer than the latest release (a development build).
    Ahead(String),
    NoRelease,
    Rejected(String),
    Unreachable(String),
}

/// One check against `base` with the given trusted keys (blocking).
pub fn check_once(base: &str, keys: &[Vec<u8>], current: &str) -> CheckResult {
    let c = match download::client(Duration::from_secs(20)) {
        Ok(c) => c,
        Err(e) => return CheckResult::Unreachable(e.to_string()),
    };
    let get = |name: &str| download::get_small(&c, &format!("{base}/{name}"), manifest::MAX_MANIFEST_BYTES);
    let bytes = match get(manifest::MANIFEST_NAME) {
        Ok(b) => b,
        Err(FetchError::NotFound) => return CheckResult::NoRelease,
        Err(e) => return CheckResult::Unreachable(e.to_string()),
    };
    let sig = match get(&format!("{}{}", manifest::MANIFEST_NAME, manifest::SIGNATURE_SUFFIX)) {
        Ok(b) => String::from_utf8_lossy(&b).into_owned(),
        Err(FetchError::NotFound) => return CheckResult::Rejected("the release has no signature".into()),
        Err(e) => return CheckResult::Unreachable(e.to_string()),
    };
    match manifest::verify_manifest(keys, &bytes, &sig) {
        Err(e) => CheckResult::Rejected(e.to_string()),
        Ok(m) => match manifest::compare(current, &m) {
            Verdict::Newer => CheckResult::Available(m),
            Verdict::UpToDate => CheckResult::UpToDate(Some(m.version)),
            Verdict::Older => CheckResult::Ahead(m.version),
        },
    }
}

pub struct Updater {
    pub status: Arc<Mutex<Status>>,
    pub progress: Arc<Progress>,
    busy: Arc<AtomicBool>,
    next_auto: Instant,
    /// Set by a failed check: try again sooner than the regular interval.
    retry: Arc<Mutex<Option<Instant>>>,
    started: bool,
}

impl Default for Updater {
    fn default() -> Self {
        Self::new()
    }
}

impl Updater {
    pub fn new() -> Self {
        let saved = Saved::load();
        Updater {
            status: Arc::new(Mutex::new(Status { phase: Phase::Idle, available: None, message: None, error: None, saved, install_on_quit: false })),
            progress: Arc::new(Progress::default()),
            busy: Arc::new(AtomicBool::new(false)),
            next_auto: Instant::now() + STARTUP_DELAY,
            retry: Arc::new(Mutex::new(None)),
            started: false,
        }
    }

    /// Version of a verified newer release, if one was found (cheap; for the top bar).
    pub fn available_version(&self) -> Option<String> {
        self.status.lock().unwrap().available.as_ref().map(|m| m.version.clone())
    }

    pub fn is_busy(&self) -> bool {
        self.busy.load(Ordering::SeqCst)
    }

    pub fn snapshot(&self) -> Status {
        self.status.lock().unwrap().clone()
    }

    /// Called from the UI loop: runs the automatic check when due and asks for a
    /// repaint at the next due time (so an idle window still checks, without polling).
    pub fn tick(&mut self, ctx: &egui::Context, auto: bool) {
        if !self.started {
            self.started = true;
            std::thread::Builder::new().name("update-cleanup".into()).spawn(|| install::cleanup(&updates_dir(), CURRENT)).ok();
        }
        if !auto {
            return;
        }
        if let Some(t) = self.retry.lock().unwrap().take() {
            self.next_auto = self.next_auto.min(t);
        }
        let now = Instant::now();
        if now >= self.next_auto {
            if self.check(ctx, false) {
                self.next_auto = now + CHECK_INTERVAL;
            } else {
                self.next_auto = now + Duration::from_secs(60); // busy downloading: look again soon
            }
        }
        ctx.request_repaint_after(self.next_auto.saturating_duration_since(Instant::now()));
    }

    /// Start a check in the background. `manual` = the user clicked "Check for updates".
    /// Returns false when another update operation is running.
    pub fn check(&mut self, ctx: &egui::Context, manual: bool) -> bool {
        if self.busy.swap(true, Ordering::SeqCst) {
            return false;
        }
        {
            let mut s = self.status.lock().unwrap();
            if matches!(s.phase, Phase::Ready(_) | Phase::Installing) && !manual {
                self.busy.store(false, Ordering::SeqCst);
                return true; // already have it
            }
            if !matches!(s.phase, Phase::Ready(_)) {
                s.phase = Phase::Checking;
            }
            s.error = None;
            if manual {
                s.message = Some("Checking for updates…".into());
            }
        }
        let st = self.status.clone();
        let busy = self.busy.clone();
        let ctx = ctx.clone();
        let retry = self.retry.clone();
        let spawned = std::thread::Builder::new().name("update-check".into()).spawn(move || {
            let keys = manifest::decode_keys(keys::TRUSTED_KEYS);
            let r = check_once(&base_url(), &keys, CURRENT);
            log::info!("update check: {r:?}");
            let mut s = st.lock().unwrap();
            if s.phase == Phase::Checking {
                s.phase = Phase::Idle;
            }
            let now = crate::util::now_unix();
            match r {
                CheckResult::Available(m) => {
                    s.saved.last_check = now;
                    s.saved.latest = Some(m.version.clone());
                    s.message = Some(format!("Aqua Glass {} is available.", m.version));
                    // a different version than the one already downloaded: forget that one
                    if let Phase::Ready(p) = &s.phase {
                        if !p.to_string_lossy().contains(&manifest::installer_name(&m.version)) {
                            s.phase = Phase::Idle;
                        }
                    }
                    s.available = Some(m);
                }
                CheckResult::UpToDate(v) => {
                    s.saved.last_check = now;
                    s.saved.latest = v;
                    s.available = None;
                    s.message = Some(format!("Aqua Glass is up to date ({CURRENT})."));
                }
                CheckResult::Ahead(v) => {
                    s.saved.last_check = now;
                    s.saved.latest = Some(v.clone());
                    s.available = None;
                    s.message = Some(format!("This build ({CURRENT}) is newer than the latest release ({v})."));
                }
                CheckResult::NoRelease => {
                    s.saved.last_check = now;
                    s.available = None;
                    s.message = Some("No signed release has been published yet.".into());
                }
                CheckResult::Rejected(e) => {
                    s.available = None;
                    s.error = Some(format!("The update information was rejected and will not be used: {e}."));
                    *retry.lock().unwrap() = Some(Instant::now() + RETRY_AFTER_FAILURE);
                }
                CheckResult::Unreachable(e) => {
                    s.error = Some(format!("Couldn't reach GitHub ({e}). Aqua Glass works normally and will try again later."));
                    *retry.lock().unwrap() = Some(Instant::now() + RETRY_AFTER_FAILURE);
                }
            }
            s.saved.save();
            drop(s);
            busy.store(false, Ordering::SeqCst);
            ctx.request_repaint();
        });
        if spawned.is_err() {
            self.busy.store(false, Ordering::SeqCst);
        }
        true
    }

    /// Download (or resume) the available update in the background.
    pub fn download(&mut self, ctx: &egui::Context) {
        let Some(m) = self.status.lock().unwrap().available.clone() else { return };
        if self.busy.swap(true, Ordering::SeqCst) {
            return;
        }
        {
            let mut s = self.status.lock().unwrap();
            s.phase = Phase::Downloading;
            s.error = None;
            s.message = None;
        }
        self.progress.cancel.store(false, Ordering::SeqCst);
        let st = self.status.clone();
        let busy = self.busy.clone();
        let progress = self.progress.clone();
        let ctx = ctx.clone();
        let spawned = std::thread::Builder::new().name("update-download".into()).spawn(move || {
            // repaint while the download runs so the progress bar moves
            let done = Arc::new(AtomicBool::new(false));
            let d2 = done.clone();
            let c2 = ctx.clone();
            let ticker = std::thread::Builder::new().name("update-progress".into()).spawn(move || {
                while !d2.load(Ordering::Relaxed) {
                    c2.request_repaint();
                    std::thread::sleep(Duration::from_millis(250));
                }
            });
            let dest = updates_dir().join(&m.installer.name);
            let r = download::client(Duration::from_secs(30 * 60)).and_then(|c| download::download_installer(&c, &m, &dest, &progress));
            done.store(true, Ordering::Relaxed);
            if let Ok(t) = ticker {
                let _ = t.join();
            }
            let mut s = st.lock().unwrap();
            match r {
                Ok(()) => {
                    log::info!("update {} downloaded and verified", m.version);
                    s.phase = Phase::Ready(dest);
                    s.message = Some(format!("Aqua Glass {} is downloaded and verified.", m.version));
                }
                Err(FetchError::Cancelled) => {
                    s.phase = Phase::Idle;
                    s.message = Some("Download paused. It continues where it stopped.".into());
                }
                Err(e) => {
                    log::warn!("update download failed: {e}");
                    s.phase = Phase::Idle;
                    s.error = Some(match e {
                        FetchError::Corrupt => format!("{e}. Try again."),
                        FetchError::NotFound => "The installer is no longer on GitHub. Check for updates again.".into(),
                        other => format!("The download didn't finish ({other}). Try again; it continues where it stopped."),
                    });
                }
            }
            drop(s);
            busy.store(false, Ordering::SeqCst);
            ctx.request_repaint();
        });
        if spawned.is_err() {
            self.busy.store(false, Ordering::SeqCst);
            self.status.lock().unwrap().phase = Phase::Idle;
        }
    }

    pub fn cancel_download(&self) {
        self.progress.cancel.store(true, Ordering::SeqCst);
    }

    /// Start the verified installer. `relaunch`: restart Aqua Glass afterwards. The
    /// caller then quits the app (the installer waits for it to exit).
    pub fn launch_installer(&self, relaunch: bool) -> Result<(), String> {
        let path = match &self.status.lock().unwrap().phase {
            Phase::Ready(p) => p.clone(),
            _ => return Err("No verified update is ready.".into()),
        };
        // verify again right before running it (the file could have been replaced)
        let m = self.status.lock().unwrap().available.clone().ok_or("No update is selected.")?;
        let (n, sha) = download::sha256_file(&path).map_err(|e| e.to_string())?;
        if !manifest::verify_installer_digest(&m, n, &sha) {
            let _ = std::fs::remove_file(&path);
            self.status.lock().unwrap().phase = Phase::Idle;
            return Err("The downloaded installer changed on disk and was deleted. Download it again.".into());
        }
        install::launch(&path, &install::kind(), relaunch).map_err(|e| e.to_string())?;
        self.status.lock().unwrap().phase = Phase::Installing;
        Ok(())
    }
}
