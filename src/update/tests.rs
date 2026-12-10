//! Updater tests against a local HTTP server that behaves like GitHub's release
//! download endpoint (redirects, `Range` requests), plus failure modes: interrupted
//! connections, servers without range support, tampered files, missing files and an
//! unreachable server.

use super::download::{self, FetchError, Progress};
use super::manifest::tests::{manifest, signed, test_signer};
use super::manifest::{self, Signer};
use super::{check_once, CheckResult};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

#[derive(Default)]
struct Behaviour {
    files: HashMap<String, Vec<u8>>,
    redirects: HashMap<String, String>,
    /// Cut the connection after this many body bytes, for the first N responses.
    cut_after: Option<(usize, usize)>,
    /// Ignore `Range` headers (always answer 200 with the whole file).
    no_ranges: bool,
    requests: Vec<String>,
}

struct Server {
    base: String,
    b: Arc<Mutex<Behaviour>>,
}

impl Server {
    fn start() -> Server {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://127.0.0.1:{}", l.local_addr().unwrap().port());
        let b = Arc::new(Mutex::new(Behaviour::default()));
        let served = Arc::new(AtomicUsize::new(0));
        let (b2, s2) = (b.clone(), served.clone());
        std::thread::spawn(move || {
            for s in l.incoming().flatten() {
                let (b, served) = (b2.clone(), s2.clone());
                std::thread::spawn(move || handle(s, &b, &served));
            }
        });
        Server { base, b }
    }
    fn put(&self, path: &str, data: &[u8]) {
        self.b.lock().unwrap().files.insert(path.into(), data.to_vec());
    }
    fn url(&self, path: &str) -> String {
        format!("{}{path}", self.base)
    }
    fn requests(&self) -> Vec<String> {
        self.b.lock().unwrap().requests.clone()
    }
}

fn handle(s: TcpStream, b: &Mutex<Behaviour>, served: &AtomicUsize) {
    let mut r = BufReader::new(s.try_clone().unwrap());
    let mut line = String::new();
    if r.read_line(&mut line).is_err() {
        return;
    }
    let path = line.split_whitespace().nth(1).unwrap_or("/").to_string();
    let mut range: Option<u64> = None;
    loop {
        let mut h = String::new();
        if r.read_line(&mut h).is_err() || h == "\r\n" || h.is_empty() {
            break;
        }
        if let Some(v) = h.to_ascii_lowercase().strip_prefix("range: bytes=") {
            range = v.trim().trim_end_matches('-').parse().ok();
        }
    }
    let mut w = s;
    let mut g = b.lock().unwrap();
    g.requests.push(format!("{path}{}", range.map(|r| format!(" from {r}")).unwrap_or_default()));
    if let Some(to) = g.redirects.get(&path).cloned() {
        let _ = write!(w, "HTTP/1.1 302 Found\r\nLocation: {to}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        return;
    }
    let Some(data) = g.files.get(&path).cloned() else {
        let _ = write!(w, "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        return;
    };
    let n = served.fetch_add(1, Ordering::SeqCst);
    let cut = g.cut_after.filter(|(_, times)| n < *times).map(|(at, _)| at);
    let (status, body, extra) = match range.filter(|_| !g.no_ranges) {
        Some(from) if from as usize >= data.len() => ("416 Range Not Satisfiable", Vec::new(), String::new()),
        Some(from) => ("206 Partial Content", data[from as usize..].to_vec(), format!("Content-Range: bytes {from}-{}/{}\r\n", data.len() - 1, data.len())),
        None => ("200 OK", data.clone(), String::new()),
    };
    drop(g);
    let _ = write!(w, "HTTP/1.1 {status}\r\nContent-Length: {}\r\n{extra}Connection: close\r\n\r\n", body.len());
    let body = match cut {
        Some(at) => &body[..at.min(body.len())],
        None => &body[..],
    };
    let _ = w.write_all(body);
    let _ = w.flush();
    // dropping the stream mid-body is the "interrupted download"
}

fn installer_bytes(len: usize) -> Vec<u8> {
    (0..len).map(|i| (i * 31 % 251) as u8).collect()
}

/// A server publishing a signed release of `version` the way the release workflow does.
fn publish(srv: &Server, s: &Signer, version: &str, data: &[u8]) -> manifest::Manifest {
    let name = manifest::installer_name(version);
    let m = manifest(version, &srv.url(&format!("/download/v{version}/{name}")), data, s);
    let (bytes, sig) = signed(&m, s);
    srv.put(&format!("/download/v{version}/{name}"), data);
    srv.put("/latest/latest.json", &bytes);
    srv.put("/latest/latest.json.sig", sig.as_bytes());
    m
}

fn client() -> reqwest::blocking::Client {
    download::client(std::time::Duration::from_secs(20)).unwrap()
}

fn tmpdir(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("aqua-update-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn detects_a_newly_published_release() {
    let srv = Server::start();
    let (s, keys) = test_signer();
    let base = srv.url("/latest");
    // nothing published yet (or a release without update information): not an error
    assert!(matches!(check_once(&base, &keys, "1.0.0"), CheckResult::NoRelease));
    publish(&srv, &s, "1.0.0", b"one");
    assert!(matches!(check_once(&base, &keys, "1.0.0"), CheckResult::UpToDate(Some(ref v)) if v == "1.0.0"));
    publish(&srv, &s, "1.1.0", b"two");
    match check_once(&base, &keys, "1.0.0") {
        CheckResult::Available(m) => assert_eq!(m.version, "1.1.0"),
        other => panic!("expected an update, got {other:?}"),
    }
    // a development build ahead of the release is never "updated" backwards
    assert!(matches!(check_once(&base, &keys, "1.2.0"), CheckResult::Ahead(ref v) if v == "1.1.0"));
}

#[test]
fn follows_https_like_redirects_to_the_asset() {
    // github.com/…/releases/latest/download/x redirects to the asset host
    let srv = Server::start();
    let (s, keys) = test_signer();
    publish(&srv, &s, "2.0.0", b"x");
    {
        let mut b = srv.b.lock().unwrap();
        b.redirects.insert("/gh/latest.json".into(), srv.url("/latest/latest.json"));
        b.redirects.insert("/gh/latest.json.sig".into(), srv.url("/latest/latest.json.sig"));
    }
    assert!(matches!(check_once(&srv.url("/gh"), &keys, "1.0.0"), CheckResult::Available(_)));
    // a redirect to plain http on another host is refused
    srv.b.lock().unwrap().redirects.insert("/evil/latest.json".into(), "http://example.com/latest.json".into());
    assert!(matches!(check_once(&srv.url("/evil"), &keys, "1.0.0"), CheckResult::Unreachable(_)));
}

#[test]
fn tampered_or_unsigned_releases_are_rejected() {
    let srv = Server::start();
    let (s, keys) = test_signer();
    let base = srv.url("/latest");
    let m = publish(&srv, &s, "1.5.0", b"x");
    let mut evil = m.clone();
    evil.installer.url = srv.url("/evil.exe");
    srv.put("/latest/latest.json", &serde_json::to_vec_pretty(&evil).unwrap()); // old signature
    assert!(matches!(check_once(&base, &keys, "1.0.0"), CheckResult::Rejected(_)));
    srv.b.lock().unwrap().files.remove("/latest/latest.json.sig");
    assert!(matches!(check_once(&base, &keys, "1.0.0"), CheckResult::Rejected(ref e) if e.contains("no signature")));
    // signed by someone else
    let (other, _) = test_signer();
    publish(&srv, &other, "1.5.0", b"x");
    assert!(matches!(check_once(&base, &keys, "1.0.0"), CheckResult::Rejected(ref e) if e.contains("unknown key")));
}

#[test]
fn prerelease_manifests_are_never_offered() {
    let srv = Server::start();
    let (s, keys) = test_signer();
    let mut m = manifest("3.0.0", &srv.url("/a"), b"x", &s);
    m.version = "3.0.0-rc.1".into();
    m.tag = "v3.0.0-rc.1".into();
    let (bytes, sig) = signed(&m, &s);
    srv.put("/latest/latest.json", &bytes);
    srv.put("/latest/latest.json.sig", sig.as_bytes());
    assert!(matches!(check_once(&srv.url("/latest"), &keys, "1.0.0"), CheckResult::Rejected(ref e) if e.contains("pre-release")));
}

#[test]
fn unreachable_server_is_reported_not_fatal() {
    let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port(); // closed again
    let (_, keys) = test_signer();
    assert!(matches!(check_once(&format!("http://127.0.0.1:{port}/latest"), &keys, "1.0.0"), CheckResult::Unreachable(_)));
    assert!(matches!(check_once("http://example.com/latest", &keys, "1.0.0"), CheckResult::Unreachable(ref e) if e.contains("insecure")), "plain http to the internet is refused");
}

#[test]
fn downloads_stream_to_disk_and_verify() {
    let srv = Server::start();
    let (s, _) = test_signer();
    let data = installer_bytes(300_000);
    let m = publish(&srv, &s, "1.1.0", &data);
    let dir = tmpdir("dl");
    let dest = dir.join(&m.installer.name);
    let p = Progress::default();
    download::download_installer(&client(), &m, &dest, &p).unwrap();
    assert_eq!(std::fs::read(&dest).unwrap(), data);
    assert_eq!(p.done.load(Ordering::SeqCst), data.len() as u64);
    assert!(!download::part_path(&dest).exists());
    // already there: no new request
    let before = srv.requests().len();
    download::download_installer(&client(), &m, &dest, &p).unwrap();
    assert_eq!(srv.requests().len(), before);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn interrupted_downloads_resume_where_they_stopped() {
    let srv = Server::start();
    let (s, _) = test_signer();
    let data = installer_bytes(500_000);
    let m = publish(&srv, &s, "1.1.0", &data);
    srv.b.lock().unwrap().cut_after = Some((200_000, 1)); // first response dies at 40 %
    let dir = tmpdir("resume");
    let dest = dir.join(&m.installer.name);
    let p = Progress::default();
    let e = download::download_installer(&client(), &m, &dest, &p).unwrap_err();
    assert!(matches!(e, FetchError::Network(_)), "{e}");
    assert_eq!(std::fs::metadata(download::part_path(&dest)).unwrap().len(), 200_000, "partial file kept");
    assert!(!dest.exists(), "never installed half a file");
    download::download_installer(&client(), &m, &dest, &p).unwrap();
    assert_eq!(std::fs::read(&dest).unwrap(), data);
    assert!(srv.requests().iter().any(|r| r.ends_with(" from 200000")), "second request asked for the rest: {:?}", srv.requests());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn servers_without_range_support_restart_cleanly() {
    let srv = Server::start();
    let (s, _) = test_signer();
    let data = installer_bytes(120_000);
    let m = publish(&srv, &s, "1.1.0", &data);
    {
        let mut b = srv.b.lock().unwrap();
        b.cut_after = Some((50_000, 1));
        b.no_ranges = true;
    }
    let dir = tmpdir("norange");
    let dest = dir.join(&m.installer.name);
    let p = Progress::default();
    assert!(download::download_installer(&client(), &m, &dest, &p).is_err());
    download::download_installer(&client(), &m, &dest, &p).unwrap();
    assert_eq!(std::fs::read(&dest).unwrap(), data, "a 200 answer replaces the partial file instead of appending");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn corrupted_or_substituted_installers_are_deleted() {
    let srv = Server::start();
    let (s, _) = test_signer();
    let data = installer_bytes(64_000);
    let m = publish(&srv, &s, "1.1.0", &data);
    let mut evil = data.clone();
    evil[1000] ^= 0xff;
    srv.put(&format!("/download/v1.1.0/{}", m.installer.name), &evil); // same size, one byte changed
    let dir = tmpdir("corrupt");
    let dest = dir.join(&m.installer.name);
    let e = download::download_installer(&client(), &m, &dest, &Progress::default()).unwrap_err();
    assert!(matches!(e, FetchError::Corrupt), "{e}");
    assert!(!dest.exists() && !download::part_path(&dest).exists(), "nothing is left to install");
    // longer than announced
    srv.put(&format!("/download/v1.1.0/{}", m.installer.name), &installer_bytes(70_000));
    assert!(matches!(download::download_installer(&client(), &m, &dest, &Progress::default()), Err(FetchError::Corrupt)));
    // a tampered file already on disk is replaced, not trusted
    srv.put(&format!("/download/v1.1.0/{}", m.installer.name), &data);
    std::fs::write(&dest, &evil).unwrap();
    download::download_installer(&client(), &m, &dest, &Progress::default()).unwrap();
    assert_eq!(std::fs::read(&dest).unwrap(), data);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cancel_keeps_the_partial_download() {
    let srv = Server::start();
    let (s, _) = test_signer();
    let m = publish(&srv, &s, "1.1.0", &installer_bytes(100_000));
    let dir = tmpdir("cancel");
    let dest = dir.join(&m.installer.name);
    let p = Progress::default();
    p.cancel.store(true, Ordering::SeqCst);
    assert!(matches!(download::download_installer(&client(), &m, &dest, &p), Err(FetchError::Cancelled)));
    assert!(!dest.exists());
    p.cancel.store(false, Ordering::SeqCst);
    download::download_installer(&client(), &m, &dest, &p).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn missing_installer_is_reported() {
    let srv = Server::start();
    let (s, _) = test_signer();
    let m = publish(&srv, &s, "1.1.0", b"abc");
    srv.b.lock().unwrap().files.remove(&format!("/download/v1.1.0/{}", m.installer.name));
    let dir = tmpdir("missing");
    assert!(matches!(download::download_installer(&client(), &m, &dir.join(&m.installer.name), &Progress::default()), Err(FetchError::NotFound)));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn small_files_are_size_limited() {
    let srv = Server::start();
    srv.put("/big", &vec![b'x'; 2000]);
    assert!(matches!(download::get_small(&client(), &srv.url("/big"), 1000), Err(FetchError::TooLarge)));
    assert_eq!(download::get_small(&client(), &srv.url("/big"), 2000).unwrap().len(), 2000);
}
