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
    /// What Tidepool lets Aqua Glass do: None = engine too old to say (full),
    /// Some(Null) = the user is being asked, Some({"level": …}).
    pub access: Option<Value>,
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
        // what the user allowed (also when they change it later): until then
        // every request but the hello is refused, so read the state once known
        "access" => {
            s.access = Some(ev["access"].clone());
            if !ev["access"].is_null() {
                want_state.store(true, Ordering::Relaxed);
            }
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
// What Tidepool lets Aqua Glass do

/// The answer the user gave in Tidepool (Settings › Other apps).
#[derive(Clone, Debug, PartialEq)]
pub enum Access {
    /// Engine from before per-app access: behaves like full control.
    Unknown,
    /// Tidepool is asking the user right now.
    Waiting,
    Full,
    /// Only these inputs / outputs: ("strip" | "bus", id).
    Channels(Vec<(String, u64)>),
    Watch,
    Blocked,
}

pub fn access(s: &Snapshot) -> Access {
    match &s.access {
        None => Access::Unknown,
        Some(Value::Null) => Access::Waiting,
        Some(a) => match a["level"].as_str().unwrap_or("") {
            "full" => Access::Full,
            "channels" => Access::Channels(arr(&a["targets"]).filter_map(|t| Some((t["kind"].as_str()?.to_string(), t["id"].as_u64()?))).collect()),
            "watch" => Access::Watch,
            "blocked" => Access::Blocked,
            _ => Access::Watch, // something newer we don't know: only look
        },
    }
}

impl Access {
    /// May create cables and strips (the automatic setup).
    pub fn may_set_up(&self) -> bool {
        matches!(self, Access::Unknown | Access::Full)
    }
}

// ---------------------------------------------------------------------------
// Parametric EQ (Tidepool's "eq" effect: up to 12 bands)

pub mod peq {
    //! Tidepool's parametric EQ bands and their response, computed exactly as
    //! Tidepool's `BiquadCoeffs` does (RBJ cookbook, same clamps), so the curve
    //! Aqua Glass draws is the one Tidepool applies.
    use serde_json::{json, Value};

    pub const MAX_BANDS: usize = 12;
    /// Band 12 is driven by Aqua Glass's Bass Boost setting (a 120 Hz shelf).
    pub const BASS_BAND: usize = 11;
    pub const RATE: f64 = 48_000.0;

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Kind {
        Peak,
        LowShelf,
        HighShelf,
        LowPass,
        HighPass,
        BandPass,
        Notch,
        AllPass,
    }

    impl Kind {
        pub const ALL: [Kind; 8] = [Kind::Peak, Kind::LowShelf, Kind::HighShelf, Kind::LowPass, Kind::HighPass, Kind::BandPass, Kind::Notch, Kind::AllPass];
        pub fn key(self) -> &'static str {
            match self {
                Kind::Peak => "peak",
                Kind::LowShelf => "low_shelf",
                Kind::HighShelf => "high_shelf",
                Kind::LowPass => "low_pass",
                Kind::HighPass => "high_pass",
                Kind::BandPass => "band_pass",
                Kind::Notch => "notch",
                Kind::AllPass => "all_pass",
            }
        }
        pub fn label(self) -> &'static str {
            match self {
                Kind::Peak => "Bell",
                Kind::LowShelf => "Low shelf",
                Kind::HighShelf => "High shelf",
                Kind::LowPass => "Low-pass",
                Kind::HighPass => "High-pass",
                Kind::BandPass => "Band-pass",
                Kind::Notch => "Notch",
                Kind::AllPass => "All-pass",
            }
        }
        pub fn from_key(s: &str) -> Kind {
            Kind::ALL.into_iter().find(|k| k.key() == s).unwrap_or(Kind::Peak)
        }
        /// Whether gain changes this filter (Tidepool's `uses_gain`).
        pub fn uses_gain(self) -> bool {
            matches!(self, Kind::Peak | Kind::LowShelf | Kind::HighShelf)
        }
    }

    #[derive(Clone, Copy, Debug, PartialEq)]
    pub struct Band {
        pub enabled: bool,
        pub kind: Kind,
        pub freq: f32,
        pub gain_db: f32,
        pub q: f32,
    }

    impl Default for Band {
        /// Tidepool's `EqBand::default()`.
        fn default() -> Self {
            Band { enabled: false, kind: Kind::Peak, freq: 1000.0, gain_db: 0.0, q: 0.707 }
        }
    }

    impl Band {
        pub fn from_json(v: &Value) -> Band {
            let d = Band::default();
            Band {
                enabled: v["enabled"].as_bool().unwrap_or(false),
                kind: Kind::from_key(v["kind"].as_str().unwrap_or("peak")),
                freq: v["freq"].as_f64().map(|x| x as f32).unwrap_or(d.freq),
                gain_db: v["gain_db"].as_f64().map(|x| x as f32).unwrap_or(d.gain_db),
                q: v["q"].as_f64().map(|x| x as f32).unwrap_or(d.q),
            }
        }
        /// Tidepool's limits (`sanitize_band`).
        pub fn clamped(self) -> Band {
            let fin = |v: f32, d: f32| if v.is_finite() { v } else { d };
            Band { enabled: self.enabled, kind: self.kind, freq: fin(self.freq, 1000.0).clamp(10.0, 24_000.0), gain_db: fin(self.gain_db, 0.0).clamp(-24.0, 24.0), q: fin(self.q, 0.707).clamp(0.1, 30.0) }
        }
        pub fn to_json(self) -> Value {
            let b = self.clamped();
            json!({"enabled": b.enabled, "kind": b.kind.key(), "freq": b.freq, "gain_db": b.gain_db, "q": b.q})
        }
        /// This band's gain in dB at `f` Hz (0 when off).
        pub fn response_db(&self, f: f64) -> f64 {
            if !self.enabled {
                return 0.0;
            }
            let c = coeffs(self.kind, RATE, self.freq as f64, self.q as f64, self.gain_db as f64);
            magnitude_db(&c, RATE, f)
        }
    }

    /// (b0, b1, b2, a1, a2), normalised — Tidepool's `BiquadCoeffs::new`.
    pub fn coeffs(kind: Kind, rate: f64, freq: f64, q: f64, gain_db: f64) -> [f64; 5] {
        use std::f64::consts::PI;
        let freq = freq.clamp(10.0, rate * 0.49);
        let q = q.clamp(0.05, 40.0);
        let a = 10f64.powf(gain_db / 40.0);
        let w0 = 2.0 * PI * freq / rate;
        let (s, c) = w0.sin_cos();
        let al = s / (2.0 * q);
        let (b0, b1, b2, a0, a1, a2) = match kind {
            Kind::Peak => (1.0 + al * a, -2.0 * c, 1.0 - al * a, 1.0 + al / a, -2.0 * c, 1.0 - al / a),
            Kind::LowShelf => {
                let sq = 2.0 * a.sqrt() * al;
                (a * ((a + 1.0) - (a - 1.0) * c + sq), 2.0 * a * ((a - 1.0) - (a + 1.0) * c), a * ((a + 1.0) - (a - 1.0) * c - sq), (a + 1.0) + (a - 1.0) * c + sq, -2.0 * ((a - 1.0) + (a + 1.0) * c), (a + 1.0) + (a - 1.0) * c - sq)
            }
            Kind::HighShelf => {
                let sq = 2.0 * a.sqrt() * al;
                (a * ((a + 1.0) + (a - 1.0) * c + sq), -2.0 * a * ((a - 1.0) + (a + 1.0) * c), a * ((a + 1.0) + (a - 1.0) * c - sq), (a + 1.0) - (a - 1.0) * c + sq, 2.0 * ((a - 1.0) - (a + 1.0) * c), (a + 1.0) - (a - 1.0) * c - sq)
            }
            Kind::LowPass => ((1.0 - c) / 2.0, 1.0 - c, (1.0 - c) / 2.0, 1.0 + al, -2.0 * c, 1.0 - al),
            Kind::HighPass => ((1.0 + c) / 2.0, -(1.0 + c), (1.0 + c) / 2.0, 1.0 + al, -2.0 * c, 1.0 - al),
            Kind::BandPass => (al, 0.0, -al, 1.0 + al, -2.0 * c, 1.0 - al),
            Kind::Notch => (1.0, -2.0 * c, 1.0, 1.0 + al, -2.0 * c, 1.0 - al),
            Kind::AllPass => (1.0 - al, -2.0 * c, 1.0 + al, 1.0 + al, -2.0 * c, 1.0 - al),
        };
        [b0 / a0, b1 / a0, b2 / a0, a1 / a0, a2 / a0]
    }

    pub fn magnitude_db(c: &[f64; 5], rate: f64, f: f64) -> f64 {
        let w = 2.0 * std::f64::consts::PI * f / rate;
        let (s1, c1) = w.sin_cos();
        let (s2, c2) = (2.0 * w).sin_cos();
        let (nr, ni) = (c[0] + c[1] * c1 + c[2] * c2, -(c[1] * s1 + c[2] * s2));
        let (dr, di) = (1.0 + c[3] * c1 + c[4] * c2, -(c[3] * s1 + c[4] * s2));
        10.0 * ((nr * nr + ni * ni) / (dr * dr + di * di).max(1e-30)).max(1e-30).log10()
    }

    /// Tidepool's graphic EQ: one-octave bells (Q 1.41) at these centres.
    pub const GRAPHIC: [f64; 10] = [31.5, 63.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0];
    pub fn graphic_db(gains: &[f32; 10], f: f64) -> f64 {
        GRAPHIC.iter().zip(gains).filter(|(_, g)| g.abs() >= 0.05).map(|(fc, g)| magnitude_db(&coeffs(Kind::Peak, RATE, *fc, 1.41, (*g as f64).clamp(-12.0, 12.0)), RATE, f)).sum()
    }
}

// ---------------------------------------------------------------------------
// The Aqua Glass channel in the user's mix

/// One effect in the channel's chain (for the on/off list).
#[derive(Clone, Debug, PartialEq)]
pub struct EffectInfo {
    pub id: u64,
    pub kind: String,
    pub enabled: bool,
    pub name: Option<String>,
}

/// Aqua Glass's channel as found in the engine's state.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Channel {
    /// Tidepool gave Aqua Glass this channel (access "its own channel").
    pub assigned: bool,
    /// "strip" or "bus".
    pub kind: String,
    pub id: Option<u64>,
    pub name: String,
    pub cable: Option<u64>,
    pub cable_attached: bool,
    pub cable_error: Option<String>,
    /// Windows endpoint id of the cable's playback side (where apps play into).
    pub playback_endpoint: Option<String>,
    /// That endpoint's Windows name, e.g. "Speakers (Aqua Glass)".
    pub playback_name: Option<String>,
    pub cables_unavailable: Option<String>,
    /// The channel hears our cable.
    pub hears_cable: bool,
    /// The channel captures an app (Tidepool's process loopback), e.g. "aqua-glass".
    pub app_process: Option<String>,
    pub routed_to: Vec<String>,
    pub fader_db: f32,
    pub mute: bool,
    pub graphic_eq: Option<u64>,
    pub graphic_gains: [f32; 10],
    pub graphic_on: bool,
    /// The chain's first parametric EQ (what `set_eq_band` edits).
    pub peq: Option<u64>,
    pub peq_on: bool,
    pub bands: Vec<peq::Band>,
    pub effects: Vec<EffectInfo>,
    /// First bus that plays to a device (where a new strip is routed).
    pub main_bus: Option<(u64, String)>,
}

impl Channel {
    /// A channel exists that Aqua Glass can use.
    pub fn ready(&self) -> bool {
        self.id.is_some() && (self.assigned || ((self.hears_cable || self.app_process.is_some()) && (self.kind == "bus" || !self.routed_to.is_empty())))
    }
    pub fn target(&self) -> Option<Value> {
        self.id.map(|id| json!({"kind": self.kind, "id": id}))
    }
    pub fn is_strip(&self) -> bool {
        self.kind == "strip"
    }
    /// The full parametric band list (12), with defaults for missing bands.
    pub fn band(&self, i: usize) -> peq::Band {
        self.bands.get(i).copied().unwrap_or_default()
    }
    /// Combined response of the channel's EQs (graphic + parametric) at `f`.
    pub fn response_db(&self, f: f64) -> f64 {
        let mut db = 0.0;
        if self.graphic_on {
            db += peq::graphic_db(&self.graphic_gains, f);
        }
        if self.peq_on {
            db += self.bands.iter().map(|b| b.response_db(f)).sum::<f64>();
        }
        db
    }
}

fn arr(v: &Value) -> impl Iterator<Item = &Value> {
    v.as_array().into_iter().flatten()
}

pub fn find_channel(s: &Snapshot) -> Channel {
    let mut ch = Channel::default();
    let cfg = &s.config;
    ch.cables_unavailable = s.status["cables_unavailable"].as_str().map(str::to_string);
    let buses: Vec<&Value> = arr(&cfg["buses"]).collect();
    ch.main_bus = buses.iter().find(|b| b["output"]["type"] == "device").and_then(|b| Some((b["id"].as_u64()?, b["name"].as_str().unwrap_or("").to_string())));
    // which channel: the one Tidepool assigned, else our strip by name
    let chan: Option<(&str, &Value)> = match access(s) {
        Access::Channels(targets) => {
            ch.assigned = true;
            targets.iter().find_map(|(kind, id)| {
                let list = if kind == "bus" { "buses" } else { "strips" };
                arr(&cfg[list]).find(|c| c["id"].as_u64() == Some(*id)).map(|c| (if kind == "bus" { "bus" } else { "strip" }, c))
            })
        }
        Access::Full | Access::Unknown => arr(&cfg["strips"]).find(|st| st["name"].as_str() == Some(CHANNEL_NAME)).map(|c| ("strip", c)),
        _ => None,
    };
    // our cable: the one the channel hears, else the one named after us
    let src = chan.map(|(_, c)| &c["source"]);
    ch.cable = src.filter(|s| s["type"] == "cable").and_then(|s| s["cable"].as_u64()).or_else(|| arr(&cfg["virtual_devices"]["cables"]).find(|c| c["name"].as_str() == Some(CHANNEL_NAME)).and_then(|c| c["id"].as_u64()));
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
    let Some((kind, c)) = chan else { return ch };
    ch.kind = kind.to_string();
    ch.id = c["id"].as_u64();
    ch.name = c["name"].as_str().unwrap_or("").to_string();
    ch.hears_cable = c["source"]["type"] == "cable" && ch.cable.is_some() && c["source"]["cable"].as_u64() == ch.cable;
    ch.app_process = (c["source"]["type"] == "app").then(|| c["source"]["process"].as_str().unwrap_or("").to_string());
    ch.fader_db = c["fader_db"].as_f64().unwrap_or(0.0) as f32;
    ch.mute = c["mute"].as_bool().unwrap_or(false);
    for r in arr(&c["routes"]) {
        let bid = r["bus"].as_u64();
        ch.routed_to.push(buses.iter().find(|b| b["id"].as_u64() == bid).and_then(|b| b["name"].as_str()).unwrap_or("?").to_string());
    }
    for e in arr(&c["effects"]) {
        let (Some(id), Some(t)) = (e["id"].as_u64(), e["type"].as_str()) else { continue };
        let enabled = e["enabled"].as_bool().unwrap_or(true);
        if t == "graphic_eq" && ch.graphic_eq.is_none() {
            ch.graphic_eq = Some(id);
            ch.graphic_on = enabled;
            if let Some(g) = e["gains_db"].as_array() {
                for (i, v) in g.iter().take(10).enumerate() {
                    ch.graphic_gains[i] = v.as_f64().unwrap_or(0.0) as f32;
                }
            }
        }
        if t == "eq" && ch.peq.is_none() {
            ch.peq = Some(id);
            ch.peq_on = enabled;
            ch.bands = arr(&e["bands"]).take(peq::MAX_BANDS).map(peq::Band::from_json).collect();
        }
        ch.effects.push(EffectInfo { id, kind: t.to_string(), enabled, name: e["name"].as_str().map(str::to_string) });
    }
    ch
}

/// The next command that moves the mix towards a complete Aqua Glass channel,
/// or `None` when it's complete (or can't be completed). Only with full control
/// (an app limited to its own channel may not add cables or strips). One step at
/// a time: each needs the engine's answer (new ids) before the next.
pub fn next_setup_step(ch: &Channel) -> Option<Value> {
    if ch.assigned {
        return None;
    }
    if ch.cable.is_none() {
        if ch.cables_unavailable.is_some() {
            return None;
        }
        return Some(json!({"cmd": "add_cable", "name": CHANNEL_NAME}));
    }
    let cable = ch.cable?;
    let source = json!({"type": "cable", "cable": cable});
    match ch.id {
        None => return Some(json!({"cmd": "add_strip", "name": CHANNEL_NAME, "source": source})),
        Some(id) if !ch.hears_cable && ch.app_process.is_none() => return Some(json!({"cmd": "set_strip_source", "strip": id, "source": source})),
        _ => {}
    }
    if ch.routed_to.is_empty() {
        let (bus, _) = ch.main_bus.clone()?;
        return Some(json!({"cmd": "set_route", "strip": ch.id?, "bus": bus, "on": true, "level_db": 0.0}));
    }
    None
}

/// Aqua Glass's EQ page settings as Tidepool settings on the channel. `None`
/// for the EQ / bass means "flat" (feature off).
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

fn put(sent: &mut std::collections::HashMap<String, f32>, key: String, value: f32, cmd: Value, out: &mut Vec<Value>) {
    if sent.get(&key).is_none_or(|v| (v - value).abs() > 1e-3) {
        sent.insert(key, value);
        out.push(cmd);
    }
}

/// Commands that make the channel apply the EQ page's settings, skipping values
/// already sent (`sent` remembers them; clear it on reconnect).
///
/// Mapping: the 10 bands (31 Hz…16 kHz, one octave) → Tidepool's graphic EQ
/// `g1`…`g10` (31.5 Hz…16 kHz, one-octave bells, the same shape); bass boost →
/// parametric band 12 as a 120 Hz low shelf (Q 0.71, Aqua Glass's shape), so the
/// other 11 bands stay free for the parametric editor; pre-amp → strip gain;
/// balance → strip pan (inputs only — outputs have neither).
pub fn dsp_commands(ch: &Channel, want: &ChannelDsp, sent: &mut std::collections::HashMap<String, f32>) -> Vec<Value> {
    let Some(target) = ch.target() else { return vec![] };
    let id = ch.id.unwrap();
    let mut out = Vec::new();
    if ch.is_strip() {
        put(sent, "gain".into(), want.preamp_db, json!({"cmd": "set_gain", "strip": id, "db": want.preamp_db}), &mut out);
        put(sent, "pan".into(), want.balance, json!({"cmd": "set_pan", "strip": id, "pan": want.balance}), &mut out);
    }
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
            for (i, v) in want.eq.unwrap_or([0.0; 10]).iter().enumerate() {
                let p = format!("g{}", i + 1);
                put(sent, format!("{e}:{p}"), *v, json!({"cmd": "set_effect_param", "target": target, "effect": e, "param": p, "value": v}), &mut out);
            }
        }
    }
    // bass boost: parametric band 12 (set_eq_band adds the EQ if there's none)
    let on = want.bass_db.is_some();
    let db = want.bass_db.unwrap_or(0.0);
    let band = peq::Band { enabled: on, kind: peq::Kind::LowShelf, freq: 120.0, gain_db: db, q: 0.71 };
    // off: send the disabled band only if the channel has an EQ to switch it in
    // (never add an effect just to say "nothing")
    if on || ch.peq.is_some() {
        // the key encodes on/off too, so switching off is sent even at 0 dB
        put(sent, "bass".into(), if on { db } else { -1000.0 }, eq_band_command(&target, peq::BASS_BAND, band), &mut out);
    }
    if on && ch.peq.is_some() && !ch.peq_on {
        put(sent, "peq:on".into(), 1.0, json!({"cmd": "set_eq_enabled", "target": target, "on": true}), &mut out);
    }
    out
}

/// One parametric band (Tidepool: the chain's first EQ, added if missing).
pub fn eq_band_command(target: &Value, index: usize, band: peq::Band) -> Value {
    json!({"cmd": "set_eq_band", "target": target, "index": index.min(peq::MAX_BANDS - 1), "band": band.to_json()})
}

/// Spotify Soloist's audio session (it plays by itself, so Tidepool moves it
/// onto the Aqua Glass cable): (pid, Windows device id it plays to).
pub fn soloist_session(s: &Snapshot) -> Option<(u32, String)> {
    arr(&s.sessions)
        .find(|x| x["process_name"].as_str().is_some_and(|n| n.to_ascii_lowercase().contains("soloist")))
        .and_then(|x| Some((x["pid"].as_u64()? as u32, x["device_id"].as_str().unwrap_or("").to_string())))
}

/// This program's name as Tidepool's app capture knows it (file name without ".exe").
pub fn own_process_name() -> String {
    std::env::current_exe().ok().and_then(|p| p.file_stem().map(|s| s.to_string_lossy().into_owned())).unwrap_or_else(|| "aqua-glass".into())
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

#[cfg(test)]
mod peq_tests {
    use super::peq::*;

    fn b(kind: Kind, freq: f32, gain: f32, q: f32) -> Band {
        Band { enabled: true, kind, freq, gain_db: gain, q }
    }

    /// The curve matches textbook values, so the graph shows what Tidepool applies.
    #[test]
    fn response_at_known_points() {
        assert!((b(Kind::Peak, 1000.0, 6.0, 1.0).response_db(1000.0) - 6.0).abs() < 1e-6);
        assert!((b(Kind::LowPass, 1000.0, 0.0, std::f32::consts::FRAC_1_SQRT_2).response_db(1000.0) + 3.01).abs() < 0.05, "Butterworth corner −3 dB");
        assert!(b(Kind::HighPass, 1000.0, 0.0, 0.707).response_db(100.0) < -35.0);
        assert!(b(Kind::Notch, 3000.0, 0.0, 8.0).response_db(3000.0) < -60.0);
        assert!(b(Kind::AllPass, 500.0, 0.0, 1.0).response_db(2000.0).abs() < 1e-6, "all-pass is flat");
        assert!((b(Kind::LowShelf, 120.0, 6.0, 0.71).response_db(20.0) - 6.0).abs() < 0.3);
        assert!((b(Kind::HighShelf, 8000.0, -6.0, 0.71).response_db(19000.0) + 6.0).abs() < 0.5);
        assert!(b(Kind::BandPass, 1000.0, 0.0, 1.0).response_db(1000.0).abs() < 1e-6, "band-pass: 0 dB at the centre");
        // gain is ignored by the types that don't use it (Tidepool's uses_gain)
        assert!(!Kind::Notch.uses_gain() && Kind::HighShelf.uses_gain());
        // an off band does nothing
        assert_eq!(Band { enabled: false, ..b(Kind::Peak, 1000.0, 12.0, 1.0) }.response_db(1000.0), 0.0);
    }

    #[test]
    fn bands_round_trip_tidepools_json_and_limits() {
        let x = b(Kind::HighShelf, 30000.0, 40.0, 0.0).to_json();
        assert_eq!(x["kind"], "high_shelf");
        assert_eq!((x["freq"].as_f64(), x["gain_db"].as_f64()), (Some(24000.0), Some(24.0)), "Tidepool's sanitize_band limits");
        assert!((x["q"].as_f64().unwrap() - 0.1).abs() < 1e-6);
        let back = Band::from_json(&x);
        assert_eq!(back.kind, Kind::HighShelf);
        for k in Kind::ALL {
            assert_eq!(Kind::from_key(k.key()), k);
        }
    }

    #[test]
    fn graphic_eq_bell_peaks_at_its_band() {
        let mut g = [0.0f32; 10];
        g[5] = 6.0;
        assert!((graphic_db(&g, 1000.0) - 6.0).abs() < 1e-6);
        assert!(graphic_db(&g, 100.0).abs() < 0.3);
    }
}
