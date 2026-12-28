//! Application frame (styled after the Aqua Glass concept): collapsible sidebar
//! with pill navigation and a RAM card, top bar with back/forward and a centred
//! search pill, persistent bottom player, and the optional right panel
//! (Queue / Discovery Radio / Lyrics).

use super::widgets::{self, icon};
use super::{AquaApp, Filter, Page, PlayFrom};
use crate::artwork::Kind;
use crate::audio::engine::Cmd;
use crate::config::{PlayerBarLayout, ProviderKind, RepeatMode, RightPanel};
use crate::util::fmt_ms;
use eframe::egui::{self, Color32, RichText, Ui};

pub fn shell(app: &mut AquaApp, ui: &mut Ui) {
    let theme = app.current_theme().clone();
    let custom = app.cfg.active("custom_theme");
    // panels are slightly translucent over the (optional) static gradient
    let a = if app.cfg.active("translucent_panels") || app.cfg.active("window_backdrop") { theme.panel_alpha } else if app.cfg.active("bg_gradient") { 0.9 } else { 1.0 };
    let sidebar_fill = if custom { crate::theme::ca(theme.sidebar, a) } else { ui.visuals().panel_fill };
    let border = ui.visuals().widgets.noninteractive.bg_stroke.color;
    // panel layout: rounded panels floating on the window background
    let panels = custom && theme.panels;
    ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("aqua-panels"), panels));
    let comfy = custom && theme.comfy();
    widgets::set_chrome(
        ui.ctx(),
        widgets::Chrome { comfy, card: theme.card.map(crate::theme::c), heart: theme.heart.map(crate::theme::c), progress: theme.progress.map(crate::theme::c) },
    );
    let window_bg = crate::theme::c(theme.background);
    let panel_fill = crate::theme::ca(theme.panel, a);
    // (the window background between the panels is the frame's clear colour —
    // see `clear_color` — so it costs no extra full-window fill)
    let bar_h = match app.cfg.appearance.player_bar_layout {
        PlayerBarLayout::Compact => 64.0,
        _ => app.cfg.appearance.player_bar_height.clamp(70.0, 110.0).max(84.0),
    };
    let bar_h = if comfy { bar_h.max(88.0) + 10.0 } else { bar_h };
    let bar_frame = if comfy {
        // dark player strip; the bottom margin holds the full-width progress bar
        let fill = crate::theme::c(theme.player.unwrap_or(theme.background));
        egui::Frame::new().fill(if app.bg.active { fill.gamma_multiply(0.9) } else { fill }).inner_margin(egui::Margin { left: 14, right: 14, top: 8, bottom: 18 })
    } else if panels {
        egui::Frame::new().fill(if app.bg.active { window_bg.gamma_multiply(0.85) } else { window_bg }).inner_margin(egui::Margin::symmetric(14, 8))
    } else {
        egui::Frame::new().fill(sidebar_fill).stroke(egui::Stroke::new(1.0, border)).inner_margin(egui::Margin::symmetric(18, 8))
    };
    let bar = egui::Panel::bottom("player_bar").exact_size(bar_h).show_separator_line(false).frame(bar_frame).show(ui, |ui| player_bar(app, ui));
    if comfy {
        comfy_progress(app, ui, bar.response.rect);
    }
    let collapsed = app.cfg.general.sidebar_collapsed;
    let side = if panels {
        egui::Panel::left("sidebar")
            .resizable(!collapsed)
            .show_separator_line(false)
            .exact_size(if collapsed { 84.0 } else { app.cfg.general.sidebar_width.max(240.0) })
            .frame(egui::Frame::new().inner_margin(egui::Margin { left: 8, right: 0, top: 8, bottom: 0 }))
            .show(ui, |ui| sidebar_panels(app, ui, collapsed, crate::theme::ca(theme.sidebar, a)))
    } else {
        egui::Panel::left("sidebar")
            .resizable(!collapsed)
            .exact_size(if collapsed { 68.0 } else { app.cfg.general.sidebar_width.max(200.0) })
            .frame(egui::Frame::new().fill(sidebar_fill).stroke(egui::Stroke::new(1.0, border.gamma_multiply(0.6))).inner_margin(egui::Margin::symmetric(if collapsed { 10 } else { 14 }, 14)))
            .show(ui, |ui| sidebar(app, ui, collapsed))
    };
    if !collapsed {
        // Remember a width the user dragged to. Measured from the panel's own outer
        // rect — the same quantity `exact_size` sets — and compared after clamping:
        // inner width + margins came out 3 px short, so the stored width shrank every
        // frame and settings were marked changed on every frame (never saved).
        let w = side.response.rect.width().clamp(200.0, 360.0);
        if (w - app.cfg.general.sidebar_width).abs() > 2.0 && ui.input(|i| !i.pointer.any_down()) {
            app.cfg.general.sidebar_width = w;
            app.mark_dirty();
        }
    }
    if app.cfg.general.right_panel != RightPanel::Closed {
        egui::Panel::right("right_panel")
            .resizable(true)
            .default_size(340.0)
            .size_range(280.0..=480.0)
            .show_separator_line(false)
            .frame(egui::Frame::new().inner_margin(if panels { egui::Margin { left: 0, right: 8, top: 8, bottom: 0 } } else { egui::Margin { left: 4, right: 14, top: 14, bottom: 12 } }))
            .show(ui, |ui| {
                let fill = if custom { crate::theme::ca(theme.panel, a) } else { ui.visuals().faint_bg_color };
                let stroke = if panels { egui::Stroke::NONE } else { egui::Stroke::new(1.0, border) };
                egui::Frame::new().fill(fill).stroke(stroke).corner_radius(if panels { 10 } else { 14 }).inner_margin(egui::Margin::same(14)).show(ui, |ui| {
                    ui.set_min_height(ui.available_height());
                    right_panel(app, ui)
                });
            });
    }
    let central_fill = if app.bg.active { Color32::TRANSPARENT } else { ui.visuals().extreme_bg_color };
    let central = if panels {
        egui::Frame::new().fill(if app.bg.active { panel_fill.gamma_multiply(0.92) } else { panel_fill }).corner_radius(10).outer_margin(egui::Margin { left: 8, right: 8, top: 8, bottom: 0 })
    } else {
        egui::Frame::new().fill(central_fill)
    };
    egui::CentralPanel::default().frame(central).show(ui, |ui| {
        if panels && !comfy && app.cfg.active("page_wash") {
            // a soft wash of the accent (or the artwork's colour) at the top of the page
            let r = ui.max_rect();
            let top = egui::Rect::from_min_size(r.min, egui::vec2(r.width(), 240.0_f32.min(r.height())));
            let tint = app.accent_override.map(crate::theme::c).unwrap_or_else(|| app.accent());
            widgets::gradient_rounded_v(ui.painter(), top, 10.0, |t| tint.gamma_multiply(0.22 * (1.0 - t)));
        }
        egui::Panel::top("top_bar").exact_size(60.0).show_separator_line(false).frame(egui::Frame::new().inner_margin(egui::Margin { left: 24, right: 24, top: 12, bottom: 6 })).show(ui, |ui| top_bar(app, ui));
        egui::CentralPanel::default().frame(egui::Frame::new().inner_margin(egui::Margin { left: 28, right: if panels { 18 } else { 24 }, top: 2, bottom: 8 })).show(ui, |ui| {
            let page = app.page.clone();
            match page {
                Page::Home => super::browse::home(app, ui),
                Page::Search => super::browse::search(app, ui),
                Page::Discover => super::browse::discover(app, ui),
                Page::NowPlaying => super::browse::now_playing(app, ui),
                Page::Queue => super::browse::queue_page(app, ui),
                Page::Library => super::pages::library(app, ui),
                Page::Playlists => super::pages::playlists_page(app, ui),
                Page::Artists => super::pages::artists_page(app, ui),
                Page::Albums => super::pages::albums_page(app, ui),
                Page::Transfer => super::transfer_ui::page(app, ui),
                Page::Settings => super::settings::page(app, ui),
                Page::Playlist(p, id) => super::pages::playlist_view(app, ui, p, &id),
                Page::Album(a) => super::pages::album_view(app, ui, &a),
                Page::Artist(a) => super::pages::artist_view(app, ui, &a),
            }
        });
    });
}

// ---------------------------------------------------------------------------
// Sidebar

fn nav_item(app: &mut AquaApp, ui: &mut Ui, ic: &str, label: &str, page: Page, collapsed: bool) {
    let active = app.page == page || matches!((&app.page, &page), (Page::Playlist(..), Page::Playlists) | (Page::Album(_), Page::Albums) | (Page::Artist(_), Page::Artists));
    let h = 42.0;
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), h), egui::Sense::click());
    let v = ui.visuals().clone();
    let accent = app.accent();
    if active {
        // seafoam-tinted pill, as in the concept
        ui.painter().rect(rect, 10, accent.gamma_multiply(0.16), egui::Stroke::new(1.0, accent.gamma_multiply(0.38)), egui::StrokeKind::Inside);
    } else if resp.hovered() {
        ui.painter().rect_filled(rect, 10, v.widgets.inactive.bg_fill.gamma_multiply(0.7));
    }
    let col = if active || resp.hovered() { v.strong_text_color() } else { v.text_color().gamma_multiply(0.85) };
    if collapsed {
        ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, ic, egui::FontId::proportional(18.0), col);
    } else {
        ui.painter().text(rect.left_center() + egui::vec2(16.0, 0.0), egui::Align2::LEFT_CENTER, ic, egui::FontId::proportional(17.0), col);
        ui.painter().text(rect.left_center() + egui::vec2(48.0, 0.0), egui::Align2::LEFT_CENTER, label, egui::FontId::proportional(15.0), col);
    }
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    let resp = if collapsed { resp.on_hover_text(label) } else { resp };
    if resp.clicked() {
        app.navigate(page);
    }
    ui.add_space(2.0);
}

fn sidebar(app: &mut AquaApp, ui: &mut Ui, collapsed: bool) {
    // understated branding: small droplet + name, collapse control
    ui.horizontal(|ui| {
        ui.set_height(28.0);
        if !collapsed || app.cfg.active("sidebar_branding") {
            ui.label(RichText::new("💧").size(15.0).color(app.accent()));
        }
        if !collapsed {
            ui.label(RichText::new("Aqua Glass").size(14.0).color(ui.visuals().text_color()));
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let t = if collapsed { "»" } else { "«" };
            if ui.add(egui::Button::new(RichText::new(t).size(14.0).color(ui.visuals().weak_text_color())).frame(false)).on_hover_text(if collapsed { "Expand sidebar" } else { "Collapse sidebar" }).clicked() {
                app.cfg.general.sidebar_collapsed = !collapsed;
                app.mark_dirty();
            }
            if !collapsed {
                app_menu(app, ui);
            }
        });
    });
    ui.add_space(16.0);
    nav_item(app, ui, icon::HOME(), "Home", Page::Home, collapsed);
    nav_item(app, ui, icon::SEARCH(), "Search", Page::Search, collapsed);
    nav_item(app, ui, icon::LIBRARY(), "Library", Page::Library, collapsed);
    nav_item(app, ui, icon::PLAYLIST(), "Playlists", Page::Playlists, collapsed);
    nav_item(app, ui, icon::ARTIST(), "Artists", Page::Artists, collapsed);
    nav_item(app, ui, icon::ALBUM(), "Albums", Page::Albums, collapsed);
    nav_item(app, ui, "📶", "Discover", Page::Discover, collapsed);
    nav_item(app, ui, icon::QUEUE(), "Queue", Page::Queue, collapsed);
    nav_item(app, ui, icon::TRANSFER(), "Playlist Transfer", Page::Transfer, collapsed);
    ui.add_space(8.0);
    let y = ui.cursor().top();
    ui.painter().hline(ui.max_rect().x_range(), y, egui::Stroke::new(1.0, ui.visuals().widgets.noninteractive.bg_stroke.color));
    ui.add_space(10.0);
    nav_item(app, ui, icon::SETTINGS(), "Settings", Page::Settings, collapsed);

    ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
        ram_card(app, ui, collapsed);
        ui.add_space(8.0);
        if let Some(left) = crate::services::ratelimit::status("spotify.com").cooldown_left {
            let txt = if collapsed { format!("⏸ {}s", left.as_secs().max(1)) } else { format!("⏸ Spotify paused {} s (rate limit)", left.as_secs().max(1)) };
            let r = ui.add(egui::Label::new(RichText::new(txt).size(11.5).color(widgets::impact_color(crate::features::Impact::High))).sense(egui::Sense::click()));
            if r.on_hover_text("Spotify asked Aqua Glass to slow down. All Spotify requests wait until the pause ends; playback isn't affected. Click for details.").clicked() {
                app.settings.category = crate::features::Category::Services;
                app.navigate(Page::Settings);
            }
            ui.ctx().request_repaint_after(std::time::Duration::from_secs(1));
            ui.add_space(4.0);
        }
        let jobs: Vec<super::jobs::JobInfo> = app.jobs.active.lock().unwrap().values().cloned().collect();
        if let Some(j) = jobs.first() {
            ui.horizontal(|ui| {
                ui.spinner();
                if !collapsed {
                    let p = j.progress.filter(|(_, t)| *t > 0).map(|(d, t)| format!(" {d}/{t}")).unwrap_or_default();
                    let more = if jobs.len() > 1 { format!(" +{}", jobs.len() - 1) } else { String::new() };
                    ui.add(egui::Label::new(RichText::new(format!("{}{p}{more}", j.label)).small().weak()).truncate());
                }
            });
        }
        if !collapsed && app.cfg.active("sidebar_playlists") {
            ui.add_space(6.0);
            ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                ui.label(RichText::new("YOUR PLAYLISTS").size(10.5).color(ui.visuals().weak_text_color()));
                let lists = super::pages::all_playlists(app);
                let mut open = None;
                egui::ScrollArea::vertical().id_salt("side_pl").auto_shrink([false, false]).show_rows(ui, 24.0, lists.len(), |ui, range| {
                    for p in &lists[range] {
                        let sel = app.page == Page::Playlist(p.provider, p.id.clone());
                        let txt = RichText::new(&p.name).size(13.0).color(if sel { ui.visuals().strong_text_color() } else { ui.visuals().weak_text_color() });
                        if ui.add(egui::Label::new(txt).truncate().sense(egui::Sense::click())).on_hover_text(format!("{} · {} tracks", p.provider.label(), p.track_count)).clicked() {
                            open = Some(Page::Playlist(p.provider, p.id.clone()));
                        }
                    }
                });
                if let Some(p) = open {
                    app.navigate(p);
                }
            });
        }
    });
}

/// One row of the library list in the panel sidebar.
pub struct LibRow {
    art: String,
    title: String,
    sub: String,
    page: Page,
    round: bool,
}

/// Library filter chips (UI state only).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum LibKind {
    All,
    Playlists,
    Albums,
    Artists,
}

/// Flat navigation row (panel layout): icon + bold label, white when active.
fn nav_flat(app: &mut AquaApp, ui: &mut Ui, ic: &str, label: &str, page: Page, collapsed: bool) {
    let active = app.page == page;
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 40.0), egui::Sense::click());
    let v = ui.visuals().clone();
    let col = if active || resp.hovered() { v.strong_text_color() } else { v.weak_text_color() };
    let font = egui::FontId::proportional(if collapsed { 20.0 } else { 18.0 });
    if collapsed {
        ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, ic, font, col);
    } else {
        ui.painter().text(rect.left_center() + egui::vec2(10.0, 0.0), egui::Align2::LEFT_CENTER, ic, font, col);
        let g = ui.painter().layout_no_wrap(label.to_string(), egui::FontId::proportional(15.5), col);
        let pos = rect.left_center() + egui::vec2(46.0, -g.size().y / 2.0);
        ui.painter().galley(pos, g, col);
        if active {
            // bold look: draw the label a second time half a pixel over
            let g = ui.painter().layout_no_wrap(label.to_string(), egui::FontId::proportional(15.5), col);
            ui.painter().galley(pos + egui::vec2(0.5, 0.0), g, col);
        }
    }
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    let resp = if collapsed { resp.on_hover_text(label) } else { resp };
    if resp.clicked() {
        app.navigate(page);
    }
}

/// The panel-layout sidebar: a small navigation panel, then "Your Library" —
/// filter chips and a virtualised list of playlists, albums and artists (only
/// visible rows exist and load artwork) — and the RAM card.
fn sidebar_panels(app: &mut AquaApp, ui: &mut Ui, collapsed: bool, fill: Color32) {
    let v = ui.visuals().clone();
    let comfy = widgets::chrome(ui).comfy;
    let accent2 = crate::theme::c(app.current_theme().accent2);
    let pad = if collapsed { 8 } else { 12 };
    egui::Frame::new().fill(fill).corner_radius(10).inner_margin(egui::Margin::symmetric(pad, 10)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            if !collapsed {
                ui.label(RichText::new("💧").size(14.0).color(app.accent()));
                ui.label(RichText::new("Aqua Glass").size(13.0).color(v.weak_text_color()));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let t = if collapsed { "»" } else { "«" };
                if ui.add(egui::Button::new(RichText::new(t).size(14.0).color(v.weak_text_color())).frame(false)).on_hover_text(if collapsed { "Expand sidebar" } else { "Collapse sidebar" }).clicked() {
                    app.cfg.general.sidebar_collapsed = !collapsed;
                    app.mark_dirty();
                }
                app_menu(app, ui);
            });
        });
        nav_flat(app, ui, icon::HOME(), "Home", Page::Home, collapsed);
        nav_flat(app, ui, icon::SEARCH(), "Search", Page::Search, collapsed);
        nav_flat(app, ui, "📶", "Discover", Page::Discover, collapsed);
    });
    ui.add_space(8.0);
    egui::Frame::new().fill(fill).corner_radius(10).inner_margin(egui::Margin { left: pad, right: pad, top: 10, bottom: 10 }).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.set_min_height(ui.available_height());
        // header
        let (hr, hresp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 36.0), egui::Sense::click());
        let hcol = if hresp.hovered() || app.page == Page::Library { v.strong_text_color() } else { v.weak_text_color() };
        if collapsed {
            ui.painter().text(hr.center(), egui::Align2::CENTER_CENTER, icon::LIBRARY(), egui::FontId::proportional(20.0), hcol);
        } else {
            ui.painter().text(hr.left_center() + egui::vec2(10.0, 0.0), egui::Align2::LEFT_CENTER, icon::LIBRARY(), egui::FontId::proportional(18.0), hcol);
            ui.painter().text(hr.left_center() + egui::vec2(46.0, 0.0), egui::Align2::LEFT_CENTER, "Your Library", egui::FontId::proportional(15.5), hcol);
        }
        if hresp.on_hover_text("Library").on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            app.navigate(Page::Library);
        }
        // chips
        let kid = egui::Id::new("lib-kind");
        let mut kind: LibKind = ui.data(|d| d.get_temp(kid)).unwrap_or(LibKind::All);
        if !collapsed {
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                for (k, l) in [(LibKind::Playlists, "Playlists"), (LibKind::Albums, "Albums"), (LibKind::Artists, "Artists")] {
                    let on = kind == k;
                    let b = egui::Button::new(RichText::new(l).size(12.5).color(if on { v.extreme_bg_color } else { v.text_color() }))
                        .fill(if on { v.strong_text_color() } else { v.widgets.inactive.bg_fill })
                        .corner_radius(14)
                        .min_size(egui::vec2(0.0, 26.0));
                    if ui.add(b).clicked() {
                        kind = if on { LibKind::All } else { k };
                    }
                }
            });
            ui.data_mut(|d| d.insert_temp(kid, kind));
            ui.add_space(6.0);
        }
        // rows: built once per library / filter change (not copied every frame);
        // artwork is requested for visible rows only
        let key = {
            let lib = app.library.lock().unwrap();
            let n: usize = lib.libs.values().map(|l| l.playlists.len() + l.albums.len() + l.artists.len()).sum();
            format!("{kind:?}|{:?}|{}|{n}|{}", app.filter, lib.gen, app.provider_enabled(crate::config::ProviderKind::Spotify))
        };
        let rows = match &app.lib_rows {
            Some((k, r)) if *k == key => r.clone(),
            _ => {
                let mut rows: Vec<LibRow> = Vec::new();
        if matches!(kind, LibKind::All | LibKind::Playlists) {
            for p in super::pages::all_playlists(app) {
                let sub = if p.is_liked { format!("Playlist · {} songs", p.track_count) } else { format!("Playlist · {}", if p.owner.is_empty() { p.provider.label().to_string() } else { p.owner.clone() }) };
                rows.push(LibRow { art: p.artwork_url.clone(), title: p.name.clone(), sub, page: Page::Playlist(p.provider, p.id.clone()), round: false });
            }
        }
        {
            let lib = app.library.lock().unwrap();
            if matches!(kind, LibKind::All | LibKind::Albums) {
                for a in lib.libs.values().flat_map(|l| l.albums.iter()).filter(|a| app.filter.allows(a.provider)) {
                    rows.push(LibRow { art: a.artwork_url.clone(), title: a.name.clone(), sub: format!("Album · {}", a.artists.join(", ")), page: Page::Album(a.clone()), round: false });
                }
            }
            if matches!(kind, LibKind::All | LibKind::Artists) {
                for a in lib.libs.values().flat_map(|l| l.artists.iter()).filter(|a| app.filter.allows(a.provider)) {
                    rows.push(LibRow { art: a.artwork_url.clone(), title: a.name.clone(), sub: "Artist".into(), page: Page::Artist(a.clone()), round: true });
                }
            }
        }
                let rows = std::sync::Arc::new(rows);
                app.lib_rows = Some((key, rows.clone()));
                rows
            }
        };
        let thumbs = app.cfg.active("artwork_in_lists");
        let row_h = if collapsed { 56.0 } else { 58.0 };
        let ram_h = if collapsed { 52.0 } else { 74.0 };
        let list_h = (ui.available_height() - ram_h).max(60.0);
        let mut open = None;
        ui.allocate_ui(egui::vec2(ui.available_width(), list_h), |ui| {
            if rows.is_empty() && !collapsed {
                ui.label(RichText::new("Your playlists, saved albums and followed artists appear here once Spotify is connected or local files are added.").size(12.5).color(v.weak_text_color()));
                return;
            }
            egui::ScrollArea::vertical().id_salt("lib-list").auto_shrink([false, false]).show_rows(ui, row_h, rows.len(), |ui, range| {
                for r in &rows[range] {
                    let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), row_h), egui::Sense::click());
                    let sel = app.page == r.page;
                    if sel || resp.hovered() {
                        let fill = match (comfy, sel) {
                            // Comfy: a soft periwinkle tint on the open item
                            (true, true) => accent2.gamma_multiply(0.30),
                            (true, false) => v.widgets.inactive.bg_fill.gamma_multiply(0.55),
                            (false, true) => v.widgets.active.bg_fill.gamma_multiply(0.8),
                            (false, false) => v.widgets.inactive.bg_fill.gamma_multiply(0.8),
                        };
                        ui.painter().rect_filled(rect, if comfy { 8 } else { 6 }, fill);
                    }
                    let art = row_h - 12.0;
                    let ar = egui::Rect::from_min_size(rect.min + egui::vec2(if collapsed { (rect.width() - art) / 2.0 } else { 6.0 }, 6.0), egui::vec2(art, art));
                    let rad = if r.round { (art / 2.0) as u8 } else { 5 };
                    let tex = if thumbs && !r.art.is_empty() { app.artwork.lock().unwrap().get(&r.art, Kind::Thumb) } else { None };
                    match tex {
                        Some(t) => {
                            egui::Image::new(egui::load::SizedTexture::new(t.id(), ar.size())).corner_radius(rad).paint_at(ui, ar);
                        }
                        None => {
                            ui.painter().rect_filled(ar, rad, v.widgets.inactive.bg_fill);
                            ui.painter().text(ar.center(), egui::Align2::CENTER_CENTER, if r.round { icon::ARTIST() } else { icon::NOW() }, egui::FontId::proportional(16.0), v.weak_text_color());
                        }
                    }
                    if !collapsed {
                        let tx = ar.right() + 10.0;
                        let maxw = (rect.right() - tx - 6.0).max(20.0);
                        let clip = ui.painter().with_clip_rect(egui::Rect::from_min_max(egui::pos2(tx, rect.top()), egui::pos2(tx + maxw, rect.bottom())));
                        clip.text(egui::pos2(tx, rect.center().y - 9.0), egui::Align2::LEFT_CENTER, &r.title, egui::FontId::proportional(14.5), if sel && !comfy { app.accent() } else { v.strong_text_color() });
                        clip.text(egui::pos2(tx, rect.center().y + 10.0), egui::Align2::LEFT_CENTER, &r.sub, egui::FontId::proportional(12.5), v.weak_text_color());
                    }
                    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                    let resp = if collapsed { resp.on_hover_text(&r.title) } else { resp };
                    if resp.clicked() {
                        open = Some(r.page.clone());
                    }
                }
            });
        });
        if let Some(p) = open {
            app.navigate(p);
        }
        ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
            ram_card(app, ui, collapsed);
            let jobs: Vec<super::jobs::JobInfo> = app.jobs.active.lock().unwrap().values().cloned().collect();
            if let Some(j) = jobs.first() {
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.spinner();
                    if !collapsed {
                        ui.add(egui::Label::new(RichText::new(&j.label).small().weak()).truncate());
                    }
                });
            }
        });
    });
}

fn app_menu(app: &mut AquaApp, ui: &mut Ui) {
    ui.menu_button(RichText::new("…").size(14.0).color(ui.visuals().weak_text_color()), |ui| {
        if ui.button("Settings   (Ctrl+,)").clicked() {
            app.navigate(Page::Settings);
            ui.close();
        }
        if ui.button("Now Playing").clicked() {
            app.navigate(Page::NowPlaying);
            ui.close();
        }
        for (label, page) in [("Queue", Page::Queue), ("Playlist Transfer", Page::Transfer)] {
            if ui.button(label).clicked() {
                app.navigate(page);
                ui.close();
            }
        }
        if app.cfg.active("mini_player") && ui.button("Mini-player").clicked() {
            app.do_action(crate::shortcuts::Action::ToggleMiniPlayer, &ui.ctx().clone());
            ui.close();
        }
        if ui.button("Sync library now").clicked() {
            app.sync_now(ProviderKind::Spotify, false);
            ui.close();
        }
        ui.separator();
        ui.label(RichText::new("Layout").small().weak());
        for (m, l) in [(crate::config::LayoutMode::Auto, "Auto (follow window width)"), (crate::config::LayoutMode::Landscape, "Landscape"), (crate::config::LayoutMode::Portrait, "Portrait")] {
            if ui.radio(app.cfg.general.layout_mode == m, l).clicked() {
                app.set_layout_mode(m, ui.ctx());
                ui.close();
            }
        }
        let sc = app.cfg.shortcuts.get("toggle_essential").cloned().unwrap_or_default();
        if ui.button(if sc.is_empty() { "Essential Mode".to_string() } else { format!("Essential Mode   {sc}") }).clicked() {
            let ctx = ui.ctx().clone();
            app.enter_essential(&ctx, true);
            ui.close();
        }
        ui.separator();
        if ui.button("Disable all visual customizations").clicked() {
            app.cfg.disable_all_visual();
            app.mark_dirty();
            ui.close();
        }
        if ui.button("Quit").clicked() {
            let _ = app.ui_tx.send(crate::winint::UiCmd::Quit);
            ui.close();
        }
    })
    .response
    .on_hover_text("Menu");
}

/// Compact, always-visible RAM card (opens the Performance dashboard).
fn ram_card(app: &mut AquaApp, ui: &mut Ui, collapsed: bool) {
    let mb = app.monitor.current_mb();
    let target = app.cfg.perf.ram_target_mb as f32;
    let (state, col) = match app.pressure {
        crate::perf::Pressure::Normal => ("", app.accent()),
        crate::perf::Pressure::Elevated => ("Saving memory", widgets::impact_color(crate::features::Impact::High)),
        crate::perf::Pressure::Over => ("Over target", widgets::impact_color(crate::features::Impact::VeryHigh)),
    };
    let v = ui.visuals().clone();
    let w = ui.available_width();
    let h = if collapsed { 44.0 } else { 66.0 };
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, h), egui::Sense::click());
    let p = ui.painter();
    let fill = if resp.hovered() { v.widgets.inactive.bg_fill } else { v.faint_bg_color };
    p.rect(rect, 12, fill, egui::Stroke::new(1.0, v.widgets.noninteractive.bg_stroke.color), egui::StrokeKind::Inside);
    let inner = rect.shrink2(egui::vec2(if collapsed { 8.0 } else { 14.0 }, 10.0));
    if collapsed {
        p.text(inner.center_top(), egui::Align2::CENTER_TOP, format!("{mb:.0}"), egui::FontId::proportional(12.0), v.text_color());
    } else {
        p.text(inner.left_top(), egui::Align2::LEFT_TOP, "▣", egui::FontId::proportional(15.0), v.text_color());
        p.text(inner.left_top() + egui::vec2(24.0, 0.0), egui::Align2::LEFT_TOP, "RAM Usage", egui::FontId::proportional(13.5), v.strong_text_color());
        let sub = if state.is_empty() { format!("{mb:.0} MB / {target:.0} MB") } else { format!("{mb:.0} / {target:.0} MB · {state}") };
        p.text(inner.left_top() + egui::vec2(24.0, 19.0), egui::Align2::LEFT_TOP, sub, egui::FontId::proportional(12.0), if state.is_empty() { v.weak_text_color() } else { col });
        p.text(inner.right_top() + egui::vec2(0.0, 6.0), egui::Align2::RIGHT_TOP, "›", egui::FontId::proportional(16.0), v.weak_text_color());
    }
    let bar = egui::Rect::from_min_size(egui::pos2(inner.left(), inner.bottom() - 6.0), egui::vec2(inner.width(), 6.0));
    p.rect_filled(bar, 3, v.widgets.inactive.bg_fill);
    let mut f = bar;
    f.set_width(inner.width() * (mb / target.max(1.0)).clamp(0.02, 1.0));
    p.rect_filled(f, 3, col);
    if resp
        .on_hover_text(format!("Private memory {mb:.0} MB of the {target:.0} MB target. Click for the Performance dashboard."))
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
    {
        app.settings.category = crate::features::Category::Performance;
        app.navigate(Page::Settings);
    }
}

// ---------------------------------------------------------------------------
// Top bar

fn circle_button(ui: &mut Ui, text: &str, enabled: bool, tip: &str) -> bool {
    let comfy = widgets::chrome(ui).comfy;
    // Comfy: square buttons with rounded corners on the elevated colour
    let fill = if comfy { ui.visuals().widgets.inactive.bg_fill } else { ui.visuals().faint_bg_color };
    let b = egui::Button::new(RichText::new(text).size(17.0)).fill(fill).corner_radius(if comfy { 8 } else { 18 }).min_size(egui::vec2(36.0, 36.0));
    ui.add_enabled(enabled, b).on_hover_text(tip).clicked()
}

fn top_bar(app: &mut AquaApp, ui: &mut Ui) {
    ui.horizontal_centered(|ui| {
        if circle_button(ui, "‹", !app.back.is_empty(), "Back") {
            app.go_back();
        }
        if circle_button(ui, "›", !app.forward.is_empty(), "Forward") {
            app.go_forward();
        }
        // centred search pill with a filter button at its right end
        let avail = ui.available_width();
        let w = (avail - 40.0).clamp(240.0, 600.0);
        ui.add_space(((avail - w) / 2.0 - 40.0).max(12.0));
        search_pill(app, ui, w, "Search for songs, artists, albums, playlists…");
        if app.search.pending > 0 {
            ui.spinner();
        }
        // a new release: a quiet pointer to Settings › General › Updates
        if let Some(v) = app.updater.available_version() {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let b = egui::Button::new(RichText::new(format!("Update to {v}")).size(12.5).color(app.accent())).corner_radius(14);
                if ui.add(b).on_hover_text("A new Aqua Glass release is available").clicked() {
                    app.settings.category = crate::features::Category::General;
                    app.navigate(Page::Settings);
                }
            });
        }
    });
}

/// The search field (pill with the service-filter button), `w` wide. Shared by the
/// landscape top bar and the portrait Search page; Enter runs the search.
pub(super) fn search_pill(app: &mut AquaApp, ui: &mut Ui, w: f32, hint: &str) {
    let v = ui.visuals().clone();
    let mut submit = false;
    egui::Frame::new().fill(v.faint_bg_color).stroke(egui::Stroke::new(1.0, v.widgets.noninteractive.bg_stroke.color)).corner_radius(20).inner_margin(egui::Margin { left: 14, right: 6, top: 4, bottom: 4 }).show(ui, |ui| {
        ui.set_width(w - 20.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new(icon::SEARCH()).size(15.0).color(v.text_color()));
            // leave room for the icon, the filter button and the clear button
            let te = ui.add(egui::TextEdit::singleline(&mut app.top_search).frame(egui::Frame::NONE).hint_text(hint).desired_width((w - 110.0).max(60.0)).vertical_align(egui::Align::Center));
            if app.search.focus {
                te.request_focus();
                app.search.focus = false;
            }
            submit = te.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                filter_menu(app, ui);
                if !app.top_search.is_empty() {
                    // vector ✕ (no font dependency)
                    let (rect, r) = ui.allocate_exact_size(egui::vec2(22.0, 22.0), egui::Sense::click());
                    let c = if r.hovered() { v.text_color() } else { v.weak_text_color() };
                    let (m, s) = (rect.center(), 4.5);
                    let st = egui::Stroke::new(1.5, c);
                    ui.painter().line_segment([m + egui::vec2(-s, -s), m + egui::vec2(s, s)], st);
                    ui.painter().line_segment([m + egui::vec2(-s, s), m + egui::vec2(s, -s)], st);
                    if r.on_hover_text("Clear").on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        app.top_search.clear();
                        app.search.focus = true;
                    }
                }
            });
        });
    });
    if submit && !app.top_search.trim().is_empty() {
        app.search.query = app.top_search.clone();
        app.navigate(Page::Search);
        app.run_search();
    }
}

/// Search scope / service filter + account status, behind the pill's filter button.
fn filter_menu(app: &mut AquaApp, ui: &mut Ui) {
    let active = app.filter != Filter::All;
    let c = if active { app.accent() } else { ui.visuals().text_color() };
    ui.menu_button(RichText::new("⚙").size(14.0).color(c), |ui| {
        ui.label(RichText::new("Search and browse").strong());
        let mut f = app.filter;
        ui.radio_value(&mut f, Filter::All, "All services");
        for p in [ProviderKind::Spotify, ProviderKind::Local] {
            if app.provider_enabled(p) {
                ui.radio_value(&mut f, Filter::Only(p), p.label());
            }
        }
        if f != app.filter {
            app.filter = f;
            if app.page == Page::Search && !app.search.query.is_empty() {
                app.run_search();
            }
        }
        ui.separator();
        ui.label(RichText::new("Accounts").strong());
        if app.cfg.services.spotify_enabled {
            let s = match &app.state.spotify {
                crate::audio::engine::SpotifyStatus::Ready => "Spotify — library + Premium playback ready".to_string(),
                crate::audio::engine::SpotifyStatus::Unavailable(e) => format!("Spotify — playback unavailable: {e}"),
                _ => format!("Spotify — {}", app.sp_status),
            };
            ui.label(RichText::new(s).size(12.0));
        }
        if ui.button("Music services settings…").clicked() {
            app.settings.category = crate::features::Category::Services;
            app.navigate(Page::Settings);
            ui.close();
        }
    })
    .response
    .on_hover_text("Filter by service · accounts");
}

// ---------------------------------------------------------------------------
// Bottom player

/// Underline a clickable label on hover and show the hand cursor.
fn link_hover(ui: &Ui, r: egui::Response) -> egui::Response {
    if r.hovered() {
        let y = r.rect.bottom() - 1.0;
        ui.painter().hline(r.rect.x_range(), y, egui::Stroke::new(1.0, ui.visuals().text_color()));
    }
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn icon_btn(ui: &mut Ui, text: &str, size: f32, color: Color32, tip: &str) -> bool {
    ui.add(egui::Button::new(RichText::new(text).size(size).color(color)).frame(false).min_size(egui::vec2(30.0, 30.0))).on_hover_text(tip).clicked()
}

fn player_bar(app: &mut AquaApp, ui: &mut Ui) {
    let st = app.state.clone();
    let chrome = widgets::chrome(ui);
    let pos = app.engine.position_ms();
    let dur = st.duration_ms;
    let accent = app.accent();
    let full_w = ui.available_width();
    let side_w = (full_w * 0.27).clamp(220.0, 380.0);
    let center_w = (full_w - side_w * 2.0).max(260.0);
    let h = ui.available_height();
    let v = ui.visuals().clone();
    ui.horizontal(|ui| {
        // ---- left: artwork, title, artist, like
        ui.allocate_ui_with_layout(egui::vec2(side_w, h), egui::Layout::left_to_right(egui::Align::Center), |ui| {
            let art = (h - 6.0).clamp(40.0, 64.0);
            if let Some(t) = &st.current {
                let tex = app.artwork.lock().unwrap().get(&t.artwork_url, Kind::Thumb);
                if widgets::artwork(ui, tex.as_ref(), art, 6).on_hover_text("Now Playing").clicked() {
                    app.navigate(Page::NowPlaying);
                }
                ui.add_space(8.0);
                ui.vertical(|ui| {
                    ui.add_space(((h - 42.0) / 2.0).max(0.0));
                    ui.set_max_width(side_w - art - 70.0);
                    let has_album = !t.album_id.is_empty() && !t.album.is_empty() && t.provider != ProviderKind::YouTube;
                    let title = ui.add(egui::Label::new(RichText::new(&t.title).size(15.0).strong()).truncate().sense(egui::Sense::click()));
                    let title = if has_album { link_hover(ui, title).on_hover_text(format!("Go to album: {}", t.album)) } else { title };
                    if title.clicked() {
                        let t = t.clone();
                        app.open_album_of(&t);
                    }
                    // each artist is its own link
                    let mut go_artist = None;
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        for (i, a) in t.artists.iter().enumerate() {
                            if i > 0 {
                                ui.label(RichText::new(", ").size(12.5).color(v.weak_text_color()));
                            }
                            let r = ui.add(egui::Label::new(RichText::new(a).size(12.5).color(v.weak_text_color())).truncate().sense(egui::Sense::click()));
                            if link_hover(ui, r).on_hover_text(format!("Go to artist: {a}")).clicked() {
                                go_artist = Some(i);
                            }
                        }
                    });
                    if let Some(i) = go_artist {
                        let t = t.clone();
                        app.open_artist_of(&t, i);
                    }
                });
                if t.provider != ProviderKind::Local {
                    let liked = app.is_liked(t);
                    let heart = chrome.heart.unwrap_or(accent);
                    if icon_btn(ui, if liked { "♥" } else { "♡" }, 17.0, if liked { heart } else { v.weak_text_color() }, if liked { "Liked" } else { "Like" }) && !liked {
                        let t = t.clone();
                        app.like(&t);
                    }
                }
            } else {
                widgets::artwork(ui, None, art, 6);
                ui.add_space(8.0);
                ui.label(RichText::new("Nothing playing").color(v.weak_text_color()));
            }
        });
        // ---- centre: controls + progress
        ui.allocate_ui_with_layout(egui::vec2(center_w, h), egui::Layout::top_down(egui::Align::Center), |ui| {
            ui.add_space(((h - if chrome.comfy { 40.0 } else { 66.0 }) / 2.0).max(0.0));
            ui.horizontal(|ui| {
                let w = 4.0 * (32.0 + ui.spacing().item_spacing.x) + 40.0;
                ui.add_space(((ui.available_width() - w) / 2.0).max(0.0));
                if widgets::transport_button(ui, widgets::Transport::Shuffle, 16.0, if st.shuffle { accent } else { v.text_color() }, "Shuffle") {
                    app.engine.send(Cmd::SetShuffle(!st.shuffle));
                    app.cfg.playback.shuffle = !st.shuffle;
                    app.mark_dirty();
                }
                if widgets::transport_button(ui, widgets::Transport::Prev, 15.0, v.strong_text_color(), "Previous") {
                    app.engine.send(Cmd::Prev);
                }
                // play/pause: white in the panel layout, seafoam in the classic one
                let panels = ui.ctx().data(|d| d.get_temp::<bool>(egui::Id::new("aqua-panels"))).unwrap_or(false);
                let fill = if panels { v.strong_text_color() } else { accent };
                if widgets::play_button(ui, st.playing, fill, v.extreme_bg_color, "Play / Pause (Space)") {
                    app.engine.send(Cmd::Toggle);
                }
                if widgets::transport_button(ui, widgets::Transport::Next, 15.0, v.strong_text_color(), "Next") {
                    app.engine.send(Cmd::Next);
                }
                let (ri, rc) = match st.repeat {
                    RepeatMode::Off => (widgets::Transport::Repeat, v.text_color()),
                    RepeatMode::All => (widgets::Transport::Repeat, accent),
                    RepeatMode::One => (widgets::Transport::RepeatOne, accent),
                };
                if widgets::transport_button(ui, ri, 16.0, rc, "Repeat: off / all / one") {
                    let r = match st.repeat {
                        RepeatMode::Off => RepeatMode::All,
                        RepeatMode::All => RepeatMode::One,
                        RepeatMode::One => RepeatMode::Off,
                    };
                    app.engine.send(Cmd::SetRepeat(r));
                    app.cfg.playback.repeat = r;
                    app.mark_dirty();
                }
            });
            // Comfy: the progress bar runs along the bar's bottom edge (`comfy_progress`)
            if !chrome.comfy {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(fmt_ms(pos)).size(11.5).color(v.weak_text_color()));
                    let mut p = pos as f32;
                    ui.spacing_mut().slider_width = (ui.available_width() - 48.0).max(60.0);
                    let r = ui.add_enabled(dur > 0, egui::Slider::new(&mut p, 0.0..=(dur.max(1) as f32)).show_value(false).trailing_fill(true));
                    if r.drag_stopped() || (r.clicked() && !r.dragged()) {
                        app.engine.send(Cmd::Seek(p as u64));
                    }
                    ui.label(RichText::new(fmt_ms(dur)).size(11.5).color(v.weak_text_color()));
                });
            }
            if let Some(e) = &st.error {
                ui.add(egui::Label::new(RichText::new(e).size(10.5).color(Color32::from_rgb(248, 113, 113))).truncate());
            }
        });
        // ---- right: queue, lyrics, device, volume, mini-player, expand
        ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), h), egui::Layout::right_to_left(egui::Align::Center), |ui| {
            // frameless icon buttons (incl. dropdowns), as in the reference
            let wv = &mut ui.visuals_mut().widgets;
            wv.inactive.weak_bg_fill = Color32::TRANSPARENT;
            wv.inactive.bg_fill = Color32::TRANSPARENT;
            wv.inactive.bg_stroke = egui::Stroke::NONE;
            if icon_btn(ui, "⛶", 15.0, v.text_color(), "Now Playing") {
                if app.page == Page::NowPlaying {
                    app.go_back();
                } else {
                    app.navigate(Page::NowPlaying);
                }
            }
            if app.cfg.active("quick_settings") {
                ui.menu_button(RichText::new(icon::QUICK()).size(13.0), |ui| super::browse::quick_settings(app, ui)).response.on_hover_text("Quick settings");
            }
            if app.cfg.active("mini_player") && icon_btn(ui, icon::MINI(), 14.0, v.text_color(), "Mini-player") {
                app.do_action(crate::shortcuts::Action::ToggleMiniPlayer, &ui.ctx().clone());
            }
            if let Some(ch) = widgets::volume_control(ui, st.volume, st.muted, 100.0) {
                app.apply_volume(ch);
            }
            device_menu(app, ui);
            let rp = app.cfg.general.right_panel;
            let tog = |app: &mut AquaApp, which: RightPanel| {
                app.cfg.general.right_panel = if app.cfg.general.right_panel == which { RightPanel::Closed } else { which };
                app.mark_dirty();
            };
            if app.cfg.active("lyrics") && icon_btn(ui, icon::LYRICS(), 14.0, if rp == RightPanel::Lyrics { accent } else { v.text_color() }, "Lyrics") {
                tog(app, RightPanel::Lyrics);
            }
            let qc = if matches!(rp, RightPanel::Queue | RightPanel::Radio) { accent } else { v.text_color() };
            if icon_btn(ui, "☰", 15.0, qc, "Queue & Discovery Radio") {
                tog(app, RightPanel::Queue);
            }
            if app.cfg.active("vis_in_bar") && ui.available_width() > 110.0 {
                if let Some((bars, _)) = app.vis_data().filter(|(b, _)| !b.is_empty()) {
                    let bars = bars.to_vec();
                    let (rect, _) = ui.allocate_exact_size(egui::vec2(70.0, 22.0), egui::Sense::hover());
                    let n = bars.len().min(18).max(1);
                    let w = rect.width() / n as f32;
                    for i in 0..n {
                        let hh = (bars[i * bars.len() / n] * rect.height()).max(1.0);
                        ui.painter().rect_filled(egui::Rect::from_min_max(egui::pos2(rect.left() + i as f32 * w, rect.bottom() - hh), egui::pos2(rect.left() + (i as f32 + 0.75) * w, rect.bottom())), 1, accent);
                    }
                }
            }
        });
    });
}

/// Comfy player bar: a full-width progress strip along the bottom edge of the bar
/// (played part in the progress colour over a translucent accent track), with the
/// elapsed / total times in the two corners above it. Click or drag to seek.
fn comfy_progress(app: &mut AquaApp, ui: &mut Ui, bar: egui::Rect) {
    let chrome = widgets::chrome(ui);
    let accent = app.accent();
    let fg = chrome.progress.unwrap_or(accent);
    let pos = app.engine.position_ms();
    let dur = app.state.duration_ms;
    let hit = egui::Rect::from_min_max(egui::pos2(bar.left(), bar.bottom() - 12.0), bar.right_bottom());
    let resp = ui.interact(hit, egui::Id::new("comfy-seek"), if dur > 0 { egui::Sense::click_and_drag() } else { egui::Sense::hover() });
    let hot = dur > 0 && (resp.hovered() || resp.dragged());
    let h = if hot { 8.0 } else { 5.0 };
    let strip = egui::Rect::from_min_max(egui::pos2(bar.left(), bar.bottom() - h), bar.right_bottom());
    let at = |x: f32| ((x - strip.left()) / strip.width().max(1.0)).clamp(0.0, 1.0);
    let mut frac = if dur > 0 { pos as f32 / dur as f32 } else { 0.0 };
    if resp.dragged() {
        if let Some(p) = resp.interact_pointer_pos() {
            frac = at(p.x);
        }
    }
    if resp.drag_stopped() || resp.clicked() {
        if let Some(p) = resp.interact_pointer_pos() {
            frac = at(p.x);
            app.engine.send(Cmd::Seek((frac as f64 * dur as f64) as u64));
        }
    }
    let p = ui.painter();
    p.rect_filled(strip, 0, accent.gamma_multiply(0.5));
    let played = egui::Rect::from_min_max(strip.min, egui::pos2(strip.left() + strip.width() * frac.clamp(0.0, 1.0), strip.bottom()));
    p.rect_filled(played, 0, fg);
    let v = ui.visuals();
    let font = egui::FontId::proportional(11.0);
    let shown = if resp.dragged() { (frac as f64 * dur as f64) as u64 } else { pos };
    p.text(egui::pos2(bar.left() + 10.0, strip.top() - 3.0), egui::Align2::LEFT_BOTTOM, fmt_ms(shown), font.clone(), v.weak_text_color());
    p.text(egui::pos2(bar.right() - 10.0, strip.top() - 3.0), egui::Align2::RIGHT_BOTTOM, fmt_ms(dur), font, v.weak_text_color());
    if dur > 0 {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    }
}

fn device_menu(app: &mut AquaApp, ui: &mut Ui) {
    ui.menu_button(RichText::new("🖵").size(14.0), |ui| {
        ui.label(RichText::new("Output device").strong());
        let devs = app.settings.devices.get_or_insert_with(crate::audio::output::list_devices).clone();
        if ui.selectable_label(app.cfg.audio.device.is_empty(), "System default").clicked() {
            app.cfg.audio.device.clear();
            app.mark_dirty();
            ui.close();
        }
        for d in devs {
            if ui.selectable_label(app.cfg.audio.device == d, &d).clicked() {
                app.cfg.audio.device = d;
                app.mark_dirty();
                ui.close();
            }
        }
        if ui.small_button("Refresh list").clicked() {
            app.settings.devices = None;
        }
    })
    .response
    .on_hover_text("Output device");
}

// ---------------------------------------------------------------------------
// Right panel

/// Pill-style segmented control.
fn segmented(ui: &mut Ui, cur: &mut RightPanel, items: &[(RightPanel, &str)], accent: Color32) {
    let v = ui.visuals().clone();
    let w = ui.available_width() - 30.0;
    let (rect, _) = ui.allocate_exact_size(egui::vec2(w, 38.0), egui::Sense::hover());
    ui.painter().rect_filled(rect, 19, v.extreme_bg_color.gamma_multiply(0.6));
    let seg = rect.width() / items.len() as f32;
    for (i, (val, label)) in items.iter().enumerate() {
        let r = egui::Rect::from_min_size(rect.min + egui::vec2(seg * i as f32, 0.0), egui::vec2(seg, 38.0)).shrink(3.0);
        let resp = ui.interact(r, ui.id().with(("seg", i)), egui::Sense::click());
        let sel = *cur == *val || (*val == RightPanel::Queue && *cur == RightPanel::Info);
        if sel {
            ui.painter().rect(r, 16, accent.gamma_multiply(0.22), egui::Stroke::new(1.0, accent.gamma_multiply(0.6)), egui::StrokeKind::Inside);
        } else if resp.hovered() {
            ui.painter().rect_filled(r, 16, v.widgets.inactive.bg_fill.gamma_multiply(0.6));
        }
        ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, *label, egui::FontId::proportional(14.0), if sel { v.strong_text_color() } else { v.text_color() });
        if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            *cur = *val;
        }
    }
}

fn right_panel(app: &mut AquaApp, ui: &mut Ui) {
    let accent = app.accent();
    ui.horizontal(|ui| {
        let mut rp = app.cfg.general.right_panel;
        let mut items = vec![(RightPanel::Queue, "Queue"), (RightPanel::Radio, "Discovery Radio")];
        if app.cfg.active("lyrics") {
            items.push((RightPanel::Lyrics, "Lyrics"));
        }
        segmented(ui, &mut rp, &items, accent);
        if ui.add(egui::Button::new(RichText::new("✖").size(12.0).color(ui.visuals().weak_text_color())).frame(false)).on_hover_text("Close panel").clicked() {
            rp = RightPanel::Closed;
        }
        if rp != app.cfg.general.right_panel {
            app.cfg.general.right_panel = rp;
            app.mark_dirty();
        }
    });
    ui.add_space(10.0);
    match app.cfg.general.right_panel {
        RightPanel::Queue | RightPanel::Info => queue_tab(app, ui),
        RightPanel::Radio => radio_tab(app, ui),
        RightPanel::Lyrics => super::pages::lyrics_panel(app, ui, false),
        RightPanel::Closed => {}
    }
}

/// Discovery Strength slider (shared by Settings, Discover, the radio panel and portrait).
pub fn strength_slider(app: &mut AquaApp, ui: &mut Ui) {
    let mut v = app.cfg.radio.strength_pct() as u32;
    ui.horizontal(|ui| {
        ui.label("Discovery Strength");
        let r = ui.add(egui::Slider::new(&mut v, 0..=100).step_by(5.0).suffix(" %"));
        if r.changed() {
            app.cfg.radio.discovery_strength = Some(v as u8);
            app.mark_dirty();
        }
    });
    ui.label(RichText::new(aqua_core::prefs::strength_label(v as u8)).size(11.5).color(ui.visuals().weak_text_color()));
}

/// Discovery Radio status + controls (shared by the right panel, Now Playing and Discover).
pub fn radio_controls(app: &mut AquaApp, ui: &mut Ui) {
    if app.radio.is_none() {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Discovery Radio is off").color(ui.visuals().weak_text_color()));
            if ui.small_button("Turn on").clicked() {
                app.request_toggle("similarity_radio", true);
            }
        });
        return;
    }
    let st = app.radio_status().unwrap_or_default();
    let accent = app.accent();
    ui.horizontal(|ui| {
        let mut on = st.active;
        if widgets::switch(ui, &mut on).on_hover_text("Radio on/off for this session").changed() {
            if on {
                if let Some(t) = app.state.current.clone() {
                    app.radio_send(crate::radio::Msg::Start(t));
                }
            } else {
                app.radio_send(crate::radio::Msg::Stop);
            }
        }
        if st.active {
            ui.label(RichText::new(format!("{} Discovery Radio", icon::RADIO())).size(12.5).color(accent));
            if st.fetching {
                ui.spinner().on_hover_text("Finding recommendations…");
            }
        } else {
            ui.label(RichText::new("Discovery Radio").size(12.5).color(ui.visuals().weak_text_color()));
        }
    });
    if st.active {
        if let Some(s) = &st.original_seed {
            ui.label(RichText::new(format!("Started from {} — {}", s.artist_line(), s.title)).size(11.5).color(ui.visuals().weak_text_color()));
        }
        if let (Some(s), Some(o)) = (&st.seed, &st.original_seed) {
            if s.key() != o.key() && !app.cfg.on("radio_stay_close") {
                ui.label(RichText::new(format!("Now also following {} — {}", s.artist_line(), s.title)).size(11.0).color(ui.visuals().weak_text_color()));
            }
        }
        if !st.source.is_empty() {
            ui.add(egui::Label::new(RichText::new(format!("Source: {}", st.source)).size(11.0).color(ui.visuals().weak_text_color())).wrap());
        }
        if let Some(e) = &st.error {
            ui.add(egui::Label::new(RichText::new(e).size(11.5).color(widgets::impact_color(crate::features::Impact::High))).wrap());
        } else if let Some(m) = &st.message {
            ui.add(egui::Label::new(RichText::new(m).size(11.5).color(ui.visuals().weak_text_color())).wrap());
        }
    }
    strength_slider(app, ui);
    ui.horizontal_wrapped(|ui| {
        if ui.add_enabled(st.active && !st.fetching, egui::Button::new("⟳ Regenerate")).on_hover_text("Replace the upcoming recommendations with a fresh set").clicked() {
            app.radio_send(crate::radio::Msg::Refresh);
        }
        if let Some(t) = app.state.current.clone() {
            if ui.button(format!("{} Explore from this song", icon::RADIO())).on_hover_text("Re-seed the radio from the song playing now").clicked() {
                app.radio_send(crate::radio::Msg::MoreLike(t));
            }
        }
    });
    ui.horizontal(|ui| {
        let mut close = app.cfg.on("radio_stay_close");
        if widgets::switch(ui, &mut close).changed() {
            app.set_feature("radio_stay_close", close);
        }
        ui.label(RichText::new("Stay close to original").size(12.5));
    });
}

/// Right-click menu of a queued recommendation: why, like, dismiss, explore.
pub fn recommendation_menu(app: &mut AquaApp, ui: &mut Ui, t: &crate::model::Track, i: usize, cmd: &mut Option<Cmd>) {
    ui.set_max_width(380.0);
    match app.radio_reason(t) {
        Some(r) => {
            ui.label(RichText::new("Why this song").strong().size(12.0));
            ui.add(egui::Label::new(RichText::new(r).size(11.5)).wrap());
        }
        None => {
            ui.label(RichText::new("Recommended by Discovery Radio").size(11.5));
        }
    }
    ui.separator();
    if t.provider != ProviderKind::Local && !app.is_liked(t) && ui.button(format!("{} Like", icon::HEART())).clicked() {
        let t = t.clone();
        app.like(&t);
        ui.close();
    }
    if ui.button("🚫 Not interested").on_hover_text("Remove it and recommend it (and, after repeats, the artist) less").clicked() {
        *cmd = Some(Cmd::Remove(i));
        app.radio_send(crate::radio::Msg::Dismissed(t.clone()));
        ui.close();
    }
    if ui.button(format!("{} Explore: more like this", icon::RADIO())).on_hover_text("Re-seed the radio from this song").clicked() {
        app.radio_send(crate::radio::Msg::MoreLike(t.clone()));
        ui.close();
    }
}

/// Small accent marker shown on recommended tracks (hover: why).
pub fn recommendation_badge(app: &AquaApp, ui: &mut Ui, t: &crate::model::Track) {
    let accent = app.accent();
    let r = ui.label(RichText::new(icon::RADIO()).size(11.0).color(accent));
    let why = app.radio_reason(t).unwrap_or_else(|| "Recommended by Discovery Radio".into());
    let actions = if t.provider == ProviderKind::Local { "Not interested · Explore" } else { "Like · Not interested · Explore" };
    r.on_hover_text(format!("{why}\n\nRight-click for {actions}"));
}

fn section_label(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).size(16.0).strong());
    ui.add_space(4.0);
}

fn queue_tab(app: &mut AquaApp, ui: &mut Ui) {
    let st = app.state.clone();
    let accent = app.accent();
    let mut cmd = None;
    if let Some(t) = &st.current {
        section_label(ui, "Now Playing");
        ui.horizontal(|ui| {
            let tex = app.artwork.lock().unwrap().get(&t.artwork_url, Kind::Thumb);
            widgets::artwork(ui, tex.as_ref(), 60.0, 6);
            ui.vertical(|ui| {
                ui.set_max_width(ui.available_width() - 34.0);
                ui.add(egui::Label::new(RichText::new(&t.title).size(14.5).strong()).truncate());
                let weak = ui.visuals().weak_text_color();
                super::pages::artist_links(app, ui, t, 12.5, weak);
            });
            if t.provider != ProviderKind::Local {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let liked = app.is_liked(t);
                    if icon_btn(ui, if liked { "♥" } else { "♡" }, 17.0, if liked { accent } else { ui.visuals().text_color() }, "Like") && !liked {
                        let t = t.clone();
                        app.like(&t);
                    }
                });
            }
        });
        ui.add_space(6.0);
        ui.separator();
    }
    let pos = st.queue_pos.map(|p| p + 1).unwrap_or(0);
    let upcoming: Vec<(usize, &crate::model::Track, bool)> = st.queue.iter().enumerate().skip(pos).map(|(i, t)| (i, t, st.is_radio(i))).collect();
    ui.horizontal(|ui| {
        ui.label(RichText::new(format!("Up Next ({})", upcoming.len())).size(16.0).strong());
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let rc = if st.repeat != RepeatMode::Off { accent } else { ui.visuals().text_color() };
            if icon_btn(ui, icon::REPEAT(), 14.0, rc, "Repeat") {
                let r = match st.repeat {
                    RepeatMode::Off => RepeatMode::All,
                    RepeatMode::All => RepeatMode::One,
                    RepeatMode::One => RepeatMode::Off,
                };
                app.engine.send(Cmd::SetRepeat(r));
            }
            if icon_btn(ui, icon::SHUFFLE(), 14.0, if st.shuffle { accent } else { ui.visuals().text_color() }, "Shuffle") {
                app.engine.send(Cmd::SetShuffle(!st.shuffle));
            }
        });
    });
    egui::ScrollArea::vertical().id_salt("rp_queue").auto_shrink([false, false]).show(ui, |ui| {
        let mut shown_radio_header = false;
        for (i, t, radio) in upcoming.iter().take(200) {
            if *radio && !shown_radio_header {
                shown_radio_header = true;
                ui.add_space(6.0);
                ui.label(RichText::new(format!("{} Discovery Radio recommendations", icon::RADIO())).size(12.5).color(accent));
            }
            queue_row(app, ui, t, *i, *radio, &mut cmd);
        }
        if upcoming.is_empty() {
            ui.label(RichText::new("Nothing queued. Play a song from search to start Discovery Radio.").size(12.5).color(ui.visuals().weak_text_color()));
        }
    });
    if let Some(c) = cmd {
        app.engine.send(c);
    }
}

fn radio_tab(app: &mut AquaApp, ui: &mut Ui) {
    radio_controls(app, ui);
    ui.add_space(8.0);
    ui.separator();
    let st = app.state.clone();
    let mut cmd = None;
    let mut save = false;
    let pos = st.queue_pos.map(|p| p + 1).unwrap_or(0);
    let recs: Vec<(usize, &crate::model::Track)> = st.queue.iter().enumerate().skip(pos).filter(|(i, _)| st.is_radio(*i)).collect();
    section_label(ui, &format!("Recommendations ({})", recs.len()));
    egui::ScrollArea::vertical().id_salt("rp_radio").auto_shrink([false, false]).max_height(ui.available_height() - 40.0).show(ui, |ui| {
        for (i, t) in &recs {
            queue_row(app, ui, t, *i, true, &mut cmd);
        }
        if recs.is_empty() {
            ui.label(RichText::new("No recommendations queued.").size(12.5).color(ui.visuals().weak_text_color()));
        }
    });
    if !st.queue.is_empty() && ui.button("Save queue as playlist").clicked() {
        save = true;
    }
    if let Some(c) = cmd {
        app.engine.send(c);
    }
    if save {
        super::browse::save_queue_as_playlist(app);
    }
}

pub(super) fn queue_row(app: &mut AquaApp, ui: &mut Ui, t: &crate::model::Track, i: usize, radio: bool, cmd: &mut Option<Cmd>) {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, 56.0), egui::Sense::click());
    let v = ui.visuals().clone();
    if resp.hovered() {
        ui.painter().rect_filled(rect, 8, v.widgets.inactive.bg_fill.gamma_multiply(0.6));
    }
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink2(egui::vec2(4.0, 4.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
    let tex = if app.cfg.active("artwork_in_lists") { app.artwork.lock().unwrap().get(&t.artwork_url, Kind::Thumb) } else { None };
    widgets::artwork(&mut child, tex.as_ref(), 46.0, 6);
    child.add_space(4.0);
    child.vertical(|ui| {
        ui.set_width((w - 120.0).max(80.0));
        ui.add(egui::Label::new(RichText::new(&t.title).size(14.0).strong()).truncate().selectable(false));
        ui.horizontal(|ui| {
            if radio {
                recommendation_badge(app, ui, t);
            }
            if t.provider != ProviderKind::Local {
                widgets::provider_badge(ui, t.provider);
            }
            super::pages::artist_links(app, ui, t, 12.0, v.weak_text_color());
        });
    });
    child.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        if resp.hovered() {
            if widgets::small_button(ui, "✖", if radio { "Remove recommendation" } else { "Remove" }).clicked() {
                *cmd = Some(Cmd::Remove(i));
                if radio {
                    app.radio_send(crate::radio::Msg::Removed(t.clone()));
                }
            }
        } else {
            ui.label(RichText::new(fmt_ms(t.duration_ms)).size(12.0).color(v.weak_text_color()));
        }
    });
    if resp.double_clicked() {
        *cmd = Some(Cmd::JumpTo(i));
    }
    if radio {
        resp.context_menu(|ui| recommendation_menu(app, ui, t, i, cmd));
    }
    let _ = PlayFrom::Other;
}
