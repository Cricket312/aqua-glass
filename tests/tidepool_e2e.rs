//! The Tidepool client against a fake engine that speaks Tidepool's documented
//! protocol (API.md, protocol 2) over TCP instead of the named pipe: hello,
//! get_state, commands applied to a small model and broadcast as `applied`.

use aqua_glass::tidepool::{self, ChannelDsp, Client};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Default)]
struct Engine {
    config: Value,
    status: Value,
    devices: Value,
    rev: u64,
    log: Vec<Value>,
    app_devices: Vec<(u64, Option<String>)>,
    /// Sent after hello (None: an engine from before per-app access).
    access: Option<Value>,
}

impl Engine {
    fn new(cables_available: bool) -> Engine {
        Engine {
            config: json!({"version": 1, "strips": [{"id": 1, "name": "Microphone", "source": {"type": "input", "device_id": null}, "routes": [{"bus": 2}], "effects": [], "fader_db": 0.0, "mute": false}],
                "buses": [{"id": 2, "name": "A1", "output": {"type": "device", "device_id": null}, "effects": []}, {"id": 3, "name": "Stream", "output": {"type": "none"}}],
                "virtual_devices": {"cables": []}, "next_id": 4}),
            status: if cables_available { json!({"running": true, "cables": []}) } else { json!({"running": true, "cables": [], "cables_unavailable": "usbip-win2 isn't installed"}) },
            devices: json!([{"id": "{spk}", "name": "Headphones", "flow": "render", "is_default": true, "channels": 2, "sample_rate": 48000}]),
            ..Default::default()
        }
    }
    fn id(&mut self) -> u64 {
        let n = self.config["next_id"].as_u64().unwrap();
        self.config["next_id"] = json!(n + 1);
        n
    }
    fn strip(&mut self, id: u64) -> &mut Value {
        self.config["strips"].as_array_mut().unwrap().iter_mut().find(|s| s["id"].as_u64() == Some(id)).unwrap()
    }
    /// Apply a command like Tidepool's reducer would (for the commands used here).
    fn apply(&mut self, c: &Value) -> Result<(), String> {
        self.log.push(c.clone());
        match c["cmd"].as_str().unwrap() {
            "add_cable" => {
                let id = self.id();
                self.config["virtual_devices"]["cables"].as_array_mut().unwrap().push(json!({"id": id, "name": c["name"], "model": "uac1", "enabled": true, "rate": 48000, "channels": 2}));
                // Windows creates the endpoints once the cable attaches
                self.status["cables"].as_array_mut().unwrap().push(json!({"id": id, "name": c["name"], "attached": true, "playback_endpoint": "{cable-spk}", "recording_endpoint": "{cable-mic}", "error": null}));
                self.devices.as_array_mut().unwrap().push(json!({"id": "{cable-spk}", "name": format!("Speakers ({})", c["name"].as_str().unwrap()), "flow": "render", "is_default": false, "channels": 2, "sample_rate": 48000, "cable": id}));
            }
            "add_strip" => {
                let id = self.id();
                // new strips get gate → EQ → compressor, all off
                let fx = json!([{"id": id * 10 + 1, "enabled": false, "type": "gate"}, {"id": id * 10 + 2, "enabled": false, "type": "eq", "bands": []}, {"id": id * 10 + 3, "enabled": false, "type": "compressor"}]);
                self.config["strips"].as_array_mut().unwrap().push(json!({"id": id, "name": c["name"], "source": c["source"], "routes": [], "effects": fx, "fader_db": 0.0, "mute": false, "gain_db": 0.0, "pan": 0.0}));
            }
            "set_strip_source" => *self.strip(c["strip"].as_u64().unwrap()).get_mut("source").unwrap() = c["source"].clone(),
            "set_route" => {
                let s = self.strip(c["strip"].as_u64().unwrap());
                s["routes"].as_array_mut().unwrap().push(json!({"bus": c["bus"], "level_db": c["level_db"]}));
            }
            "set_fader" => self.strip(c["strip"].as_u64().unwrap())["fader_db"] = c["db"].clone(),
            "set_mute" => self.strip(c["strip"].as_u64().unwrap())["mute"] = c["on"].clone(),
            "set_gain" => self.strip(c["strip"].as_u64().unwrap())["gain_db"] = c["db"].clone(),
            "set_pan" => self.strip(c["strip"].as_u64().unwrap())["pan"] = c["pan"].clone(),
            "add_effect" => {
                let sid = c["target"]["id"].as_u64().unwrap();
                let eid = self.id() + 100;
                let kind = c["effect_type"].as_str().unwrap().to_string();
                let s = self.strip(sid);
                let e = json!({"id": eid, "enabled": true, "type": kind});
                let fx = s["effects"].as_array_mut().unwrap();
                match c["index"].as_u64() {
                    Some(i) => fx.insert(i as usize, e),
                    None => fx.push(e),
                }
            }
            "set_eq_band" | "set_eq_enabled" => {
                // the chain's first EQ, added if missing (Tidepool's reducer)
                let sid = c["target"]["id"].as_u64().unwrap();
                let new_id = self.id() + 200;
                let s = self.strip(sid);
                let fx = s["effects"].as_array_mut().unwrap();
                if !fx.iter().any(|e| e["type"] == "eq") {
                    fx.push(json!({"id": new_id, "enabled": true, "type": "eq", "bands": []}));
                }
                let e = fx.iter_mut().find(|e| e["type"] == "eq").unwrap();
                if c["cmd"] == "set_eq_enabled" {
                    e["enabled"] = c["on"].clone();
                } else {
                    let i = c["index"].as_u64().unwrap() as usize;
                    if i >= 12 {
                        return Err("band index out of range".into());
                    }
                    let bands = e["bands"].as_array_mut().unwrap();
                    while bands.len() <= i {
                        bands.push(json!({"enabled": false, "kind": "peak", "freq": 1000.0, "gain_db": 0.0, "q": 0.707}));
                    }
                    bands[i] = c["band"].clone();
                }
            }
            "set_effect_enabled" | "set_effect_param" => {
                let sid = c["target"]["id"].as_u64().unwrap();
                let eid = c["effect"].as_u64().unwrap();
                let s = self.strip(sid);
                let e = s["effects"].as_array_mut().unwrap().iter_mut().find(|e| e["id"].as_u64() == Some(eid)).ok_or("unknown effect")?;
                if c["cmd"] == "set_effect_enabled" {
                    e["enabled"] = c["on"].clone();
                } else {
                    e[c["param"].as_str().unwrap()] = c["value"].clone();
                }
            }
            other => return Err(format!("unknown command {other}")),
        }
        Ok(())
    }
}

fn serve(eng: Arc<Mutex<Engine>>, s: TcpStream) {
    let mut w = s.try_clone().unwrap();
    let send = |w: &mut TcpStream, v: Value| {
        let _ = w.write_all(format!("{v}\n").as_bytes());
    };
    send(&mut w, json!({"ev": "hello", "server": "tidepool-engine", "protocol": 2, "version": "0.1.0"}));
    let access = eng.lock().unwrap().access.clone();
    if let Some(a) = &access {
        send(&mut w, json!({"ev": "access", "access": a}));
    }
    for line in BufReader::new(s).lines() {
        let Ok(line) = line else { break };
        let req: Value = serde_json::from_str(&line).unwrap();
        let mut e = eng.lock().unwrap();
        // limited apps: Tidepool refuses what they may not do
        if let (Some(a), "command") = (&e.access, req["op"].as_str().unwrap()) {
            let c = &req["command"];
            let own = a["targets"].as_array().map(|t| t.iter().filter_map(|t| t["id"].as_u64()).collect::<Vec<_>>()).unwrap_or_default();
            let tgt = c["target"]["id"].as_u64().or(c["strip"].as_u64());
            let allowed = a["level"] == "full" || (a["level"] == "channels" && tgt.is_some_and(|t| own.contains(&t)));
            if !allowed {
                send(&mut w, json!({"ev": "error", "message": "this app may only change its own channels"}));
                continue;
            }
        }
        match req["op"].as_str().unwrap() {
            "hello" => assert_eq!(req["client"], "aqua-glass"),
            "get_state" => {
                let st = json!({"ev": "state", "rev": e.rev, "config": e.config, "devices": e.devices, "status": e.status});
                send(&mut w, st);
            }
            "command" => match e.apply(&req["command"]) {
                Ok(()) => {
                    e.rev += 1;
                    let ev = json!({"ev": "applied", "rev": e.rev, "command": req["command"]});
                    send(&mut w, ev);
                }
                Err(m) => send(&mut w, json!({"ev": "error", "message": m})),
            },
            "set_app_device" => {
                e.app_devices.push((req["pid"].as_u64().unwrap(), req["device_id"].as_str().map(str::to_string)));
                send(&mut w, json!({"ev": "permission_request", "kind": "change_app_devices", "message": "Aqua Glass wants to move spotify-soloist"}));
            }
            _ => {}
        }
    }
}

fn start(cables_available: bool) -> (Arc<Mutex<Engine>>, Client) {
    start_with(Engine::new(cables_available))
}

fn start_with(engine: Engine) -> (Arc<Mutex<Engine>>, Client) {
    let eng = Arc::new(Mutex::new(engine));
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap();
    let e2 = eng.clone();
    std::thread::spawn(move || {
        for s in l.incoming().flatten() {
            let e = e2.clone();
            std::thread::spawn(move || serve(e, s));
        }
    });
    let connect: tidepool::Connector = Arc::new(move || {
        let s = TcpStream::connect(addr)?;
        Ok((Box::new(s.try_clone()?) as Box<dyn std::io::Read + Send>, Box::new(s) as Box<dyn Write + Send>))
    });
    (eng, Client::start(connect, Arc::new(|| {}), Duration::from_millis(200)))
}

fn wait<T>(what: &str, mut f: impl FnMut() -> Option<T>) -> T {
    let t = Instant::now();
    loop {
        if let Some(v) = f() {
            return v;
        }
        assert!(t.elapsed() < Duration::from_secs(5), "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Drive the setup like the app does: one step per new state.
fn set_up(c: &Client) -> tidepool::Channel {
    let mut last_gen = 0;
    for _ in 0..20 {
        let snap = wait("state", || {
            let s = c.snapshot();
            (s.connected && s.gen != last_gen && !s.config.is_null()).then_some(s)
        });
        last_gen = snap.gen;
        let ch = tidepool::find_channel(&snap);
        match tidepool::next_setup_step(&ch) {
            Some(cmd) => c.command(cmd),
            None => return ch,
        }
    }
    panic!("setup didn't finish");
}

#[test]
fn creates_the_aqua_glass_channel_and_finds_its_device() {
    let (eng, c) = start(true);
    let ch = set_up(&c);
    assert!(ch.ready(), "{ch:?}");
    assert_eq!(ch.playback_name.as_deref(), Some("Speakers (Aqua Glass)"), "Aqua Glass plays into this device");
    assert_eq!(ch.playback_endpoint.as_deref(), Some("{cable-spk}"));
    assert_eq!(ch.routed_to, ["A1"], "routed to the first bus that plays to a device");
    let cmds: Vec<String> = eng.lock().unwrap().log.iter().map(|c| c["cmd"].as_str().unwrap().to_string()).collect();
    assert_eq!(cmds, ["add_cable", "add_strip", "set_route"]);
    // running setup again changes nothing: existing cable / strip are reused by name
    assert!(tidepool::next_setup_step(&tidepool::find_channel(&c.snapshot())).is_none());
    // the user's other strips are untouched
    assert_eq!(eng.lock().unwrap().config["strips"][0]["name"], "Microphone");
}

#[test]
fn eq_bass_preamp_balance_are_applied_to_the_channel_strip() {
    let (eng, c) = start(true);
    let mut ch = set_up(&c);
    let want = ChannelDsp { eq: Some([5.0, 4.0, 3.0, 1.5, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]), bass_db: Some(6.0), preamp_db: -4.0, balance: 0.25 };
    let mut sent = std::collections::HashMap::new();
    // first pass: values + adds the graphic EQ (the strip's own EQ takes the bass shelf)
    for _ in 0..10 {
        let cmds = tidepool::dsp_commands(&ch, &want, &mut sent);
        if cmds.is_empty() {
            break;
        }
        let gen = c.gen();
        for cmd in cmds {
            c.command(cmd);
        }
        let snap = wait("refresh", || {
            let s = c.snapshot();
            (s.gen != gen).then_some(s)
        });
        std::thread::sleep(Duration::from_millis(300)); // let the coalesced get_state arrive
        ch = tidepool::find_channel(&c.snapshot());
        let _ = snap;
    }
    let e = eng.lock().unwrap();
    let strip = e.config["strips"].as_array().unwrap().iter().find(|s| s["name"] == "Aqua Glass").unwrap().clone();
    drop(e);
    assert_eq!(strip["gain_db"], json!(-4.0));
    assert_eq!(strip["pan"], json!(0.25));
    let fx = strip["effects"].as_array().unwrap();
    let geq = fx.iter().find(|e| e["type"] == "graphic_eq").expect("graphic EQ added");
    assert_eq!(fx[0]["type"], "graphic_eq", "inserted first, before the strip's own effects");
    assert_eq!(geq["enabled"], json!(true));
    assert_eq!((geq["g1"].as_f64(), geq["g2"].as_f64(), geq["g4"].as_f64()), (Some(5.0), Some(4.0), Some(1.5)));
    let eq = fx.iter().find(|e| e["type"] == "eq").unwrap();
    let b12 = &eq["bands"][11];
    assert_eq!((b12["kind"].as_str(), b12["freq"].as_f64(), b12["gain_db"].as_f64(), b12["enabled"].as_bool()), (Some("low_shelf"), Some(120.0), Some(6.0), Some(true)), "bass boost: 120 Hz low shelf on band 12");
    assert!(eq["bands"].as_array().unwrap()[..11].iter().all(|b| b["enabled"] == json!(false)), "bands 1-11 left free for the parametric editor");
    // nothing more to send once everything matches
    assert!(tidepool::dsp_commands(&ch, &want, &mut sent).is_empty());
    // turning it off flattens the channel again
    let flat = tidepool::dsp_commands(&ch, &ChannelDsp::flat(), &mut sent);
    assert!(flat.iter().any(|c| c["cmd"] == "set_effect_enabled" && c["on"] == json!(false)));
    assert!(flat.iter().any(|c| c["cmd"] == "set_gain" && c["db"] == json!(0.0)));
}

#[test]
fn without_usbip_no_cable_is_attempted_and_the_reason_is_known() {
    let (eng, c) = start(false);
    let snap = wait("state", || {
        let s = c.snapshot();
        (s.connected && !s.config.is_null()).then_some(s)
    });
    let ch = tidepool::find_channel(&snap);
    assert_eq!(ch.cables_unavailable.as_deref(), Some("usbip-win2 isn't installed"));
    assert!(tidepool::next_setup_step(&ch).is_none());
    assert!(eng.lock().unwrap().log.is_empty());
}

#[test]
fn app_device_request_surfaces_the_permission_prompt() {
    let (eng, c) = start(true);
    let ch = set_up(&c);
    c.send(json!({"op": "set_app_device", "pid": 4242, "flow": "render", "device_id": ch.playback_endpoint}));
    let msg = wait("permission", || c.snapshot().permission);
    assert!(msg.contains("spotify-soloist"));
    assert_eq!(eng.lock().unwrap().app_devices, [(4242, Some("{cable-spk}".to_string()))]);
}

#[test]
fn reconnects_when_the_engine_comes_back_and_reports_why_while_offline() {
    // no engine at all: the client keeps a reason and retries
    let connect: tidepool::Connector = Arc::new(|| Err(std::io::Error::new(std::io::ErrorKind::NotFound, "nope")));
    let c = Client::start(connect, Arc::new(|| {}), Duration::from_millis(50));
    let why = wait("offline reason", || c.snapshot().offline_reason.filter(|r| r != "connecting…"));
    assert!(!c.snapshot().connected);
    assert!(!why.is_empty());
}

/// "Its own channel": Tidepool assigns the channel (an input that captures the
/// app); Aqua Glass never tries to add cables or strips, and drives the full
/// parametric EQ of that channel.
#[test]
fn own_channel_access_uses_the_assigned_input_and_edits_its_parametric_eq() {
    let mut eng = Engine::new(true);
    eng.config["strips"].as_array_mut().unwrap().push(json!({"id": 9, "name": "Music", "source": {"type": "app", "process": "aqua-glass"}, "routes": [{"bus": 2}], "fader_db": -3.0, "mute": false,
        "effects": [{"id": 91, "enabled": true, "type": "eq", "bands": [{"enabled": true, "kind": "low_shelf", "freq": 100.0, "gain_db": 0.0, "q": 0.707}]}, {"id": 92, "enabled": false, "type": "compressor"}]}));
    eng.access = Some(json!({"level": "channels", "targets": [{"kind": "strip", "id": 9}]}));
    let (eng, c) = start_with(eng);
    let snap = wait("state with access", || {
        let s = c.snapshot();
        (s.connected && !s.config.is_null()).then_some(s)
    });
    assert_eq!(tidepool::access(&snap), tidepool::Access::Channels(vec![("strip".into(), 9)]));
    let ch = tidepool::find_channel(&snap);
    assert!(ch.ready() && ch.assigned, "{ch:?}");
    assert_eq!((ch.name.as_str(), ch.app_process.as_deref(), ch.fader_db), ("Music", Some("aqua-glass"), -3.0));
    assert_eq!(ch.effects.len(), 2);
    assert_eq!(ch.band(0).kind, tidepool::peq::Kind::LowShelf);
    assert!(tidepool::next_setup_step(&ch).is_none(), "no setup with limited access");
    // a full band edit: notch at 3 kHz, Q 8
    let notch = tidepool::peq::Band { enabled: true, kind: tidepool::peq::Kind::Notch, freq: 3000.0, gain_db: 0.0, q: 8.0 };
    c.command(tidepool::eq_band_command(&ch.target().unwrap(), 2, notch));
    let snap = wait("band applied", || {
        let s = c.snapshot();
        let ch = tidepool::find_channel(&s);
        (ch.band(2) == notch).then_some(s)
    });
    let ch = tidepool::find_channel(&snap);
    assert!(ch.response_db(3000.0) < -30.0, "the curve shows the notch: {}", ch.response_db(3000.0));
    assert!(ch.response_db(500.0).abs() < 0.2);
    // something outside its channel is refused by Tidepool and reported
    c.command(json!({"cmd": "set_fader", "strip": 1, "db": -10.0}));
    let err = wait("refusal", || c.snapshot().last_error);
    assert!(err.contains("own channels"));
    assert_eq!(eng.lock().unwrap().config["strips"][0]["fader_db"], json!(0.0));
}

#[test]
fn waiting_for_the_users_answer_is_reported() {
    let mut eng = Engine::new(true);
    eng.access = Some(Value::Null);
    let (_eng, c) = start_with(eng);
    wait("waiting", || (tidepool::access(&c.snapshot()) == tidepool::Access::Waiting).then_some(()));
}
