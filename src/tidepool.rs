//! Tidepool integration (optional): Aqua Glass as a client of the Tidepool audio
//! engine's local API (named pipe `\\.\pipe\tidepool-engine-<USER>`, one JSON
//! object per line, protocol 2 — see Tidepool's API.md).
//!
//! What it sets up, in the user's Tidepool mix:
//! * a virtual cable named "Aqua Glass" (Windows: "Speakers (Aqua Glass)");
//! * a strip named "Aqua Glass" that hears that cable, routed to the main bus.
//!
//! Aqua Glass then plays into the cable, and Spotify Soloist (a separate process
//! that plays by itself) is moved there with Tidepool's per-app device setting.
//! So everything Aqua Glass plays arrives on its own Tidepool channel, which
//! Aqua Glass can control: level, mute, and optionally its EQ / bass / pre-amp /
//! balance — applied in Tidepool, to Aqua Glass's audio only (Spotify included).
//!
//! Neither app needs the other: the client reconnects in the background while
//! Tidepool isn't running, and nothing in the mix is removed when Aqua Glass
//! stops using it. State is kept as plain JSON (`serde_json::Value`) and every
//! field is looked up defensively, so newer Tidepool versions with extra fields
//! keep working.

use serde_json::{json, Value};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const PROTOCOL: u64 = 2;
pub const CLIENT_NAME: &str = "aqua-glass";
/// Name of Aqua Glass's cable and strip in Tidepool.
pub const CHANNEL_NAME: &str = "Aqua Glass";
const MAX_LINE: usize = 1 << 20;

/// Tidepool's pipe name for the current Windows user (same rule as the engine).
pub fn pipe_name() -> String {
    let user: String = std::env::var("USERNAME").unwrap_or_else(|_| "user".into()).chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').collect();
    format!(r"\\.\pipe\tidepool-engine-{user}")
}

/// What the client knows about the engine.
#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub connected: bool,
    pub version: String,
    pub protocol: u64,
    pub rev: u64,
    pub config: Value,
    pub status: Value,
    pub devices: Value,
    /// Apps with audio sessions (from `list_sessions`): pid, process name, device.
    pub sessions: Value,
    /// Last `error` event from the engine (refused command etc.).
    pub last_error: Option<String>,
    /// A permission request the user must answer in the Tidepool window.
    pub permission: Option<String>,
    /// Why we're not connected (shown in Settings).
    pub offline_reason: Option<String>,
    /// Bumped on every change (consumers act once per change).
    pub gen: u64,
}

pub type Conn = (Box<dyn Read + Send>, Box<dyn Write + Send>);
pub type Connector = Arc<dyn Fn() -> io::Result<Conn> + Send + Sync>;
pub type Wake = Arc<dyn Fn() + Send + Sync>;

/// Background connection to the engine. Dropping it stops the threads.
pub struct Client {
    shared: Arc<Mutex<Snapshot>>,
    tx: mpsc::Sender<Value>,
    stop: Arc<AtomicBool>,
}

impl Client {
    /// Connect to the real engine (Windows) and keep reconnecting every `retry`.
    pub fn start_default(wake: Wake) -> Client {
        Client::start(Arc::new(|| platform::connect(&pipe_name())), wake, Duration::from_secs(5))
    }

    pub fn start(connect: Connector, wake: Wake, retry: Duration) -> Client {
        let shared = Arc::new(Mutex::new(Snapshot { offline_reason: Some("connecting…".into()), ..Default::default() }));
        let (tx, rx) = mpsc::channel::<Value>();
        let stop = Arc::new(AtomicBool::new(false));
        let (s2, st2) = (shared.clone(), stop.clone());
        let rx = Arc::new(Mutex::new(rx));
        std::thread::Builder::new()
            .name("tidepool-client".into())
            .spawn(move || {
                while !st2.load(Ordering::Relaxed) {
                    match connect() {
                        Ok((r, w)) => {
                            session(r, w, &s2, &rx, &st2, &wake);
                            let mut s = s2.lock().unwrap();
                            s.connected = false;
                            s.gen += 1;
                            if s.offline_reason.is_none() {
                                s.offline_reason = Some("Tidepool's engine closed the connection".into());
                            }
                            drop(s);
                            wake();
                        }
                        Err(e) => {
                            let mut s = s2.lock().unwrap();
                            let why = platform::explain(&e);
                            if s.offline_reason.as_deref() != Some(why.as_str()) || s.connected {
                                s.connected = false;
                                s.offline_reason = Some(why);
                                s.gen += 1;
                                drop(s);
                                wake();
                            }
                        }
                    }
                    // drop requests queued while offline (they'd act on stale state)
                    while rx.lock().unwrap().try_recv().is_ok() {}
                    let until = Instant::now() + retry;
                    while Instant::now() < until && !st2.load(Ordering::Relaxed) {
                        std::thread::sleep(Duration::from_millis(100));
                    }
                }
            })
            .expect("tidepool thread");
        Client { shared, tx, stop }
    }

    pub fn snapshot(&self) -> Snapshot {
        self.shared.lock().unwrap().clone()
    }

    pub fn gen(&self) -> u64 {
        self.shared.lock().unwrap().gen
    }

    pub fn send(&self, req: Value) {
        let _ = self.tx.send(req);
    }

    pub fn command(&self, cmd: Value) {
        self.send(json!({"op": "command", "command": cmd}));
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn session(r: Box<dyn Read + Send>, mut w: Box<dyn Write + Send>, shared: &Arc<Mutex<Snapshot>>, rx: &Arc<Mutex<mpsc::Receiver<Value>>>, stop: &Arc<AtomicBool>, wake: &Wake) {
    let line = |v: &Value| format!("{v}\n");
    if w.write_all(line(&json!({"op": "hello", "client": CLIENT_NAME, "protocol": PROTOCOL})).as_bytes()).is_err() || w.write_all(line(&json!({"op": "get_state"})).as_bytes()).is_err() {
        return;
    }
    let done = Arc::new(AtomicBool::new(false));
    // state refresh requests from the reader (coalesced: at most every 250 ms)
    let want_state = Arc::new(AtomicBool::new(false));
    let writer = {
        let (rx, done, stop, want) = (rx.clone(), done.clone(), stop.clone(), want_state.clone());
        std::thread::Builder::new()
            .name("tidepool-writer".into())
            .spawn(move || {
                let mut last_state = Instant::now() - Duration::from_secs(1);
                while !done.load(Ordering::Relaxed) && !stop.load(Ordering::Relaxed) {
                    let msg = rx.lock().unwrap().recv_timeout(Duration::from_millis(100));
                    if let Ok(v) = msg {
                        if w.write_all(format!("{v}\n").as_bytes()).is_err() {
                            break;
                        }
                    }
                    if want.load(Ordering::Relaxed) && last_state.elapsed() >= Duration::from_millis(250) {
                        want.store(false, Ordering::Relaxed);
                        last_state = Instant::now();
                        if w.write_all(b"{\"op\":\"get_state\"}\n").is_err() {
                            break;
                        }
                    }
                }
            })
            .expect("tidepool writer")
    };
    let mut reader = BufReader::new(r);
    let mut buf = String::new();
    loop {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        buf.clear();
        match reader.by_ref().take(MAX_LINE as u64).read_line(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        let Ok(ev) = serde_json::from_str::<Value>(buf.trim()) else { continue };
        let mut s = shared.lock().unwrap();
        let changed = apply_event(&mut s, &ev, &want_state);
        if changed {
            s.gen += 1;
        }
        let quit = ev["ev"] == "shutting_down";
        drop(s);
        if changed {
            wake();
        }
        if quit {
            break;
        }
    }
    done.store(true, Ordering::Relaxed);
    let _ = writer.join();
}

/// Fold one engine event into the snapshot. Returns whether anything changed.
fn apply_event(s: &mut Snapshot, ev: &Value, want_state: &AtomicBool) -> bool {
    match ev["ev"].as_str().unwrap_or("") {
        "hello" => {
            s.version = ev["version"].as_str().unwrap_or("").to_string();
            s.protocol = ev["protocol"].as_u64().unwrap_or(0);
            if s.protocol < PROTOCOL {
                s.offline_reason = Some(format!("Tidepool {} speaks protocol {}; Aqua Glass needs {} or newer — update Tidepool.", s.version, s.protocol, PROTOCOL));
                s.connected = false;
            } else {
                s.connected = true;
                s.offline_reason = None;
            }
            true
        }
        "state" => {
            s.rev = ev["rev"].as_u64().unwrap_or(0);
            s.config = ev["config"].clone();
            s.devices = ev["devices"].clone();
            s.status = ev["status"].clone();
            true
        }
        // a command was applied (by us, the Tidepool window, a macro pad…):
        // re-read the state instead of re-implementing Tidepool's reducer
        "applied" => {
            s.rev = ev["rev"].as_u64().unwrap_or(s.rev);
            want_state.store(true, Ordering::Relaxed);
            false
        }
        "devices" => {
            s.devices = ev["devices"].clone();
            true
        }
        "sessions" => {
            s.sessions = ev["sessions"].clone();
            true
        }
        "status" => {
            s.status = ev["status"].clone();
            true
        }
        "error" => {
            s.last_error = ev["message"].as_str().map(str::to_string);
            true
        }
        "permission_request" => {
            s.permission = ev["message"].as_str().map(str::to_string);
            true
        }
        "shutting_down" => {
            s.connected = false;
            s.offline_reason = Some("Tidepool was closed".into());
            true
        }
        _ => false, // meters, sessions, … (unknown events are ignored by design)
    }
}

// ---------------------------------------------------------------------------
// The Aqua Glass channel in the user's mix

/// Aqua Glass's cable and strip as found in the engine's state.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Channel {
    pub cable: Option<u64>,
    pub cable_attached: bool,
    pub cable_error: Option<String>,
    /// Windows endpoint id of the cable's playback side (where apps play into).
    pub playback_endpoint: Option<String>,
    /// That endpoint's Windows name, e.g. "Speakers (Aqua Glass)".
    pub playback_name: Option<String>,
    pub cables_unavailable: Option<String>,
    pub strip: Option<u64>,
    pub strip_hears_cable: bool,
    pub routed_to: Vec<String>,
    pub fader_db: f32,
    pub mute: bool,
    pub graphic_eq: Option<u64>,
    pub shelf_eq: Option<u64>,
    /// First bus that plays to a device (where a new strip is routed).
    pub main_bus: Option<(u64, String)>,
}

impl Channel {
    /// Cable and strip exist and are wired up.
    pub fn ready(&self) -> bool {
        self.cable.is_some() && self.strip.is_some() && self.strip_hears_cable && !self.routed_to.is_empty()
    }
    pub fn target(&self) -> Option<Value> {
        self.strip.map(|id| json!({"kind": "strip", "id": id}))
    }
}

fn arr(v: &Value) -> impl Iterator<Item = &Value> {
    v.as_array().into_iter().flatten()
}

pub fn find_channel(s: &Snapshot) -> Channel {
    let mut ch = Channel::default();
    let cfg = &s.config;
    if let Some(c) = arr(&cfg["virtual_devices"]["cables"]).find(|c| c["name"].as_str() == Some(CHANNEL_NAME)) {
        ch.cable = c["id"].as_u64();
    }
    ch.cables_unavailable = s.status["cables_unavailable"].as_str().map(str::to_string);
    if let Some(id) = ch.cable {
        if let Some(cs) = arr(&s.status["cables"]).find(|c| c["id"].as_u64() == Some(id)) {
            ch.cable_attached = cs["attached"].as_bool().unwrap_or(false);
            ch.cable_error = cs["error"].as_str().map(str::to_string);
            ch.playback_endpoint = cs["playback_endpoint"].as_str().map(str::to_string);
        }
        ch.playback_name = arr(&s.devices)
            .find(|d| d["cable"].as_u64() == Some(id) && d["flow"] == "render")
            .or_else(|| ch.playback_endpoint.as_ref().and_then(|ep| arr(&s.devices).find(|d| d["id"].as_str() == Some(ep.as_str()))))
            .and_then(|d| d["name"].as_str())
            .map(str::to_string);
    }
    let buses: Vec<&Value> = arr(&cfg["buses"]).collect();
    ch.main_bus = buses.iter().find(|b| b["output"]["type"] == "device").and_then(|b| Some((b["id"].as_u64()?, b["name"].as_str().unwrap_or("").to_string())));
    if let Some(st) = arr(&cfg["strips"]).find(|st| st["name"].as_str() == Some(CHANNEL_NAME)) {
        ch.strip = st["id"].as_u64();
        ch.strip_hears_cable = st["source"]["type"] == "cable" && ch.cable.is_some() && st["source"]["cable"].as_u64() == ch.cable;
        ch.fader_db = st["fader_db"].as_f64().unwrap_or(0.0) as f32;
        ch.mute = st["mute"].as_bool().unwrap_or(false);
        for r in arr(&st["routes"]) {
            let bid = r["bus"].as_u64();
            let name = buses.iter().find(|b| b["id"].as_u64() == bid).and_then(|b| b["name"].as_str()).unwrap_or("?");
            ch.routed_to.push(name.to_string());
        }
        ch.graphic_eq = arr(&st["effects"]).find(|e| e["type"] == "graphic_eq").and_then(|e| e["id"].as_u64());
        ch.shelf_eq = arr(&st["effects"]).find(|e| e["type"] == "eq").and_then(|e| e["id"].as_u64());
    }
    ch
}

/// The next command that moves the mix towards a complete Aqua Glass channel,
/// or `None` when it's complete (or can't be completed). One step at a time:
/// each needs the engine's answer (new ids) before the next.
pub fn next_setup_step(ch: &Channel) -> Option<Value> {
    if ch.cable.is_none() {
        if ch.cables_unavailable.is_some() {
            return None;
        }
        return Some(json!({"cmd": "add_cable", "name": CHANNEL_NAME}));
    }
    let cable = ch.cable?;
    let source = json!({"type": "cable", "cable": cable});
    match ch.strip {
        None => return Some(json!({"cmd": "add_strip", "name": CHANNEL_NAME, "source": source})),
        Some(id) if !ch.strip_hears_cable => return Some(json!({"cmd": "set_strip_source", "strip": id, "source": source})),
        _ => {}
    }
    if ch.routed_to.is_empty() {
        let (bus, _) = ch.main_bus.clone()?;
        return Some(json!({"cmd": "set_route", "strip": ch.strip?, "bus": bus, "on": true, "level_db": 0.0}));
    }
    None
}

/// Aqua Glass's EQ / bass / pre-amp / balance as Tidepool settings on the
/// channel strip. `None` for the EQ / bass means "flat" (feature off).
#[derive(Clone, Debug, PartialEq)]
pub struct ChannelDsp {
    pub eq: Option<[f32; 10]>,
    pub bass_db: Option<f32>,
    pub preamp_db: f32,
    pub balance: f32,
}

impl ChannelDsp {
    pub fn flat() -> Self {
        ChannelDsp { eq: None, bass_db: None, preamp_db: 0.0, balance: 0.0 }
    }
}

/// Commands that make the channel strip process `want`, skipping values already
/// sent (`sent` remembers them per effect/parameter; clear it on reconnect).
/// Missing effects are added first; their parameters follow once they exist.
///
/// Mapping: Aqua Glass's 10 bands (31 Hz…16 kHz, one octave) → Tidepool's
/// graphic EQ `g1`…`g10` (31.5 Hz…16 kHz, one-octave peaking); bass boost →
/// band 1 of the strip's parametric EQ as a 120 Hz low shelf (Q 0.71, the same
/// shape Aqua Glass uses); pre-amp → strip gain; balance → strip pan.
pub fn dsp_commands(ch: &Channel, want: &ChannelDsp, sent: &mut std::collections::HashMap<String, f32>) -> Vec<Value> {
    let Some(target) = ch.target() else { return vec![] };
    let strip = ch.strip.unwrap();
    let mut out = Vec::new();
    fn put(sent: &mut std::collections::HashMap<String, f32>, key: String, value: f32, cmd: Value, out: &mut Vec<Value>) {
        if sent.get(&key).is_none_or(|v| (v - value).abs() > 1e-3) {
            sent.insert(key, value);
            out.push(cmd);
        }
    }
    put(sent, "gain".into(), want.preamp_db, json!({"cmd": "set_gain", "strip": strip, "db": want.preamp_db}), &mut out);
    put(sent, "pan".into(), want.balance, json!({"cmd": "set_pan", "strip": strip, "pan": want.balance}), &mut out);
    match ch.graphic_eq {
        None if want.eq.is_some() => {
            if !sent.contains_key("add:graphic_eq") {
                sent.insert("add:graphic_eq".into(), 1.0);
                out.push(json!({"cmd": "add_effect", "target": target, "effect_type": "graphic_eq", "index": 0}));
            }
        }
        None => {}
        Some(e) => {
            let on = want.eq.is_some();
            put(sent, format!("{e}:on"), on as u8 as f32, json!({"cmd": "set_effect_enabled", "target": target, "effect": e, "on": on}), &mut out);
            let g = want.eq.unwrap_or([0.0; 10]);
            for (i, v) in g.iter().enumerate() {
                let p = format!("g{}", i + 1);
                put(sent, format!("{e}:{p}"), *v, json!({"cmd": "set_effect_param", "target": target, "effect": e, "param": p, "value": v}), &mut out);
            }
        }
    }
    match ch.shelf_eq {
        None if want.bass_db.is_some() => {
            if !sent.contains_key("add:eq") {
                sent.insert("add:eq".into(), 1.0);
                out.push(json!({"cmd": "add_effect", "target": target, "effect_type": "eq"}));
            }
        }
        None => {}
        Some(e) => {
            let on = want.bass_db.is_some();
            let db = want.bass_db.unwrap_or(0.0);
            if on {
                for (p, v) in [("b1.kind", 1.0), ("b1.freq", 120.0), ("b1.q", 0.71), ("b1.on", 1.0)] {
                    put(sent, format!("{e}:{p}"), v, json!({"cmd": "set_effect_param", "target": target, "effect": e, "param": p, "value": v}), &mut out);
                }
            }
            put(sent, format!("{e}:b1.gain"), db, json!({"cmd": "set_effect_param", "target": target, "effect": e, "param": "b1.gain", "value": db}), &mut out);
            put(sent, format!("{e}:on"), on as u8 as f32, json!({"cmd": "set_effect_enabled", "target": target, "effect": e, "on": on}), &mut out);
        }
    }
    out
}

/// Spotify Soloist's audio session (it plays by itself, so Tidepool moves it
/// onto the Aqua Glass cable): (pid, Windows device id it plays to).
pub fn soloist_session(s: &Snapshot) -> Option<(u32, String)> {
    arr(&s.sessions)
        .find(|x| x["process_name"].as_str().is_some_and(|n| n.to_ascii_lowercase().contains("soloist")))
        .and_then(|x| Some((x["pid"].as_u64()? as u32, x["device_id"].as_str().unwrap_or("").to_string())))
}

// ---------------------------------------------------------------------------
// Transport

#[cfg(windows)]
mod platform {
    //! Overlapped named-pipe client (reads and writes run on separate threads;
    //! a synchronous handle would serialize them). Same approach as Tidepool's
    //! own `proto::pipe`.
    use super::Conn;
    use std::io::{self, Read, Write};
    use std::sync::Arc;
    use windows::core::{HSTRING, PCWSTR};
    use windows::Win32::Foundation::{CloseHandle, ERROR_BROKEN_PIPE, ERROR_FILE_NOT_FOUND, ERROR_IO_PENDING, ERROR_PIPE_BUSY, GENERIC_READ, GENERIC_WRITE, HANDLE};
    use windows::Win32::Storage::FileSystem::{CreateFileW, ReadFile, WriteFile, FILE_FLAGS_AND_ATTRIBUTES, FILE_FLAG_OVERLAPPED, FILE_SHARE_NONE, OPEN_EXISTING, SECURITY_IDENTIFICATION, SECURITY_SQOS_PRESENT};
    use windows::Win32::System::Pipes::WaitNamedPipeW;
    use windows::Win32::System::Threading::CreateEventW;
    use windows::Win32::System::IO::{GetOverlappedResult, OVERLAPPED};

    fn win_err(e: windows::core::Error) -> io::Error {
        let code = e.code().0 as u32;
        if code & 0xFFFF_0000 == 0x8007_0000 {
            io::Error::from_raw_os_error((code & 0xFFFF) as i32)
        } else {
            io::Error::other(e)
        }
    }

    struct Pipe(HANDLE);
    unsafe impl Send for Pipe {}
    unsafe impl Sync for Pipe {}
    impl Drop for Pipe {
        fn drop(&mut self) {
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
    struct Ev(HANDLE);
    impl Drop for Ev {
        fn drop(&mut self) {
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }

    impl Pipe {
        fn overlapped(&self, op: impl FnOnce(*mut OVERLAPPED) -> windows::core::Result<()>) -> io::Result<u32> {
            let ev = Ev(unsafe { CreateEventW(None, true, false, PCWSTR::null()) }.map_err(win_err)?);
            let mut ov = OVERLAPPED { hEvent: ev.0, ..Default::default() };
            match op(&mut ov) {
                Ok(()) => {}
                Err(e) if e.code() == ERROR_IO_PENDING.to_hresult() => {}
                Err(e) => return Err(win_err(e)),
            }
            let mut n = 0u32;
            unsafe { GetOverlappedResult(self.0, &ov, &mut n, true) }.map_err(win_err)?;
            Ok(n)
        }
    }

    struct Side(Arc<Pipe>);
    impl Read for Side {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            let h = self.0 .0;
            match self.0.overlapped(|ov| unsafe { ReadFile(h, Some(buf), None, Some(ov)) }) {
                Ok(n) => Ok(n as usize),
                Err(e) if e.raw_os_error() == Some(ERROR_BROKEN_PIPE.0 as i32) => Ok(0),
                Err(e) => Err(e),
            }
        }
    }
    impl Write for Side {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            let h = self.0 .0;
            self.0.overlapped(|ov| unsafe { WriteFile(h, Some(buf), None, Some(ov)) }).map(|n| n as usize)
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    pub fn connect(name: &str) -> io::Result<Conn> {
        let wname = HSTRING::from(name);
        loop {
            let r = unsafe {
                CreateFileW(
                    &wname,
                    (GENERIC_READ | GENERIC_WRITE).0,
                    FILE_SHARE_NONE,
                    None,
                    OPEN_EXISTING,
                    // identification-level impersonation only: the engine can't act as us
                    FILE_FLAG_OVERLAPPED | FILE_FLAGS_AND_ATTRIBUTES(SECURITY_SQOS_PRESENT.0 | SECURITY_IDENTIFICATION.0),
                    None,
                )
            };
            match r {
                Ok(h) => {
                    let p = Arc::new(Pipe(h));
                    return Ok((Box::new(Side(p.clone())), Box::new(Side(p))));
                }
                Err(e) if e.code() == ERROR_PIPE_BUSY.to_hresult() => {
                    if !unsafe { WaitNamedPipeW(&wname, 2000) }.as_bool() {
                        return Err(io::Error::new(io::ErrorKind::TimedOut, "engine pipe busy"));
                    }
                }
                Err(e) if e.code() == ERROR_FILE_NOT_FOUND.to_hresult() => return Err(io::Error::new(io::ErrorKind::NotFound, "Tidepool isn't running")),
                Err(e) => return Err(win_err(e)),
            }
        }
    }

    pub fn explain(e: &io::Error) -> String {
        match e.kind() {
            io::ErrorKind::NotFound => "Tidepool isn't running (start it and Aqua Glass connects by itself).".into(),
            io::ErrorKind::PermissionDenied => "Tidepool's engine refused the connection (it only accepts apps of the same Windows user).".into(),
            _ => format!("Couldn't reach Tidepool: {e}"),
        }
    }
}

#[cfg(not(windows))]
mod platform {
    use super::Conn;
    use std::io;
    /// Tidepool is Windows-only. For development, `AQUA_TIDEPOOL_TCP=host:port`
    /// connects to a stand-in engine over TCP (non-Windows builds only).
    pub fn connect(_name: &str) -> io::Result<Conn> {
        if let Ok(addr) = std::env::var("AQUA_TIDEPOOL_TCP") {
            let s = std::net::TcpStream::connect(addr.trim())?;
            return Ok((Box::new(s.try_clone()?), Box::new(s)));
        }
        Err(io::Error::new(io::ErrorKind::Unsupported, "Tidepool runs on Windows only"))
    }
    pub fn explain(e: &io::Error) -> String {
        if e.kind() == io::ErrorKind::Unsupported {
            "Tidepool runs on Windows only.".into()
        } else {
            format!("Couldn't reach Tidepool: {e}")
        }
    }
}
