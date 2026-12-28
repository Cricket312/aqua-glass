//! Small reusable widgets: icons, provider badges, RAM impact badges, rows.

use crate::config::ProviderKind;
use crate::features::{FeatureDef, Impact};
use crate::perf::Measurement;
use eframe::egui::{self, Color32, RichText, Ui, Vec2};

/// Icon glyphs, following the theme's icon style (solid / outline / text).
#[allow(non_snake_case)]
pub mod icon {
    use std::sync::atomic::{AtomicU8, Ordering};
    /// 0 = solid, 1 = outline, 2 = text labels. Set by the theme engine.
    pub static STYLE: AtomicU8 = AtomicU8::new(0);
    fn pick(solid: &'static str, outline: &'static str, text: &'static str) -> &'static str {
        match STYLE.load(Ordering::Relaxed) {
            1 => outline,
            2 => text,
            _ => solid,
        }
    }
    pub fn HOME() -> &'static str { pick("🏠", "☆", "Home") }
    pub fn SEARCH() -> &'static str { pick("🔍", "🔎", "Find") }
    pub fn LIBRARY() -> &'static str { pick("📚", "🗀", "Lib") }
    pub fn PLAYLIST() -> &'static str { pick("☰", "⎘", "List") }
    pub fn ARTIST() -> &'static str { pick("👤", "○", "Art") }
    pub fn ALBUM() -> &'static str { pick("💿", "○", "Alb") }
    pub fn NOW() -> &'static str { pick("🎵", "🎼", "Now") }
    pub fn QUEUE() -> &'static str { pick("⏏", "⎘", "Queue") }
    pub fn TRANSFER() -> &'static str { pick("🔃", "⟲", "Xfer") }
    pub fn SETTINGS() -> &'static str { pick("⚙", "⛭", "Settings") }
    pub fn PLAY() -> &'static str { pick("▶", "⏵", "Play") }
    pub fn PAUSE() -> &'static str { pick("⏸", "⏸", "Pause") }
    pub fn NEXT() -> &'static str { pick("⏭", "⏩", "Next") }
    pub fn PREV() -> &'static str { pick("⏮", "⏪", "Prev") }
    pub fn SHUFFLE() -> &'static str { pick("🔀", "🔀", "Shuffle") }
    pub fn REPEAT() -> &'static str { pick("🔁", "⟲", "Repeat") }
    pub fn REPEAT_ONE() -> &'static str { pick("🔂", "🔂", "Repeat 1") }
    pub fn VOL() -> &'static str { pick("🔊", "🔉", "Vol") }
    pub fn MUTE() -> &'static str { pick("🔇", "🔈", "Muted") }
    pub fn LYRICS() -> &'static str { pick("🎤", "🎼", "Lyrics") }
    pub fn MINI() -> &'static str { pick("🗗", "🖼", "Mini") }
    pub fn HEART() -> &'static str { pick("♥", "♡", "Like") }
    pub fn MORE() -> &'static str { pick("…", "…", "More") }
    pub fn QUICK() -> &'static str { pick("⚡", "⚡", "Quick") }
    pub fn SYNC() -> &'static str { pick("🔄", "⟲", "Sync") }
    pub fn EXTERNAL() -> &'static str { pick("↗", "↗", "Open") }
    pub fn RADIO() -> &'static str { pick("📻", "◎", "Radio") }
}

/// Colours and layout flags of the active window chrome (see `theme::Chrome`),
/// published by the shell each frame for widgets that have no access to the app.
#[derive(Clone, Copy, Default)]
pub struct Chrome {
    pub comfy: bool,
    pub card: Option<Color32>,
    pub heart: Option<Color32>,
    pub progress: Option<Color32>,
}

pub fn set_chrome(ctx: &egui::Context, c: Chrome) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::new("aqua-chrome"), c));
}

pub fn chrome(ui: &Ui) -> Chrome {
    ui.ctx().data(|d| d.get_temp(egui::Id::new("aqua-chrome"))).unwrap_or_default()
}

pub fn provider_color(p: ProviderKind) -> Color32 {
    match p {
        ProviderKind::Spotify => Color32::from_rgb(30, 215, 96),
        ProviderKind::YouTube => Color32::from_rgb(255, 64, 64),
        ProviderKind::Local => Color32::from_rgb(160, 170, 190),
    }
}

/// Small coloured provider tag ("SP", "LO"; "YT" only for pre-0.6 data).
pub fn provider_badge(ui: &mut Ui, p: ProviderKind) -> egui::Response {
    let c = provider_color(p);
    let font = egui::FontId::proportional(9.5);
    let galley = ui.painter().layout_no_wrap(p.short().to_string(), font, c);
    let size = galley.size() + egui::vec2(8.0, 3.0);
    // fixed-size pill, vertically centred in whatever row it sits in
    let (rect, r) = ui.allocate_exact_size(egui::vec2(size.x, size.y), egui::Sense::hover());
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        p.rect_filled(rect, 4, c.gamma_multiply(0.14));
        p.rect_stroke(rect, 4, egui::Stroke::new(1.0, c.gamma_multiply(0.55)), egui::StrokeKind::Inside);
        p.galley(rect.center() - galley.size() / 2.0, galley, c);
    }
    r.on_hover_text(p.label())
}

pub fn impact_color(i: Impact) -> Color32 {
    match i {
        Impact::Low => Color32::from_rgb(52, 211, 153),
        Impact::Moderate => Color32::from_rgb(250, 204, 21),
        Impact::High => Color32::from_rgb(251, 146, 60),
        Impact::VeryHigh => Color32::from_rgb(248, 113, 113),
    }
}

/// RAM impact badge with estimate vs. measurement made explicit.
pub fn ram_badge(ui: &mut Ui, f: &FeatureDef, m: Option<&Measurement>) {
    let (impact, text, tip) = match m {
        Some(m) if m.samples > 0 => (
            Impact::classify(m.delta_mb),
            format!("Measured: +{:.1} MB", m.delta_mb),
            format!(
                "Measured on this PC: mean increase of the private working set {:.1} MB over {} sample(s), last {}. Estimate was +{}–{} MB.",
                m.delta_mb,
                m.samples,
                crate::util::fmt_unix(m.measured_at),
                f.est_mb.0,
                f.est_mb.1
            ),
        ),
        _ => (
            f.impact,
            if f.est_mb.1 <= 0.05 { "Estimated: negligible".to_string() } else { format!("Estimated: +{}–{} MB", trim(f.est_mb.0), trim(f.est_mb.1)) },
            "Engineering estimate — not yet measured on this PC. Aqua Glass measures the real increase a few seconds after you enable the feature.".to_string(),
        ),
    };
    let c = impact_color(impact);
    ui.horizontal(|ui| {
        egui::Frame::new()
            .fill(c.gamma_multiply(0.15))
            .corner_radius(4)
            .inner_margin(egui::Margin::symmetric(5, 1))
            .show(ui, |ui| ui.label(RichText::new(format!("RAM: {}", impact.label())).small().strong().color(c)))
            .response
            .on_hover_text(tip.clone());
        ui.label(RichText::new(text).small().weak()).on_hover_text(tip);
    });
}

fn trim(v: f32) -> String {
    if v.fract() == 0.0 { format!("{}", v as i32) } else { format!("{v:.1}") }
}

/// A square artwork image or placeholder.
pub fn artwork(ui: &mut Ui, tex: Option<&egui::TextureHandle>, size: f32, rounding: u8) -> egui::Response {
    let sz = Vec2::splat(size);
    match tex {
        Some(t) => {
            let ts = t.size_vec2();
            let scale = size / ts.x.max(ts.y).max(1.0);
            let img_sz = ts * scale;
            let (rect, resp) = ui.allocate_exact_size(sz, egui::Sense::click());
            let r = egui::Rect::from_center_size(rect.center(), img_sz);
            egui::Image::new(egui::load::SizedTexture::new(t.id(), img_sz)).corner_radius(rounding).paint_at(ui, r);
            resp
        }
        None => {
            let (rect, resp) = ui.allocate_exact_size(sz, egui::Sense::click());
            let v = ui.visuals();
            ui.painter().rect_filled(rect, rounding, v.faint_bg_color);
            ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, icon::NOW(), egui::FontId::proportional((size * 0.4).min(48.0)), v.weak_text_color());
            resp
        }
    }
}

pub fn heading(ui: &mut Ui, text: &str) {
    ui.add_space(4.0);
    ui.label(RichText::new(text).heading().strong());
    ui.add_space(2.0);
}

pub fn section(ui: &mut Ui, text: &str) {
    ui.add_space(16.0);
    ui.label(RichText::new(text).strong().size(17.0).color(ui.visuals().strong_text_color()));
    ui.add_space(6.0);
}

pub fn note(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).small().weak());
}

pub fn warn(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(format!("⚠ {text}")).color(Color32::from_rgb(251, 191, 36)));
}

pub fn error(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(format!("✖ {text}")).color(Color32::from_rgb(248, 113, 113)));
}

pub fn ok(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(format!("✔ {text}")).color(Color32::from_rgb(52, 211, 153)));
}

/// Horizontal memory budget bar.
pub fn budget_bar(ui: &mut Ui, used: f32, target: f32, accent: Color32) {
    let w = ui.available_width().min(520.0);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(w, 18.0), egui::Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, 6, ui.visuals().faint_bg_color);
    let frac = (used / target.max(1.0)).clamp(0.0, 1.0);
    let c = if used > target {
        impact_color(Impact::VeryHigh)
    } else if used > target * 0.85 {
        impact_color(Impact::High)
    } else {
        accent
    };
    let mut fill = rect;
    fill.set_width(rect.width() * frac);
    p.rect_filled(fill, 6, c);
}

/// Sparkline of recent values.
pub fn sparkline(ui: &mut Ui, values: &[f32], target: f32, color: Color32) {
    let w = ui.available_width().min(520.0);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(w, 60.0), egui::Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, 4, ui.visuals().faint_bg_color.gamma_multiply(0.6));
    if values.len() < 2 {
        return;
    }
    let max = values.iter().cloned().fold(target, f32::max) * 1.1;
    let pts: Vec<egui::Pos2> = values
        .iter()
        .enumerate()
        .map(|(i, v)| egui::pos2(rect.left() + rect.width() * i as f32 / (values.len() - 1) as f32, rect.bottom() - rect.height() * v / max))
        .collect();
    let ty = rect.bottom() - rect.height() * target / max;
    p.hline(rect.x_range(), ty, egui::Stroke::new(1.0, impact_color(Impact::High).gamma_multiply(0.6)));
    p.add(egui::Shape::line(pts, egui::Stroke::new(1.5, color)));
}

pub fn small_button(ui: &mut Ui, text: &str, tip: &str) -> egui::Response {
    ui.add(egui::Button::new(text).frame(false)).on_hover_text(tip)
}

/// iOS-style toggle switch (seafoam when on).
pub fn switch(ui: &mut Ui, on: &mut bool) -> egui::Response {
    let size = egui::vec2(34.0, 18.0);
    let (rect, mut resp) = ui.allocate_exact_size(size, egui::Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::CheckBox, ui.is_enabled(), *on, ""));
    if ui.is_rect_visible(rect) {
        let t = ui.ctx().animate_bool_responsive(resp.id, *on);
        let v = ui.visuals();
        let off_bg = v.widgets.inactive.bg_fill;
        let on_bg = v.selection.bg_fill;
        let bg = lerp_color(off_bg, on_bg, t);
        let r = rect.height() / 2.0;
        ui.painter().rect(rect, r, bg, egui::Stroke::new(1.0, v.widgets.noninteractive.bg_stroke.color), egui::StrokeKind::Inside);
        let cx = egui::lerp((rect.left() + r)..=(rect.right() - r), t);
        let knob = if *on { v.extreme_bg_color } else { v.widgets.inactive.fg_stroke.color };
        ui.painter().circle_filled(egui::pos2(cx, rect.center().y), r - 3.0, knob);
    }
    resp
}

pub fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t.clamp(0.0, 1.0)) as u8;
    Color32::from_rgba_unmultiplied(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()), l(a.a(), b.a()))
}

/// Rounded content card used by settings and dashboards.
pub fn card<R>(ui: &mut Ui, title: Option<&str>, add: impl FnOnce(&mut Ui) -> R) -> R {
    let fill = ui.visuals().faint_bg_color;
    let stroke = ui.visuals().widgets.noninteractive.bg_stroke;
    let r = egui::Frame::new()
        .fill(fill)
        .stroke(egui::Stroke::new(stroke.width.min(1.0), stroke.color))
        .corner_radius(8)
        .inner_margin(egui::Margin::symmetric(14, 12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            if let Some(t) = title {
                ui.label(RichText::new(t).strong().size(15.0));
                ui.add_space(4.0);
            }
            add(ui)
        })
        .inner;
    ui.add_space(10.0);
    r
}

/// Section header with an optional "Show all" link. Returns true if the link was clicked.
pub fn section_header(ui: &mut Ui, title: &str, show_all: bool) -> bool {
    let mut clicked = false;
    ui.add_space(14.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new(title).strong().size(19.0));
        if show_all {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(12.0); // clear of the floating scroll bar
                clicked = ui.add(egui::Label::new(RichText::new("Show all").small().strong().color(ui.visuals().weak_text_color())).sense(egui::Sense::click())).on_hover_cursor(egui::CursorIcon::PointingHand).clicked();
            });
        }
    });
    ui.add_space(6.0);
    clicked
}

/// Number of cards per row and card width for the available width (≈5–6 per row).
pub fn grid_metrics(avail: f32) -> (usize, f32) {
    grid_metrics_min(avail, 140.0)
}

pub fn grid_metrics_min(avail: f32, min_w: f32) -> (usize, f32) {
    let gap = 16.0;
    let avail = avail - 18.0; // leave room for the scrollbar
    let n = ((avail + gap) / (min_w + gap)).floor().clamp(2.0, 9.0) as usize;
    let w = ((avail - gap * (n as f32 - 1.0)) / n as f32).floor();
    (n, w)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum CardShape {
    Square,
    Round,
    /// Landscape artwork (16:10), as in "Made For You".
    Wide,
}

pub struct CardOut {
    pub open: bool,
    pub play: bool,
}

/// Art-first card: artwork, name, subtitle; a subtle highlight and a seafoam play
/// button on hover/focus. No box around it, like the reference design.
pub fn media_card(ui: &mut Ui, tex: Option<&egui::TextureHandle>, title: &str, subtitle: &str, provider: Option<ProviderKind>, w: f32, shape: CardShape, accent: Color32) -> CardOut {
    let art_h = match shape {
        CardShape::Wide => (w * 0.62).round(),
        _ => w,
    };
    let h = art_h + 46.0;
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, h), egui::Sense::click());
    let hovered = resp.hovered() || resp.has_focus();
    let v = ui.visuals().clone();
    let p = ui.painter_at(rect.expand(6.0));
    let ch = chrome(ui);
    if let (true, Some(card)) = (ch.comfy, ch.card) {
        // Comfy: every card sits on its own rounded tile, a shade lighter on hover
        let fill = if hovered { lerp_color(card, v.widgets.inactive.bg_fill, 0.6) } else { card };
        p.rect_filled(rect.expand(5.0), 8, fill);
    } else if hovered {
        p.rect_filled(rect.expand(5.0), 10, v.widgets.inactive.bg_fill.gamma_multiply(0.55));
    }
    let art_rect = egui::Rect::from_min_size(rect.min, egui::vec2(w, art_h));
    let ar = if shape == CardShape::Round { (w / 2.0) as u8 } else if ch.comfy { 6 } else { 8 };
    match tex {
        Some(t) => {
            // cover-fit crop
            let ts = t.size_vec2();
            let s = (w / ts.x).max(art_h / ts.y);
            let uv = egui::Rect::from_center_size(egui::pos2(0.5, 0.5), egui::vec2((w / (ts.x * s)).min(1.0), (art_h / (ts.y * s)).min(1.0)));
            egui::Image::new(egui::load::SizedTexture::new(t.id(), art_rect.size())).uv(uv).corner_radius(ar).paint_at(ui, art_rect);
        }
        None => {
            p.rect_filled(art_rect, ar, v.widgets.inactive.bg_fill);
            p.text(art_rect.center(), egui::Align2::CENTER_CENTER, icon::NOW(), egui::FontId::proportional((art_h * 0.3).min(48.0)), v.weak_text_color());
        }
    }
    let ty = art_rect.bottom() + 7.0;
    let clip = egui::Rect::from_min_max(egui::pos2(rect.left(), ty), egui::pos2(rect.right(), rect.bottom()));
    let pc = ui.painter_at(clip);
    let title_g = ui.painter().layout_no_wrap(title.to_string(), egui::FontId::proportional(14.0), v.strong_text_color());
    pc.galley(egui::pos2(rect.left(), ty), title_g, Color32::WHITE);
    let mut sx = rect.left();
    if let Some(pk) = provider {
        let c = provider_color(pk);
        let r = egui::Rect::from_min_size(egui::pos2(sx, ty + 21.0), egui::vec2(18.0, 13.0));
        pc.rect_filled(r, 3, c.gamma_multiply(0.18));
        pc.text(r.center(), egui::Align2::CENTER_CENTER, pk.short(), egui::FontId::proportional(8.5), c);
        sx += 22.0;
    }
    let sub_g = ui.painter().layout_no_wrap(subtitle.to_string(), egui::FontId::proportional(12.0), v.weak_text_color());
    pc.galley(egui::pos2(sx, ty + 20.0), sub_g, Color32::WHITE);
    let mut play = false;
    if hovered {
        let c = art_rect.right_bottom() - egui::vec2(24.0, 24.0);
        let br = egui::Rect::from_center_size(c, egui::vec2(36.0, 36.0));
        let pr = ui.interact(br, resp.id.with("play"), egui::Sense::click());
        p.circle_filled(c, 17.0, if pr.hovered() { lerp_color(accent, Color32::WHITE, 0.15) } else { accent });
        p.text(c + egui::vec2(1.0, 0.0), egui::Align2::CENTER_CENTER, icon::PLAY(), egui::FontId::proportional(14.0), v.extreme_bg_color);
        play = pr.clicked();
    }
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    CardOut { open: resp.clicked() && !play, play: play || (resp.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))) }
}

/// Fill a rounded rectangle with a horizontal gradient (`color_at(t)`, t = 0 left .. 1 right).
pub fn gradient_rounded(p: &egui::Painter, rect: egui::Rect, radius: f32, color_at: impl Fn(f32) -> Color32) {
    let mut pts = Vec::new();
    egui::epaint::tessellator::path::rounded_rectangle(&mut pts, egui::epaint::RoundedRect::new(rect, radius));
    if pts.len() < 3 {
        return;
    }
    let mut mesh = egui::Mesh::default();
    let tx = |x: f32| ((x - rect.left()) / rect.width().max(1.0)).clamp(0.0, 1.0);
    // centre-row fan: one centre vertex per horizontal band keeps the gradient linear
    let c = rect.center();
    mesh.colored_vertex(c, color_at(0.5));
    for q in &pts {
        mesh.colored_vertex(*q, color_at(tx(q.x)));
    }
    let n = pts.len() as u32;
    for i in 0..n {
        mesh.add_triangle(0, 1 + i, 1 + (i + 1) % n);
    }
    // left/right halves: add strips through the vertical centre line for a smoother ramp
    p.add(egui::Shape::mesh(mesh));
}

/// Fill a rounded rectangle with a vertical gradient (`color_at(t)`, t = 0 top ..
/// 1 bottom). A fan from the centre interpolates a linear ramp exactly.
pub fn gradient_rounded_v(p: &egui::Painter, rect: egui::Rect, radius: f32, color_at: impl Fn(f32) -> Color32) {
    let mut pts = Vec::new();
    egui::epaint::tessellator::path::rounded_rectangle(&mut pts, egui::epaint::RoundedRect::new(rect, radius));
    if pts.len() < 3 {
        return;
    }
    let ty = |y: f32| ((y - rect.top()) / rect.height().max(1.0)).clamp(0.0, 1.0);
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(rect.center(), color_at(0.5));
    for q in &pts {
        mesh.colored_vertex(*q, color_at(ty(q.y)));
    }
    let n = pts.len() as u32;
    for i in 0..n {
        mesh.add_triangle(0, 1 + i, 1 + (i + 1) % n);
    }
    p.add(egui::Shape::mesh(mesh));
}

/// Player transport icons drawn as vector shapes, so they sit exactly in the centre
/// of their buttons (emoji glyphs each carry their own vertical offset).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Transport {
    Play,
    Pause,
    Prev,
    Next,
    Shuffle,
    Repeat,
    RepeatOne,
}

pub fn paint_transport(p: &egui::Painter, c: egui::Pos2, s: f32, kind: Transport, color: Color32) {
    use egui::{pos2, Shape, Stroke};
    let stroke = Stroke::new((s * 0.11).max(1.4), color);
    let tri = |pts: Vec<egui::Pos2>| Shape::convex_polygon(pts, color, Stroke::NONE);
    let bar = |x0: f32, x1: f32, h: f32| egui::Rect::from_min_max(pos2(x0, c.y - h / 2.0), pos2(x1, c.y + h / 2.0));
    let arrow = |tip: egui::Pos2, dir: f32| {
        // small open chevron pointing in x-direction `dir` (+1 right, -1 left)
        let a = s * 0.2;
        Shape::line(vec![pos2(tip.x - dir * a, tip.y - a), tip, pos2(tip.x - dir * a, tip.y + a)], stroke)
    };
    match kind {
        // optical centre of a triangle is right of its box centre: shift left a little
        Transport::Play => {
            p.add(tri(vec![pos2(c.x - s * 0.32, c.y - s * 0.46), pos2(c.x + s * 0.46, c.y), pos2(c.x - s * 0.32, c.y + s * 0.46)]));
        }
        Transport::Pause => {
            let (w, g, h) = (s * 0.22, s * 0.14, s * 0.84);
            p.rect_filled(bar(c.x - g - w, c.x - g, h), 1.5, color);
            p.rect_filled(bar(c.x + g, c.x + g + w, h), 1.5, color);
        }
        Transport::Next | Transport::Prev => {
            let d = if kind == Transport::Next { 1.0 } else { -1.0 };
            let h = s * 0.76;
            p.add(tri(vec![pos2(c.x - d * s * 0.42, c.y - h / 2.0), pos2(c.x + d * s * 0.2, c.y), pos2(c.x - d * s * 0.42, c.y + h / 2.0)]));
            let (a, b) = (c.x + d * s * 0.26, c.x + d * s * 0.42);
            p.rect_filled(bar(a.min(b), a.max(b), h), 1.0, color);
        }
        Transport::Shuffle => {
            let (x0, x1, yt, yb) = (c.x - s * 0.5, c.x + s * 0.48, c.y - s * 0.32, c.y + s * 0.32);
            let k = s * 0.26;
            p.add(Shape::line(vec![pos2(x0, yt), pos2(x0 + k, yt), pos2(x1 - k, yb), pos2(x1, yb)], stroke));
            p.add(Shape::line(vec![pos2(x0, yb), pos2(x0 + k, yb), pos2(x1 - k, yt), pos2(x1, yt)], stroke));
            p.add(arrow(pos2(x1, yt), 1.0));
            p.add(arrow(pos2(x1, yb), 1.0));
        }
        Transport::Repeat | Transport::RepeatOne => {
            let (x0, x1, yt, yb) = (c.x - s * 0.48, c.x + s * 0.48, c.y - s * 0.3, c.y + s * 0.3);
            // top run: left side up, across to the right with an arrow
            p.add(Shape::line(vec![pos2(x0, c.y + s * 0.05), pos2(x0, yt), pos2(x1 - s * 0.05, yt)], stroke));
            p.add(arrow(pos2(x1 - s * 0.05, yt), 1.0));
            // bottom run: right side down, across to the left with an arrow
            p.add(Shape::line(vec![pos2(x1, c.y - s * 0.05), pos2(x1, yb), pos2(x0 + s * 0.05, yb)], stroke));
            p.add(arrow(pos2(x0 + s * 0.05, yb), -1.0));
            if kind == Transport::RepeatOne {
                p.text(c, egui::Align2::CENTER_CENTER, "1", egui::FontId::proportional(s * 0.55), color);
            }
        }
    }
}

/// Frameless round icon button with a vector transport icon.
pub fn transport_button(ui: &mut Ui, kind: Transport, icon_px: f32, color: Color32, tip: &str) -> bool {
    // same height as the 40 px play button so every control shares one centre line
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(32.0, 40.0), egui::Sense::click());
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        if resp.hovered() {
            p.circle_filled(rect.center(), 16.0, ui.visuals().widgets.hovered.weak_bg_fill.gamma_multiply(0.6));
        }
        paint_transport(p, rect.center(), icon_px, kind, color);
    }
    resp.on_hover_text(tip).clicked()
}

/// The filled circular play/pause button.
pub fn play_button(ui: &mut Ui, playing: bool, fill: Color32, glyph: Color32, tip: &str) -> bool {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(40.0, 40.0), egui::Sense::click());
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let f = if resp.hovered() { fill.gamma_multiply(1.12) } else { fill };
        p.circle_filled(rect.center(), 20.0, f);
        paint_transport(p, rect.center(), 15.0, if playing { Transport::Pause } else { Transport::Play }, glyph);
    }
    resp.on_hover_text(tip).clicked()
}

/// What the user did with a [`volume_control`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum VolumeChange {
    Set(f32),
    ToggleMute,
}

/// Vector speaker icon: waves follow the level; a cross when muted.
pub fn paint_speaker(p: &egui::Painter, c: egui::Pos2, s: f32, level: f32, muted: bool, color: Color32) {
    use egui::pos2;
    let st = egui::Stroke::new((s * 0.11).max(1.2), color);
    let x0 = c.x - s * 0.45;
    // box + cone
    p.add(egui::Shape::convex_polygon(
        vec![
            pos2(x0, c.y - s * 0.16),
            pos2(x0 + s * 0.2, c.y - s * 0.16),
            pos2(x0 + s * 0.45, c.y - s * 0.38),
            pos2(x0 + s * 0.45, c.y + s * 0.38),
            pos2(x0 + s * 0.2, c.y + s * 0.16),
            pos2(x0, c.y + s * 0.16),
        ],
        color,
        egui::Stroke::NONE,
    ));
    let cx = x0 + s * 0.5;
    if muted || level <= 0.001 {
        let (a, b) = (cx + s * 0.12, cx + s * 0.42);
        p.line_segment([pos2(a, c.y - s * 0.15), pos2(b, c.y + s * 0.15)], st);
        p.line_segment([pos2(a, c.y + s * 0.15), pos2(b, c.y - s * 0.15)], st);
        return;
    }
    let waves = if level > 0.66 { 3 } else if level > 0.33 { 2 } else { 1 };
    for i in 0..waves {
        let r = s * (0.16 + 0.15 * i as f32);
        let pts: Vec<egui::Pos2> = (0..=8).map(|k| {
            let a = -0.85 + 1.7 * k as f32 / 8.0;
            pos2(cx + r * a.cos(), c.y + r * a.sin())
        }).collect();
        p.add(egui::Shape::line(pts, st));
    }
}

/// Speaker (mute toggle) + volume slider, used by every playback layout so they
/// look and behave the same. Scroll over it to adjust; the percentage shows while
/// hovering or dragging. Returns what changed; the caller applies it.
pub fn volume_control(ui: &mut Ui, volume: f32, muted: bool, slider_w: f32) -> Option<VolumeChange> {
    let mut out = None;
    let slider_w = slider_w.max(40.0);
    // fixed left-to-right row, also inside right-to-left bars (player bar)
    let size = egui::vec2(28.0 + 6.0 + slider_w + 4.0, 32.0);
    ui.allocate_ui_with_layout(size, egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let (rect, resp) = ui.allocate_exact_size(egui::vec2(28.0, 32.0), egui::Sense::click());
        if ui.is_rect_visible(rect) {
            if resp.hovered() {
                ui.painter().circle_filled(rect.center(), 14.0, ui.visuals().widgets.hovered.weak_bg_fill.gamma_multiply(0.6));
            }
            let col = if muted { ui.visuals().weak_text_color() } else { ui.visuals().text_color() };
            paint_speaker(ui.painter(), rect.center(), 16.0, volume, muted, col);
        }
        if resp.on_hover_text(if muted { "Unmute" } else { "Mute" }).clicked() {
            out = Some(VolumeChange::ToggleMute);
        }
        let mut v = if muted { 0.0 } else { volume };
        ui.spacing_mut().slider_width = slider_w;
        let r = ui.add(egui::Slider::new(&mut v, 0.0..=1.0).show_value(false).trailing_fill(true));
        if r.changed() {
            out = Some(VolumeChange::Set(v));
        }
        // scroll over the speaker or slider: 5 % per notch (consumed so the page doesn't scroll)
        let hover = r.hovered() || ui.rect_contains_pointer(rect);
        if hover {
            // raw wheel events, accumulated: one notch = 5 % (points: 50 pt per notch);
            // trackpads add up the same way; the smoothed copy is consumed so the
            // page underneath doesn't scroll too
            let notches: f32 = ui.input_mut(|i| {
                i.smooth_scroll_delta.y = 0.0;
                i.events.iter().map(|e| match e {
                    egui::Event::MouseWheel { unit, delta, .. } => match unit {
                        egui::MouseWheelUnit::Line => delta.y,
                        egui::MouseWheelUnit::Point => delta.y / 50.0,
                        egui::MouseWheelUnit::Page => delta.y * 4.0,
                    },
                    _ => 0.0,
                }).sum()
            });
            let id = ui.scope_id().with("vol-scroll");
            let mut acc: f32 = ui.data(|d| d.get_temp(id)).unwrap_or(0.0) + notches;
            let steps = acc.trunc();
            if steps != 0.0 {
                acc -= steps;
                let nv = ((if muted { 0.0 } else { volume }) + steps * 0.05).clamp(0.0, 1.0);
                v = nv;
                out = Some(VolumeChange::Set(nv));
            }
            ui.data_mut(|d| d.insert_temp(id, acc));
        }
        if hover || r.dragged() {
            let pct = format!("{:.0}%", v * 100.0);
            let knob_x = r.rect.left() + (r.rect.width() - 8.0) * v + 4.0;
            let pos = egui::pos2(knob_x, r.rect.top() - 4.0);
            let painter = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, ui.scope_id().with("vol-pct")));
            let font = egui::FontId::proportional(11.0);
            let galley = painter.layout_no_wrap(pct, font, ui.visuals().strong_text_color());
            let bg = egui::Rect::from_center_size(pos - egui::vec2(0.0, galley.size().y / 2.0 + 3.0), galley.size() + egui::vec2(10.0, 4.0));
            painter.rect_filled(bg, 4, ui.visuals().widgets.noninteractive.bg_fill);
            painter.rect_stroke(bg, 4, ui.visuals().widgets.noninteractive.bg_stroke, egui::StrokeKind::Inside);
            painter.galley(bg.center() - galley.size() / 2.0, galley, Color32::WHITE);
        }
    });
    out
}

/// Frameless "expand" icon button (two diagonal arrows), vector-drawn so it never
/// depends on a font having the glyph.
pub fn expand_button(ui: &mut Ui, color: Color32, tip: &str) -> bool {
    use egui::pos2;
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(28.0, 28.0), egui::Sense::click());
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        if resp.hovered() {
            p.circle_filled(rect.center(), 13.0, ui.visuals().widgets.hovered.weak_bg_fill.gamma_multiply(0.6));
        }
        let c = rect.center();
        let st = egui::Stroke::new(1.6, color);
        let (a, b) = (4.0, 7.0);
        // top-right arrow
        p.line_segment([pos2(c.x + 1.0, c.y - 1.0), pos2(c.x + b, c.y - b)], st);
        p.line_segment([pos2(c.x + b - a, c.y - b), pos2(c.x + b, c.y - b)], st);
        p.line_segment([pos2(c.x + b, c.y - b), pos2(c.x + b, c.y - b + a)], st);
        // bottom-left arrow
        p.line_segment([pos2(c.x - 1.0, c.y + 1.0), pos2(c.x - b, c.y + b)], st);
        p.line_segment([pos2(c.x - b + a, c.y + b), pos2(c.x - b, c.y + b)], st);
        p.line_segment([pos2(c.x - b, c.y + b), pos2(c.x - b, c.y + b - a)], st);
    }
    resp.on_hover_text(tip).clicked()
}
