//! The phone layout's watermark, after Lightroom mobile's: text or a graphic (a PNG with
//! transparency, picked from the phone), placed on one of nine points of the photo, moved in from
//! that corner, sized, faded and turned. It is drawn on the photo while it is being set up and on
//! every photo saved while "Pakai saat Simpan" is on. The engine's export watermark does the
//! drawing, in the file and (on a transparent layer over the photo) on screen.

use egui::{Color32, Rect, Sense, pos2, vec2};
use lightcraft_engine::export::{Anchor, Watermark};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{HOST, Reply, Scale, Tokens, chip, heading, slide};
use crate::LightcraftApp;

/// The settings, kept in the host's data directory between launches.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Prefs {
    /// Drawn on saved photos.
    enabled: bool,
    /// The graphic, not the text.
    graphic: bool,
    /// The graphic's file (a copy in the app's own directory).
    image: String,
    /// Text, size, opacity, place, colour, shadow, rotation (its `image` is unused here).
    wm: Watermark,
}

impl Default for Prefs {
    fn default() -> Self {
        Prefs {
            enabled: false,
            graphic: false,
            image: String::new(),
            wm: Watermark { text: "© Rona".into(), size: 0.036, inset_x: 0.024, inset_y: 0.024, ..Watermark::default() },
        }
    }
}

impl Prefs {
    /// The watermark as the engine draws it.
    fn effective(&self) -> Watermark {
        let mut wm = self.wm.clone();
        wm.image = if self.graphic { self.image.clone() } else { String::new() };
        wm
    }

    /// Something to draw: text that is not blank, or a graphic that is there.
    fn has_content(&self) -> bool {
        if self.graphic { !self.image.is_empty() && std::path::Path::new(&self.image).is_file() } else { !self.wm.text.trim().is_empty() }
    }
}

const FILE: &str = "phone-watermark.json";

fn key() -> egui::Id {
    egui::Id::unique("lightcraft-phone-watermark")
}

/// Set while the person has turned the watermark off with the chip (this run of the app), so ✓ and
/// later edits leave it off; turning it on again clears it.
fn off_key() -> egui::Id {
    egui::Id::unique("lightcraft-phone-watermark-off")
}

fn turned_off(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<bool>(off_key())).unwrap_or(false)
}

/// ✓ on the watermark sheet: what was set up there is what saves get, so it is turned on (unless
/// the person turned it off with the chip). Before, ✓ hid a watermark that was never turned on.
pub(super) fn confirm(ctx: &egui::Context) {
    let mut p = prefs(ctx);
    if !p.enabled && !turned_off(ctx) && p.has_content() {
        p.enabled = true;
        store(ctx, p);
    }
}

fn prefs(ctx: &egui::Context) -> Prefs {
    if let Some(p) = ctx.data(|d| d.get_temp::<Prefs>(key())) {
        return p;
    }
    let p = HOST
        .get()
        .and_then(|h| std::fs::read_to_string(h.data_dir.join(FILE)).ok())
        .and_then(|text| serde_json::from_str::<Prefs>(&text).ok())
        .unwrap_or_default();
    ctx.data_mut(|d| d.insert_temp(key(), p.clone()));
    p
}

fn store(ctx: &egui::Context, p: Prefs) {
    if let Some(h) = HOST.get()
        && let Ok(text) = serde_json::to_string_pretty(&p)
        && let Err(e) = std::fs::write(h.data_dir.join(FILE), text)
    {
        log::warn!("phone: cannot keep the watermark settings: {e}");
    }
    ctx.data_mut(|d| d.insert_temp(key(), p));
    ctx.request_repaint();
}

/// The watermark for `app.export`, when saved photos get one.
pub(super) fn for_export(ctx: &egui::Context) -> Option<Value> {
    let p = prefs(ctx);
    (p.enabled && p.has_content()).then(|| serde_json::to_value(p.effective()).ok()).flatten()
}

/// The host's answers: a picked graphic, typed text.
pub(super) fn poll(app: &mut LightcraftApp, ctx: &egui::Context) {
    for r in super::take_replies() {
        let mut p = prefs(ctx);
        match r {
            Reply::Text(text) => {
                p.wm.text = text.trim().to_owned();
                p.graphic = false;
                if !turned_off(ctx) {
                    p.enabled = true;
                }
            }
            Reply::Image(path) => match keep_graphic(&path) {
                Ok(kept) => {
                    p.image = kept;
                    p.graphic = true;
                    if !turned_off(ctx) {
                        p.enabled = true;
                    }
                }
                Err(e) => {
                    log::warn!("phone: watermark graphic {path}: {e}");
                    app.toast(ctx, super::l("Gambar itu tidak bisa dibaca. Pilih PNG atau JPEG."));
                    continue;
                }
            },
        }
        store(ctx, p);
    }
}

/// Check the picked graphic decodes and keep a copy of it in the app's own directory (the picker's
/// copy sits with the imports); an older graphic is removed.
fn keep_graphic(path: &str) -> Result<String, String> {
    lightcraft_engine::export::read_graphic(path)?;
    let Some(host) = HOST.get() else { return Ok(path.to_owned()) };
    let dir = host.data_dir.join("watermark");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let ext = std::path::Path::new(path).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_else(|| "png".into());
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    let dest = dir.join(format!("logo-{stamp}.{ext}"));
    std::fs::copy(path, &dest).map_err(|e| e.to_string())?;
    if let Ok(entries) = std::fs::read_dir(&dir) {
        for e in entries.flatten() {
            if e.path() != dest {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
    if std::path::Path::new(path).starts_with(&host.data_dir) {
        let _ = std::fs::remove_file(path);
    }
    Ok(dest.to_string_lossy().into_owned())
}

/// The nine points, in [`Anchor`] order: (column, row).
const POINTS: [(Anchor, usize, usize); 9] = [
    (Anchor::TopLeft, 0, 0),
    (Anchor::Top, 1, 0),
    (Anchor::TopRight, 2, 0),
    (Anchor::Left, 0, 1),
    (Anchor::Center, 1, 1),
    (Anchor::Right, 2, 1),
    (Anchor::BottomLeft, 0, 2),
    (Anchor::Bottom, 1, 2),
    (Anchor::BottomRight, 2, 2),
];

/// The watermark over the photo on screen (`app.image_rect`, just drawn by the detail view); while
/// the watermark tool is open, also the nine points a tap places it on.
pub(super) fn overlay(app: &mut LightcraftApp, ui: &mut egui::Ui, t: &Tokens, setting_up: bool) {
    let Some(img) = app.image_rect else { return };
    if !img.is_positive() {
        return;
    }
    let ctx = ui.ctx().clone();
    let mut p = prefs(&ctx);
    if (p.enabled || setting_up)
        && p.has_content()
        && let Some(tex) = layer(&ctx, &p, img)
    {
        ui.painter().image(tex.id(), img, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
    }
    if !setting_up {
        return;
    }
    let margin = 22.0_f32.min(img.width() / 6.0).min(img.height() / 6.0);
    for (anchor, col, row) in POINTS {
        let x = [img.left() + margin, img.center().x, img.right() - margin][col];
        let y = [img.top() + margin, img.center().y, img.bottom() - margin][row];
        let c = pos2(x, y);
        let resp = ui.interact(Rect::from_center_size(c, vec2(44.0, 44.0)), egui::Id::unique(("phone-wm-point", col, row)), Sense::click());
        let on = p.wm.anchor == anchor;
        // the chosen point is a ring, so the watermark under it stays visible
        if on {
            ui.painter().circle_stroke(c, 11.0, egui::Stroke::new(3.0, t.accent));
            ui.painter().circle_stroke(c, 13.0, egui::Stroke::new(1.0, Color32::WHITE));
        } else {
            ui.painter().circle_filled(c, 7.0, Color32::from_black_alpha(110));
            ui.painter().circle_stroke(c, 7.0, egui::Stroke::new(1.5, Color32::WHITE));
        }
        if resp.clicked() && !on {
            p.wm.anchor = anchor;
            if !turned_off(&ctx) {
                p.enabled = true;
            }
            store(&ctx, p.clone());
        }
    }
}

/// The watermark on a transparent layer the photo's on-screen size, redrawn when it or the size
/// changes.
fn layer(ctx: &egui::Context, p: &Prefs, img: Rect) -> Option<egui::TextureHandle> {
    let ppp = ctx.pixels_per_point();
    let (mut w, mut h) = (img.width() * ppp, img.height() * ppp);
    let long = w.max(h);
    if long > 1600.0 {
        (w, h) = (w * 1600.0 / long, h * 1600.0 / long);
    }
    let (w, h) = (w.round().max(1.0) as usize, h.round().max(1.0) as usize);
    let wm = p.effective();
    let sig = format!("{}|{w}x{h}", serde_json::to_string(&wm).ok()?);
    let id = egui::Id::unique("lightcraft-phone-watermark-layer");
    if let Some((s, tex)) = ctx.data(|d| d.get_temp::<(String, egui::TextureHandle)>(id))
        && s == sig
    {
        return Some(tex);
    }
    let layer = lightcraft_engine::export::watermark_layer(w, h, &wm);
    let bytes: Vec<u8> = layer.data.iter().flatten().copied().collect();
    let image = egui::ColorImage::from_rgba_unmultiplied([w, h], &bytes);
    let tex = ctx.load_texture("phone-watermark", image, egui::TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(id, (sig, tex.clone())));
    Some(tex)
}

/// A whole-number slider from `min` to `max` (a tap is ±1).
fn number(ui: &mut egui::Ui, t: &Tokens, name: &str, label: &str, value: f64, (min, max, default): (f64, f64, f64), unit: &str) -> Option<f64> {
    let span = (max - min).max(1.0);
    let (pos, at, clamp) = (move |v: f64| (v - min) / span, move |q: f64| min + q * span, move |v: f64| v.clamp(min, max));
    let sc = Scale { value, default, step: 1.0, centred: false, pos: &pos, at: &at, clamp: &clamp };
    slide(ui, t, egui::Id::unique(("phone-wm", name)), label, &format!("{}{unit}", value.round()), &sc).value
}

const COLOURS: [(&str, [u8; 3]); 4] = [("Putih", [255, 255, 255]), ("Hitam", [0, 0, 0]), ("Abu", [150, 150, 150]), ("Emas", [212, 175, 55])];

/// The watermark tool's sheet.
pub(super) fn sheet(app: &mut LightcraftApp, ui: &mut egui::Ui, t: &Tokens) {
    let ctx = ui.ctx().clone();
    let before = prefs(&ctx);
    let mut p = before.clone();
    ui.horizontal_wrapped(|ui| {
        if chip(ui, t, if p.enabled { "Dipakai saat Simpan" } else { "Tidak dipakai saat Simpan" }, p.enabled) {
            p.enabled = !p.enabled;
            let off = !p.enabled;
            ctx.data_mut(|d| d.insert_temp(off_key(), off));
        }
        if chip(ui, t, "Reset", false) {
            let keep = (p.enabled, p.graphic, p.image.clone(), p.wm.text.clone());
            p = Prefs::default();
            (p.enabled, p.graphic, p.image, p.wm.text) = keep;
        }
    });
    heading(ui, t, "Jenis");
    ui.horizontal(|ui| {
        if chip(ui, t, "Teks", !p.graphic) {
            p.graphic = false;
        }
        if chip(ui, t, "Gambar", p.graphic) {
            p.graphic = true;
        }
    });
    ui.add_space(4.0);
    if p.graphic {
        let shown = if p.has_content() { "Gambar terpasang" } else { "Belum ada gambar" };
        ui.label(egui::RichText::new(shown).font(t.font(14.0)).color(t.text));
        ui.horizontal(|ui| {
            if chip(ui, t, "Pilih gambar…", false) {
                match HOST.get() {
                    Some(h) => (h.pick_image)(),
                    None => app.toast(&ctx, super::l("Memilih gambar tidak tersedia di sini")),
                }
            }
        });
        ui.label(egui::RichText::new("PNG berlatar transparan paling bagus, misalnya logo.").font(t.font(12.0)).color(t.text_dim));
    } else {
        egui::Frame::NONE.fill(t.canvas).corner_radius(8.0).inner_margin(10.0).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let text = if p.wm.text.trim().is_empty() { "(kosong)" } else { p.wm.text.as_str() };
            ui.label(egui::RichText::new(text).font(t.font(15.0)).color(t.text));
        });
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if chip(ui, t, "Ubah teks…", false) {
                match HOST.get() {
                    Some(h) => (h.ask_text)(super::l("Teks watermark"), &p.wm.text),
                    None => app.toast(&ctx, super::l("Mengetik tidak tersedia di sini")),
                }
            }
            if chip(ui, t, "Bayangan", p.wm.shadow) {
                p.wm.shadow = !p.wm.shadow;
            }
        });
        heading(ui, t, "Warna");
        ui.horizontal_wrapped(|ui| {
            for (name, rgb) in COLOURS {
                if chip(ui, t, name, p.wm.color == rgb) {
                    p.wm.color = rgb;
                }
            }
        });
    }

    heading(ui, t, "Posisi (atau ketuk titik di foto)");
    points(ui, t, &mut p);
    if p.graphic {
        if let Some(v) = number(ui, t, "width", "Ukuran", (p.wm.image_width * 100.0) as f64, (1.0, 100.0, 20.0), "%") {
            p.wm.image_width = (v / 100.0) as f32;
        }
    } else if let Some(v) = number(ui, t, "size", "Ukuran", (p.wm.size / 0.002).round() as f64, (3.0, 100.0, 18.0), "") {
        p.wm.size = (v * 0.002) as f32;
    }
    if let Some(v) = number(ui, t, "opacity", "Opasitas", (p.wm.opacity * 100.0).round() as f64, (0.0, 100.0, 70.0), "%") {
        p.wm.opacity = (v / 100.0) as f32;
    }
    use Anchor::*;
    let across = !matches!(p.wm.anchor, Top | Center | Bottom);
    let down = !matches!(p.wm.anchor, Left | Center | Right);
    ui.add_enabled_ui(across, |ui| {
        if let Some(v) = number(ui, t, "x", "Geser horizontal", (p.wm.inset_x / 0.004).round() as f64, (0.0, 100.0, 6.0), "") {
            p.wm.inset_x = (v * 0.004) as f32;
        }
    });
    ui.add_enabled_ui(down, |ui| {
        if let Some(v) = number(ui, t, "y", "Geser vertikal", (p.wm.inset_y / 0.004).round() as f64, (0.0, 100.0, 6.0), "") {
            p.wm.inset_y = (v * 0.004) as f32;
        }
    });
    heading(ui, t, "Putar");
    ui.horizontal(|ui| {
        for deg in [0u16, 90, 180, 270] {
            if chip(ui, t, &format!("{deg}°"), p.wm.rotation == deg) {
                p.wm.rotation = deg;
            }
        }
    });
    if p != before {
        // any other change made here means the watermark is wanted
        if p.enabled == before.enabled && !turned_off(&ctx) && p.has_content() {
            p.enabled = true;
        }
        store(&ctx, p);
    }
}

/// The nine points as a 3 × 3 pad, the chosen one lit.
fn points(ui: &mut egui::Ui, t: &Tokens, p: &mut Prefs) {
    let cell = vec2(52.0, 36.0);
    let (rect, _) = ui.allocate_exact_size(vec2(cell.x * 3.0 + 8.0, cell.y * 3.0 + 8.0), Sense::hover());
    ui.painter().rect_filled(rect, 8.0, t.canvas);
    for (anchor, col, row) in POINTS {
        let r = Rect::from_min_size(pos2(rect.left() + 4.0 + cell.x * col as f32, rect.top() + 4.0 + cell.y * row as f32), cell);
        let resp = ui.interact(r, egui::Id::unique(("phone-wm-pad", col, row)), Sense::click());
        let on = p.wm.anchor == anchor;
        let dot = pos2(r.left() + r.width() * [0.25, 0.5, 0.75][col], r.top() + r.height() * [0.3, 0.5, 0.7][row]);
        ui.painter().circle_filled(dot, if on { 7.0 } else { 4.0 }, if on { t.accent } else { t.text_dim });
        if resp.clicked() {
            p.wm.anchor = anchor;
        }
    }
}
