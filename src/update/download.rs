//! HTTPS fetching for the updater: the small manifest files, and the installer as a
//! resumable download streamed straight to disk.
//!
//! A client is built for each check/download and dropped afterwards, so nothing
//! (connection pool, runtime thread) stays alive between checks.

use super::manifest::{self, Manifest};
use sha2::Digest;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

#[derive(Debug)]
pub enum FetchError {
    /// The server answered 404 (no release, or a release without update information).
    NotFound,
    /// No connection, DNS failure, timeout, TLS error, 5xx...
    Network(String),
    Http(u16),
    TooLarge,
    Insecure(String),
    Cancelled,
    Io(String),
    /// The downloaded file doesn't match the signed manifest (deleted).
    Corrupt,
}

impl std::fmt::Display for FetchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FetchError::NotFound => write!(f, "not found"),
            FetchError::Network(e) => write!(f, "{e}"),
            FetchError::Http(c) => write!(f, "server answered HTTP {c}"),
            FetchError::TooLarge => write!(f, "response too large"),
            FetchError::Insecure(u) => write!(f, "refusing insecure URL {u}"),
            FetchError::Cancelled => write!(f, "cancelled"),
            FetchError::Io(e) => write!(f, "could not write the download: {e}"),
            FetchError::Corrupt => write!(f, "the downloaded file does not match the signed release (corrupted or tampered with); it was deleted"),
        }
    }
}

fn user_agent() -> String {
    format!("AquaGlass/{} (updater; +https://github.com/{})", env!("CARGO_PKG_VERSION"), super::REPO)
}

/// HTTPS-only client (loopback `http://` allowed for local tests); every redirect
/// target must pass the same rule.
pub fn client(total_timeout: Duration) -> Result<reqwest::blocking::Client, FetchError> {
    aqua_providers::install_crypto();
    let policy = reqwest::redirect::Policy::custom(|a| {
        if a.previous().len() > 8 {
            a.error("too many redirects")
        } else if manifest::url_allowed(a.url().as_str()) {
            a.follow()
        } else {
            let u = a.url().to_string();
            a.error(format!("insecure redirect to {u}"))
        }
    });
    reqwest::blocking::Client::builder()
        .user_agent(user_agent())
        .connect_timeout(Duration::from_secs(10))
        .timeout(total_timeout)
        .redirect(policy)
        .pool_max_idle_per_host(0)
        .build()
        .map_err(|e| FetchError::Network(e.to_string()))
}

fn net(e: reqwest::Error) -> FetchError {
    let mut s = e.to_string();
    let mut src = std::error::Error::source(&e);
    while let Some(x) = src {
        s = format!("{s}: {x}");
        src = x.source();
    }
    log::info!("update request failed: {}", aqua_core::secrets::scrub(&s));
    FetchError::Network(short_reason(&e, &s.to_ascii_lowercase()).into())
}

/// A short, user-facing reason for a failed request (details go to the log).
fn short_reason(e: &reqwest::Error, chain: &str) -> &'static str {
    if e.is_timeout() || chain.contains("timed out") {
        "the connection timed out"
    } else if chain.contains("certificate") || chain.contains("tls") || chain.contains("ssl") {
        "the secure connection could not be verified"
    } else if chain.contains("dns") || chain.contains("resolve") || chain.contains("lookup") {
        "the server name could not be found — are you offline?"
    } else if e.is_connect() {
        "no connection to the server — are you offline?"
    } else {
        "the connection failed"
    }
}

/// GET a small file (at most `limit` bytes).
pub fn get_small(c: &reqwest::blocking::Client, url: &str, limit: usize) -> Result<Vec<u8>, FetchError> {
    if !manifest::url_allowed(url) {
        return Err(FetchError::Insecure(url.into()));
    }
    let r = c.get(url).send().map_err(net)?;
    match r.status().as_u16() {
        200 => {}
        404 => return Err(FetchError::NotFound),
        s => return Err(FetchError::Http(s)),
    }
    let mut buf = Vec::new();
    r.take(limit as u64 + 1).read_to_end(&mut buf).map_err(|e| FetchError::Network(e.to_string()))?;
    if buf.len() > limit {
        return Err(FetchError::TooLarge);
    }
    Ok(buf)
}

/// Download progress, shared with the UI.
#[derive(Default)]
pub struct Progress {
    pub done: AtomicU64,
    pub total: AtomicU64,
    pub cancel: AtomicBool,
}

pub fn sha256_file(p: &Path) -> std::io::Result<(u64, String)> {
    let mut f = std::fs::File::open(p)?;
    let mut h = sha2::Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    let mut n = 0u64;
    loop {
        let k = f.read(&mut buf)?;
        if k == 0 {
            break;
        }
        n += k as u64;
        h.update(&buf[..k]);
    }
    Ok((n, manifest::hex(&h.finalize())))
}

/// Path of the `.part` file a download resumes from.
pub fn part_path(dest: &Path) -> PathBuf {
    let mut s = dest.as_os_str().to_owned();
    s.push(".part");
    PathBuf::from(s)
}

/// Download the manifest's installer to `dest`, resuming a previous `.part` file when
/// the server supports ranges, and verify it against the manifest before moving it
/// into place. A file that fails verification is deleted.
pub fn download_installer(c: &reqwest::blocking::Client, m: &Manifest, dest: &Path, progress: &Progress) -> Result<(), FetchError> {
    let want = m.installer.size;
    progress.total.store(want, Ordering::Relaxed);
    if let Ok((n, sha)) = sha256_file(dest) {
        if manifest::verify_installer_digest(m, n, &sha) {
            progress.done.store(want, Ordering::Relaxed);
            return Ok(()); // already downloaded and intact
        }
        let _ = std::fs::remove_file(dest);
    }
    if !manifest::url_allowed(&m.installer.url) {
        return Err(FetchError::Insecure(m.installer.url.clone()));
    }
    if let Some(dir) = dest.parent() {
        std::fs::create_dir_all(dir).map_err(|e| FetchError::Io(e.to_string()))?;
    }
    let part = part_path(dest);
    let mut have = std::fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
    if have > want {
        let _ = std::fs::remove_file(&part);
        have = 0;
    }
    if have < want {
        fetch_into(c, &m.installer.url, &part, have, want, progress)?;
    }
    let (n, sha) = sha256_file(&part).map_err(|e| FetchError::Io(e.to_string()))?;
    if !manifest::verify_installer_digest(m, n, &sha) {
        let _ = std::fs::remove_file(&part);
        return Err(FetchError::Corrupt);
    }
    std::fs::rename(&part, dest).map_err(|e| FetchError::Io(e.to_string()))?;
    Ok(())
}

fn fetch_into(c: &reqwest::blocking::Client, url: &str, part: &Path, have: u64, want: u64, progress: &Progress) -> Result<(), FetchError> {
    let mut req = c.get(url);
    if have > 0 {
        req = req.header(reqwest::header::RANGE, format!("bytes={have}-"));
    }
    let mut r = req.send().map_err(net)?;
    let status = r.status().as_u16();
    let (mut file, mut done) = match status {
        206 if have > 0 => {
            // the range must start exactly where the part file ends
            let ok = r.headers().get(reqwest::header::CONTENT_RANGE).and_then(|v| v.to_str().ok()).is_some_and(|v| v.starts_with(&format!("bytes {have}-")));
            if !ok {
                let _ = std::fs::remove_file(part);
                return Err(FetchError::Network("the server resumed at the wrong position; the download will restart".into()));
            }
            (std::fs::OpenOptions::new().append(true).open(part).map_err(|e| FetchError::Io(e.to_string()))?, have)
        }
        200 => (std::fs::File::create(part).map_err(|e| FetchError::Io(e.to_string()))?, 0), // no range support: start over
        416 => {
            let _ = std::fs::remove_file(part);
            return Err(FetchError::Network("the partial download is no longer valid; it will restart".into()));
        }
        404 => return Err(FetchError::NotFound),
        s => return Err(FetchError::Http(s)),
    };
    progress.done.store(done, Ordering::Relaxed);
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        if progress.cancel.load(Ordering::Relaxed) {
            let _ = file.flush();
            return Err(FetchError::Cancelled);
        }
        let k = match r.read(&mut buf) {
            Ok(0) => break,
            Ok(k) => k,
            Err(e) => {
                let _ = file.flush();
                return Err(FetchError::Network(format!("download interrupted ({e})")));
            }
        };
        done += k as u64;
        if done > want {
            drop(file);
            let _ = std::fs::remove_file(part);
            return Err(FetchError::Corrupt);
        }
        file.write_all(&buf[..k]).map_err(|e| FetchError::Io(e.to_string()))?;
        progress.done.store(done, Ordering::Relaxed);
    }
    file.sync_all().map_err(|e| FetchError::Io(e.to_string()))?;
    if done < want {
        return Err(FetchError::Network(format!("download interrupted at {done} of {want} bytes")));
    }
    Ok(())
}
