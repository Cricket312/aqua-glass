//! Tidepool integration in the app: drives the setup, keeps Aqua Glass playing
//! into its cable, moves Spotify Soloist there, mirrors the EQ into the channel,
//! and the Settings › Audio › Tidepool section. Protocol details: `crate::tidepool`.

use super::widgets;
use super::AquaApp;
use crate::tidepool::{self, ChannelDsp, Client};
use eframe::egui::{self, RichText, Ui};
use serde_json::json;
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// Runtime state (nothing here is saved).
#[derive(Default)]
pub struct TidepoolState {
    pub client: Option<Client>,
    /// Snapshot generation last acted on.
    seen_gen: u64,
    was_connected: bool,
    /// The user asked to set the channel up; steps run until it's complete.
    pub setting_up: bool,
    /// Parameters already sent to the channel strip (cleared on reconnect).
    sent: HashMap<String, f32>,
    /// Soloist pid already moved onto the cable.
    moved_soloist: Option<u32>,
    last_sessions_ask: Option<Instant>,
    pub snap: Option<tidepool::Snapshot>,
    pub channel: tidepool::Channel,
    /// Parametric bands being edited here (shown instead of the engine's copy
    /// until the engine has caught up), and when they were last sent.
    edit: Option<(Vec<tidepool::peq::Band>, Instant)>,
    last_band_send: Option<Instant>,
    pending_band: Option<usize>,
    /// Last band sent per index (identical edits aren't sent twice).
    sent_bands: HashMap<usize, tidepool::peq::Band>,
}

impl AquaApp {
    /// Tidepool's channel currently processes the EQ (so Aqua Glass's own DSP
    /// stays flat — never both).
    pub fn tidepool_dsp_active(&self) -> bool {
        self.cfg.active("tidepool") && self.cfg.tidepool.process_dsp && self.tp.was_connected && self.tp.channel.ready()
    }

    /// Per frame; cheap when nothing changed (one generation compare).
    pub fn tidepool_tick(&mut self, ctx: &egui::Context) {
        let on = self.cfg.active("tidepool");
        if !on {
            if self.tp.client.is_some() {
                self.tp = TidepoolState::default();
                self.restore_output_device();
                self.applied = None; // local DSP takes over again
            }
            return;
        }
        if self.tp.client.is_none() {
            let c = ctx.clone();
            self.tp.client = Some(Client::start_default(std::sync::Arc::new(move || c.request_repaint())));
        }
        let client = self.tp.client.as_ref().unwrap();
        let gen = client.gen();
        if gen == self.tp.seen_gen {
            self.tidepool_push_dsp();
            return;
        }
        self.tp.seen_gen = gen;
        let snap = client.snapshot();
        let ch = tidepool::find_channel(&snap);
        if snap.connected != self.tp.was_connected {
            self.tp.was_connected = snap.connected;
            self.tp.sent.clear();
            self.tp.sent_bands.clear();
            self.tp.moved_soloist = None;
            self.applied = None; // re-decide local vs Tidepool DSP
            if snap.connected {
                log::info!("tidepool: connected (engine {})", snap.version);
            }
        }
        if self.tp.channel.ready() != ch.ready() {
            self.applied = None;
        }
        self.tp.channel = ch.clone();
        self.tp.snap = Some(snap.clone());
        if !snap.connected || snap.config.is_null() {
            return;
        }
        // setup: one step per state update (each needs the engine's new ids)
        if self.tp.setting_up && !tidepool::access(&snap).may_set_up() {
            self.tp.setting_up = false;
        }
        if self.tp.setting_up {
            match tidepool::next_setup_step(&ch) {
                Some(cmd) => {
                    log::info!("tidepool: setup {}", cmd["cmd"]);
                    self.tp.client.as_ref().unwrap().command(cmd);
                }
                None => {
                    self.tp.setting_up = false;
                    if ch.ready() {
                        self.cfg.tidepool.route_audio = true;
                        self.mark_dirty();
                        self.toast("Tidepool: the Aqua Glass channel is ready — Aqua Glass now plays through it.", false);
                    } else if let Some(why) = &ch.cables_unavailable {
                        self.toast(format!("Tidepool can't create virtual cables: {why}"), true);
                    }
                }
            }
        }
        // play into the channel's cable (when it hears one; an app-capture channel
        // hears Aqua Glass wherever it plays)
        if self.cfg.tidepool.route_audio && ch.ready() && ch.hears_cable {
            if let Some(name) = ch.playback_name.clone().filter(|_| ch.cable_attached) {
                if self.cfg.audio.device != name {
                    if !self.cfg.audio.device.contains(tidepool::CHANNEL_NAME) {
                        self.cfg.tidepool.previous_device = self.cfg.audio.device.clone();
                    }
                    self.cfg.audio.device = name.clone();
                    self.mark_dirty();
                } else if *self.out.s.device_name.lock().unwrap() != name {
                    // the cable (re)appeared after Tidepool started: reopen on it
                    self.out.open_device(&name);
                }
            }
            // Spotify Soloist plays by itself: ask Tidepool to move it too (an app
            // limited to its own channel may not; then the user does it in Tidepool)
            if tidepool::access(&snap).may_set_up() {
                self.tidepool_move_soloist(&snap, &ch);
            }
        }
        self.tidepool_push_dsp();
    }

    fn tidepool_move_soloist(&mut self, snap: &tidepool::Snapshot, ch: &tidepool::Channel) {
        let soloist = self.cfg.services.spotify_enabled && self.cfg.services.spotify_backend == crate::config::SpotifyBackend::Soloist;
        let (Some(c), Some(ep)) = (self.tp.client.as_ref(), ch.playback_endpoint.clone()) else { return };
        if !soloist {
            return;
        }
        match tidepool::soloist_session(snap) {
            Some((pid, dev)) if dev != ep && self.tp.moved_soloist != Some(pid) => {
                log::info!("tidepool: moving Spotify Soloist (pid {pid}) to the Aqua Glass cable");
                c.send(json!({"op": "set_app_device", "pid": pid, "flow": "render", "device_id": ep}));
                self.tp.moved_soloist = Some(pid);
            }
            Some(_) => {}
            None => {
                // Soloist has no audio session until it plays: look again now and then
                if self.tp.last_sessions_ask.is_none_or(|t| t.elapsed() > Duration::from_secs(10)) {
                    self.tp.last_sessions_ask = Some(Instant::now());
                    c.send(json!({"op": "list_sessions"}));
                }
            }
        }
    }

    /// Mirror the EQ / bass / pre-amp / balance into the channel (or flatten it).
    fn tidepool_push_dsp(&mut self) {
        let Some(c) = self.tp.client.as_ref() else { return };
        if !self.tp.was_connected || !self.tp.channel.ready() {
            return;
        }
        let a = &self.cfg.audio;
        let want = if self.cfg.tidepool.process_dsp {
            ChannelDsp {
                eq: self.cfg.active("eq").then_some(a.eq_gains_db),
                bass_db: self.cfg.active("bass_boost").then_some(a.bass_db),
                preamp_db: a.preamp_db,
                balance: a.balance,
            }
        } else if self.tp.sent.is_empty() {
            return; // never touched the channel's effects: leave them as the user set them
        } else {
            ChannelDsp::flat()
        };
        for cmd in tidepool::dsp_commands(&self.tp.channel, &want, &mut self.tp.sent) {
            c.command(cmd);
        }
    }

    fn restore_output_device(&mut self) {
        if self.cfg.audio.device.contains(tidepool::CHANNEL_NAME) {
            self.cfg.audio.device = std::mem::take(&mut self.cfg.tidepool.previous_device);
            self.mark_dirty();
        }
    }

    /// "Stop playing through Tidepool": own output back, Soloist back to the default.
    fn tidepool_stop_routing(&mut self) {
        self.cfg.tidepool.route_audio = false;
        self.restore_output_device();
        if let (Some(c), Some(pid)) = (self.tp.client.as_ref(), self.tp.moved_soloist.take()) {
            c.send(json!({"op": "set_app_device", "pid": pid, "flow": "render", "device_id": null}));
        }
        self.mark_dirty();
    }
}

/// Settings › Audio › Tidepool.
pub fn settings(app: &mut AquaApp, ui: &mut Ui) {
    widgets::section(ui, "Tidepool");
    let mut on = app.cfg.on("tidepool");
    ui.horizontal(|ui| {
        if widgets::switch(ui, &mut on).changed() {
            app.request_toggle("tidepool", on);
        }
        ui.label("Connect to Tidepool, your audio mixer");
        if let Some(f) = crate::features::get("tidepool") {
            widgets::ram_badge(ui, f, app.measurements.by_feature.get("tidepool"));
        }
    });
    if !app.cfg.active("tidepool") {
        widgets::note(ui, "Gives Aqua Glass its own channel in Tidepool: level, mute, a full parametric EQ and the channel's effects, controlled from here. Off: Aqua Glass doesn't look for Tidepool at all.");
        return;
    }
    let Some(snap) = app.tp.snap.clone() else {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label("Looking for Tidepool…");
        });
        return;
    };
    if !snap.connected {
        widgets::note(ui, &format!("Not connected — {}", snap.offline_reason.as_deref().unwrap_or("waiting for Tidepool")));
        return;
    }
    widgets::ok(ui, &format!("Connected to Tidepool {}", snap.version));
    let proc_name = tidepool::own_process_name();
    let how = format!("In Tidepool, add an input whose source is App › “{proc_name}” (or a cable Aqua Glass plays into); Tidepool then offers “Only that input” for Aqua Glass.");
    match tidepool::access(&snap) {
        tidepool::Access::Waiting => {
            widgets::warn(ui, "Tidepool is asking whether Aqua Glass may use it — answer in Tidepool's window. Choose “Only <its input>” (or “Its own channel”) so Aqua Glass controls just its own channel.");
            widgets::note(ui, &how);
            return;
        }
        tidepool::Access::Watch => {
            widgets::warn(ui, "Tidepool lets Aqua Glass only watch. To control its channel, choose “Its own channel” for Aqua Glass in Tidepool › Settings › Other apps.");
            return;
        }
        tidepool::Access::Blocked => {
            widgets::warn(ui, "Aqua Glass is blocked in Tidepool (Settings › Other apps).");
            return;
        }
        _ => {}
    }
    if let Some(m) = &snap.permission {
        widgets::warn(ui, &format!("Tidepool is asking for permission: {m} Answer it in the Tidepool window."));
    }
    if let Some(e) = &snap.last_error {
        ui.label(RichText::new(format!("Tidepool: {e}")).small().color(ui.visuals().weak_text_color()));
    }
    let ch = app.tp.channel.clone();
    let access = tidepool::access(&snap);
    if !ch.ready() {
        if ch.assigned {
            widgets::warn(ui, "Tidepool gave Aqua Glass a channel that isn't in the mix any more.");
            widgets::note(ui, &how);
            return;
        }
        if let Some(why) = &ch.cables_unavailable {
            widgets::warn(ui, &format!("Tidepool can't create virtual cables: {why}."));
            widgets::note(ui, &how);
            return;
        }
        ui.label("Aqua Glass doesn't have a channel in your Tidepool mix yet. Setting it up adds a virtual cable and an input, both named “Aqua Glass”, routes the input to your main output, and switches Aqua Glass's output to the cable. Your other inputs, outputs and cables aren't touched.");
        if app.tp.setting_up {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Setting up…");
            });
        } else if access.may_set_up() && ui.button("Set up the Aqua Glass channel").clicked() {
            app.tp.setting_up = true;
            app.tp.seen_gen = 0; // act on the current state right away
        }
        widgets::note(ui, &format!("Or set it up yourself: {how}"));
        return;
    }
    // ---- the channel
    let source = if ch.hears_cable {
        format!("hears “{}”", ch.playback_name.as_deref().unwrap_or("the Aqua Glass cable"))
    } else if let Some(p) = &ch.app_process {
        format!("captures the app “{p}”")
    } else {
        "assigned by Tidepool".into()
    };
    let dest = if ch.routed_to.is_empty() { String::new() } else { format!("  ›  {}", ch.routed_to.join(", ")) };
    ui.label(format!("Channel “{}” ({source}){dest}", ch.name));
    if ch.hears_cable && !ch.cable_attached {
        widgets::warn(ui, &format!("The cable isn't attached in Windows yet{}.", ch.cable_error.as_deref().map(|e| format!(": {e}")).unwrap_or_default()));
    }
    if ch.app_process.as_deref().is_some_and(|p| !p.eq_ignore_ascii_case(&proc_name)) {
        widgets::warn(ui, &format!("That input captures “{}”, but this program is “{proc_name}”.", ch.app_process.as_deref().unwrap_or("")));
    }
    if ch.app_process.is_some() {
        widgets::note(ui, "Tidepool captures Aqua Glass (and Spotify Soloist, which it starts) wherever it plays, so Aqua Glass is also still heard on its own output. To hear it only through Tidepool, set Aqua Glass's output to a device you don't listen to, or give the input a cable instead.");
    }
    let mut d = false;
    if ch.hears_cable {
        let mut route = app.cfg.tidepool.route_audio;
        ui.horizontal(|ui| {
            if widgets::switch(ui, &mut route).changed() {
                if route {
                    app.cfg.tidepool.route_audio = true;
                    app.tp.seen_gen = 0;
                    d = true;
                } else {
                    app.tidepool_stop_routing();
                }
            }
            ui.label(if access.may_set_up() { "Play into the channel's cable (Spotify Soloist too)" } else { "Play into the channel's cable" });
        });
    }
    let mut dsp = app.cfg.tidepool.process_dsp;
    ui.horizontal(|ui| {
        if widgets::switch(ui, &mut dsp).changed() {
            app.cfg.tidepool.process_dsp = dsp;
            app.applied = None;
            d = true;
        }
        ui.label("Apply this page's EQ, bass boost, pre-amp and balance in Tidepool");
    });
    widgets::note(ui, "With this on, the 10 bands above drive the channel's graphic EQ, Bass Boost becomes band 12 of its parametric EQ, and pre-amp and balance its gain and pan — so they reach everything Aqua Glass plays, Spotify Soloist included. Aqua Glass's own processing stays flat meanwhile; if Tidepool closes, it takes over again.");
    if let (Some(c), Some(id)) = (app.tp.client.as_ref(), ch.id) {
        ui.horizontal(|ui| {
            ui.label("Channel level");
            let mut db = ch.fader_db;
            if ui.add(egui::Slider::new(&mut db, -60.0..=12.0).suffix(" dB")).changed() {
                c.command(if ch.is_strip() { json!({"cmd": "set_fader", "strip": id, "db": db}) } else { json!({"cmd": "set_bus_fader", "bus": id, "db": db}) });
            }
            let mut mute = ch.mute;
            if ui.checkbox(&mut mute, "Mute").changed() {
                c.command(if ch.is_strip() { json!({"cmd": "set_mute", "strip": id, "on": mute}) } else { json!({"cmd": "set_bus_mute", "bus": id, "on": mute}) });
            }
        });
    }
    if d {
        app.mark_dirty();
    }
    parametric_eq(app, ui);
    effects_list(app, ui);
}

/// Bands to show: the one being edited here, else the engine's.
fn shown_bands(app: &AquaApp) -> Vec<tidepool::peq::Band> {
    let ch = &app.tp.channel;
    match &app.tp.edit {
        Some((b, _)) => b.clone(),
        None => (0..tidepool::peq::MAX_BANDS).map(|i| ch.band(i)).collect(),
    }
}

/// Change band `i` locally and send it (at most ~30 times a second while
/// dragging; the last value always goes out).
fn edit_band(app: &mut AquaApp, i: usize, b: tidepool::peq::Band) {
    let mut bands = shown_bands(app);
    bands[i] = b.clamped();
    app.tp.edit = Some((bands, Instant::now()));
    app.tp.pending_band = Some(i);
    flush_band(app, false);
}

fn flush_band(app: &mut AquaApp, force: bool) {
    let Some(i) = app.tp.pending_band else { return };
    if !force && app.tp.last_band_send.is_some_and(|t| t.elapsed() < Duration::from_millis(33)) {
        return;
    }
    let (Some(c), Some(target), Some((bands, _))) = (app.tp.client.as_ref(), app.tp.channel.target(), app.tp.edit.as_ref()) else { return };
    let b = bands[i];
    app.tp.pending_band = None;
    if app.tp.sent_bands.get(&i) == Some(&b) {
        return;
    }
    c.command(tidepool::eq_band_command(&target, i, b));
    app.tp.sent_bands.insert(i, b);
    app.tp.last_band_send = Some(Instant::now());
}

const GRAPH_DB: f32 = 24.0;

fn freq_to_x(r: egui::Rect, f: f64) -> f32 {
    r.left() + r.width() * ((f / 20.0).log10() / 3.0) as f32
}
fn x_to_freq(r: egui::Rect, x: f32) -> f32 {
    20.0 * 10f32.powf(3.0 * ((x - r.left()) / r.width()).clamp(0.0, 1.0))
}
fn db_to_y(r: egui::Rect, db: f32) -> f32 {
    r.center().y - (db.clamp(-GRAPH_DB, GRAPH_DB) / GRAPH_DB) * (r.height() / 2.0 - 6.0)
}
fn y_to_db(r: egui::Rect, y: f32) -> f32 {
    ((r.center().y - y) / (r.height() / 2.0 - 6.0) * GRAPH_DB).clamp(-GRAPH_DB, GRAPH_DB)
}

/// The channel's parametric EQ: response curve with draggable band handles
/// (drag = frequency and gain, wheel = Q, click on empty space = new band), and
/// every band's type, frequency, gain and Q. Applied in Tidepool.
fn parametric_eq(app: &mut AquaApp, ui: &mut Ui) {
    use tidepool::peq::{Band, Kind, BASS_BAND, MAX_BANDS};
    widgets::section(ui, "Channel EQ (in Tidepool)");
    // engine caught up with what we sent: show its copy again
    if app.tp.pending_band.is_none() && app.tp.edit.as_ref().is_some_and(|(_, t)| t.elapsed() > Duration::from_millis(700)) {
        app.tp.edit = None;
    }
    flush_band(app, false);
    if app.tp.pending_band.is_some() {
        ui.ctx().request_repaint_after(Duration::from_millis(40));
    }
    let ch = app.tp.channel.clone();
    let (Some(c), Some(target)) = (app.tp.client.as_ref(), ch.target()) else { return };
    let mut peq_on = ch.peq_on || ch.peq.is_none();
    ui.horizontal(|ui| {
        if widgets::switch(ui, &mut peq_on).changed() {
            c.command(json!({"cmd": "set_eq_enabled", "target": target, "on": peq_on}));
        }
        ui.label("Parametric EQ (12 bands)");
        if ch.graphic_eq.is_some() {
            ui.label(RichText::new(if ch.graphic_on { "· graphic EQ on (curve includes it)" } else { "· graphic EQ off" }).small().color(ui.visuals().weak_text_color()));
        }
    });
    let bands = shown_bands(app);
    let accent = app.accent();
    let v = ui.visuals().clone();
    // ---- graph
    let w = ui.available_width().min(900.0);
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, 200.0), egui::Sense::click_and_drag());
    let p = ui.painter_at(rect);
    p.rect_filled(rect, 8, v.extreme_bg_color);
    let grid = egui::Stroke::new(1.0, v.widgets.noninteractive.bg_stroke.color.gamma_multiply(0.6));
    for db in [-18.0, -12.0, -6.0, 0.0, 6.0, 12.0, 18.0] {
        let y = db_to_y(rect, db);
        p.hline(rect.x_range(), y, if db == 0.0 { egui::Stroke::new(1.0, v.weak_text_color().gamma_multiply(0.6)) } else { grid });
        if db != 0.0 {
            p.text(egui::pos2(rect.left() + 4.0, y), egui::Align2::LEFT_CENTER, format!("{db:+.0}"), egui::FontId::proportional(9.5), v.weak_text_color());
        }
    }
    for (f, l) in [(50.0, "50"), (100.0, "100"), (200.0, "200"), (500.0, "500"), (1000.0, "1k"), (2000.0, "2k"), (5000.0, "5k"), (10000.0, "10k")] {
        let x = freq_to_x(rect, f);
        p.vline(x, rect.y_range(), grid);
        p.text(egui::pos2(x + 3.0, rect.bottom() - 3.0), egui::Align2::LEFT_BOTTOM, l, egui::FontId::proportional(9.5), v.weak_text_color());
    }
    // curve: what the channel's EQs do together (as edited here)
    let mut shown = ch.clone();
    shown.bands = bands.clone();
    shown.peq_on = peq_on;
    let n = (rect.width() / 2.0) as usize;
    let pts: Vec<egui::Pos2> = (0..=n).map(|i| {
        let x = rect.left() + rect.width() * i as f32 / n as f32;
        egui::pos2(x, db_to_y(rect, shown.response_db(x_to_freq(rect, x) as f64) as f32))
    }).collect();
    p.add(egui::Shape::line(pts, egui::Stroke::new(2.0, accent)));
    // handles
    let id = ui.id().with("peq-drag");
    let mut dragging: Option<usize> = ui.data(|d| d.get_temp(id)).flatten();
    let pos = resp.interact_pointer_pos().or(resp.hover_pos());
    let handle = |_i: usize, b: &Band| egui::pos2(freq_to_x(rect, b.freq as f64), db_to_y(rect, if b.kind.uses_gain() { b.gain_db } else { 0.0 }));
    let near = pos.and_then(|pt| bands.iter().enumerate().filter(|(_, b)| b.enabled).map(|(i, b)| (i, handle(i, b).distance(pt))).filter(|(_, dd)| *dd < 14.0).min_by(|a, b| a.1.total_cmp(&b.1)).map(|(i, _)| i));
    if resp.drag_started() {
        dragging = near;
    }
    if let (Some(i), Some(pt)) = (dragging, resp.interact_pointer_pos()) {
        if resp.dragged() {
            let mut b = bands[i];
            b.freq = x_to_freq(rect, pt.x);
            if b.kind.uses_gain() {
                b.gain_db = (y_to_db(rect, pt.y) * 2.0).round() / 2.0;
            }
            edit_band(app, i, b);
        }
    }
    if resp.drag_stopped() {
        dragging = None;
        flush_band(app, true);
    }
    // wheel over a handle: Q
    if let Some(i) = near.filter(|_| resp.hovered()) {
        let dy = ui.input_mut(|inp| std::mem::take(&mut inp.smooth_scroll_delta.y));
        if dy.abs() > 0.1 {
            let mut b = bands[i];
            b.q = (b.q * (1.0 + dy * 0.004)).clamp(0.1, 30.0);
            edit_band(app, i, b);
        }
    }
    // click on empty space: a new bell there
    if resp.clicked() && near.is_none() {
        if let (Some(pt), Some(free)) = (pos, (0..BASS_BAND).find(|i| !bands[*i].enabled)) {
            let b = Band { enabled: true, kind: Kind::Peak, freq: x_to_freq(rect, pt.x), gain_db: (y_to_db(rect, pt.y) * 2.0).round() / 2.0, q: 1.0 };
            edit_band(app, free, b);
            flush_band(app, true);
        }
    }
    ui.data_mut(|d| d.insert_temp(id, dragging));
    let bands = shown_bands(app);
    for (i, b) in bands.iter().enumerate().filter(|(_, b)| b.enabled) {
        let c = handle(i, b);
        let hot = Some(i) == near || Some(i) == dragging;
        p.circle_filled(c, if hot { 9.0 } else { 7.5 }, if i == BASS_BAND { v.widgets.active.bg_fill } else { accent });
        p.text(c, egui::Align2::CENTER_CENTER, if i == BASS_BAND { "B".to_string() } else { (i + 1).to_string() }, egui::FontId::proportional(9.5), v.extreme_bg_color);
    }
    if let Some(i) = near.or(dragging) {
        let b = bands[i];
        resp.on_hover_text(format!("Band {}: {} · {:.0} Hz · {:+.1} dB · Q {:.2}\nDrag to move · wheel for Q", i + 1, b.kind.label(), b.freq, b.gain_db, b.q));
    } else {
        resp.on_hover_text("Click to add a band · drag a band to move it · wheel over it for Q");
    }
    // ---- band list
    ui.add_space(4.0);
    let mut change: Option<(usize, Band)> = None;
    egui::Grid::new("peq-bands").num_columns(7).spacing([10.0, 4.0]).show(ui, |ui| {
        for h in ["", "Band", "Type", "Frequency", "Gain", "Q", ""] {
            ui.label(RichText::new(h).small().color(v.weak_text_color()));
        }
        ui.end_row();
        for (i, b) in bands.iter().enumerate() {
            if !b.enabled && i != BASS_BAND {
                continue;
            }
            let mut nb = *b;
            ui.checkbox(&mut nb.enabled, "");
            ui.label(if i == BASS_BAND { "12 · Bass Boost".to_string() } else { format!("{}", i + 1) });
            egui::ComboBox::from_id_salt(("peq-kind", i)).width(96.0).selected_text(nb.kind.label()).show_ui(ui, |ui| {
                for k in Kind::ALL {
                    ui.selectable_value(&mut nb.kind, k, k.label());
                }
            });
            let fspeed = (nb.freq * 0.01).max(0.5);
            ui.add(egui::DragValue::new(&mut nb.freq).range(10.0..=24000.0).speed(fspeed).suffix(" Hz").max_decimals(0));
            ui.add_enabled(nb.kind.uses_gain(), egui::DragValue::new(&mut nb.gain_db).range(-24.0..=24.0).speed(0.1).suffix(" dB").max_decimals(1));
            ui.add(egui::DragValue::new(&mut nb.q).range(0.1..=30.0).speed(0.01).max_decimals(2));
            if i != BASS_BAND && widgets::small_button(ui, "Remove", "Switch this band off").clicked() {
                nb.enabled = false;
            } else if i == BASS_BAND {
                ui.label("");
            }
            ui.end_row();
            if nb != *b {
                change = Some((i, nb));
            }
        }
    });
    if let Some((i, nb)) = change {
        edit_band(app, i, nb);
    }
    ui.horizontal(|ui| {
        let free = (0..BASS_BAND).find(|i| !bands[*i].enabled);
        if ui.add_enabled(free.is_some(), egui::Button::new("+ Add band")).clicked() {
            if let Some(i) = free {
                edit_band(app, i, Band { enabled: true, kind: Kind::Peak, freq: 1000.0, gain_db: 0.0, q: 1.0 });
                flush_band(app, true);
            }
        }
        if ui.button("Flat").on_hover_text("Switch off bands 1–11 (band 12 follows Bass Boost)").clicked() {
            if let (Some(c), Some(t)) = (app.tp.client.as_ref(), app.tp.channel.target()) {
                for i in 0..BASS_BAND {
                    if bands[i].enabled {
                        let off = Band { enabled: false, ..bands[i] };
                        c.command(tidepool::eq_band_command(&t, i, off));
                        app.tp.sent_bands.insert(i, off);
                    }
                }
            }
            app.tp.edit = None;
        }
        ui.label(RichText::new(format!("{} of {} bands in use", bands.iter().filter(|b| b.enabled).count(), MAX_BANDS)).small().color(v.weak_text_color()));
    });
    flush_band(app, false);
}

/// The channel's effect chain: each effect on or off (settings in Tidepool).
fn effects_list(app: &mut AquaApp, ui: &mut Ui) {
    let ch = app.tp.channel.clone();
    let (Some(c), Some(target)) = (app.tp.client.as_ref(), ch.target()) else { return };
    if ch.effects.is_empty() {
        return;
    }
    widgets::section(ui, "Channel effects (in Tidepool)");
    ui.horizontal_wrapped(|ui| {
        for e in &ch.effects {
            let label = e.name.clone().unwrap_or_else(|| effect_label(&e.kind).to_string());
            let mut on = e.enabled;
            if ui.toggle_value(&mut on, label).on_hover_text("On / off. Its settings are in Tidepool's Inspector › Effects.").changed() {
                c.command(json!({"cmd": "set_effect_enabled", "target": target, "effect": e.id, "on": on}));
            }
        }
    });
}

fn effect_label(t: &str) -> &str {
    match t {
        "eq" => "Parametric EQ",
        "graphic_eq" => "Graphic EQ",
        "filter" => "Filter",
        "gate" => "Noise gate",
        "denoise" => "Noise suppression",
        "expander" => "Expander",
        "compressor" => "Compressor",
        "ducker" => "Ducking",
        "multiband" => "Multi-band compressor",
        "limiter" => "Limiter",
        "de_esser" => "De-esser",
        "agc" => "Auto gain",
        "loudness" => "Loudness",
        "width" => "Stereo width",
        "phase" => "Phase",
        "bass_enhancer" => "Bass enhancer",
        "exciter" => "Exciter",
        "delay" => "Delay",
        "reverb" => "Reverb",
        "pitch_shift" => "Pitch shift",
        "vst3" | "plugin" => "Plugin",
        other => other,
    }
}
