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
        if self.cfg.tidepool.route_audio && ch.ready() {
            // Aqua Glass plays into the cable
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
            // Spotify Soloist plays by itself: ask Tidepool to move it too
            self.tidepool_move_soloist(&snap, &ch);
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
        widgets::note(ui, "Gives Aqua Glass its own channel in Tidepool (level, mute, effects, routing). Off: Aqua Glass doesn't look for Tidepool at all.");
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
    let ch = app.tp.channel.clone();
    widgets::ok(ui, &format!("Connected to Tidepool {}", snap.version));
    if let Some(m) = &snap.permission {
        widgets::warn(ui, &format!("Tidepool is asking for permission: {m} Answer it in the Tidepool window."));
    }
    if let Some(e) = &snap.last_error {
        ui.label(RichText::new(format!("Tidepool: {e}")).small().color(ui.visuals().weak_text_color()));
    }
    if !ch.ready() {
        if let Some(why) = &ch.cables_unavailable {
            widgets::warn(ui, &format!("Tidepool can't create virtual cables: {why}. Aqua Glass needs one for its own channel (see Tidepool's DRIVER.md)."));
            return;
        }
        ui.label("Aqua Glass doesn't have a channel in your Tidepool mix yet. Setting it up adds a virtual cable and a strip, both named “Aqua Glass”, routes the strip to your main output, and switches Aqua Glass's output to the cable. Your other strips, buses and cables aren't touched.");
        if app.tp.setting_up {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Setting up…");
            });
        } else if ui.button("Set up the Aqua Glass channel").clicked() {
            app.tp.setting_up = true;
            app.tp.seen_gen = 0; // act on the current state right away
        }
        return;
    }
    let routes = ch.routed_to.join(", ");
    ui.label(format!("Channel: cable “{}”  ›  strip “{}”  ›  {}", ch.playback_name.as_deref().unwrap_or("Aqua Glass"), tidepool::CHANNEL_NAME, routes));
    if !ch.cable_attached {
        widgets::warn(ui, &format!("The cable isn't attached in Windows yet{}.", ch.cable_error.as_deref().map(|e| format!(": {e}")).unwrap_or_default()));
    }
    let mut d = false;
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
        ui.label("Play through the Aqua Glass channel (Spotify Soloist too)");
    });
    let mut dsp = app.cfg.tidepool.process_dsp;
    ui.horizontal(|ui| {
        if widgets::switch(ui, &mut dsp).changed() {
            app.cfg.tidepool.process_dsp = dsp;
            app.applied = None;
            d = true;
        }
        ui.label("Apply the EQ, bass boost, pre-amp and balance in Tidepool");
    });
    widgets::note(ui, "With this on, the settings on this page drive the channel's graphic EQ, a 120 Hz shelf, its gain and balance in Tidepool, so they reach Spotify Soloist too; Aqua Glass's own processing stays flat so nothing is applied twice. If Tidepool closes, Aqua Glass processes local files itself again.");
    // channel level and mute (Tidepool's fader on the Aqua Glass strip)
    if let (Some(c), Some(strip)) = (app.tp.client.as_ref(), ch.strip) {
        ui.horizontal(|ui| {
            ui.label("Channel level in Tidepool");
            let mut db = ch.fader_db;
            if ui.add(egui::Slider::new(&mut db, -60.0..=12.0).suffix(" dB")).changed() {
                c.command(json!({"cmd": "set_fader", "strip": strip, "db": db}));
            }
            let mut mute = ch.mute;
            if ui.checkbox(&mut mute, "Mute").changed() {
                c.command(json!({"cmd": "set_mute", "strip": strip, "on": mute}));
            }
        });
    }
    if app.cfg.services.spotify_enabled && app.cfg.services.spotify_backend == crate::config::SpotifyBackend::Soloist && app.cfg.tidepool.route_audio {
        let moved = tidepool::soloist_session(&snap).zip(ch.playback_endpoint.as_ref()).is_some_and(|((_, dev), ep)| dev == *ep);
        ui.label(RichText::new(if moved { "Spotify Soloist plays into the Aqua Glass cable." } else { "Spotify Soloist will be moved onto the cable once it starts playing (Tidepool may ask you to allow this)." }).small().color(ui.visuals().weak_text_color()));
    }
    if d {
        app.mark_dirty();
    }
}
