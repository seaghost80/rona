//! The phone layout's retouching sheets. Noda: the engine's spot removal, drawn with a finger on
//! the photo by the detail view's Remove mode (a tap or a stroke over a blemish), plus the
//! automatic blemish (faces, with the built-in YuNet) and sensor-dust finders. Mata merah: the
//! detail view's Red Eye mode (a box dragged around an eye).

use egui::vec2;
use lightcraft_develop::DevelopSettings;
use serde_json::json;

use super::{Scale, Tokens, chip, heading, lang::l, slide};
use crate::LightcraftApp;

/// The spot tools offered: the detail view's brush name and the label.
const SPOT_TOOLS: [(&str, &str); 3] = [("remove", "Hapus"), ("heal", "Tambal"), ("clone", "Klon")];

fn hint(ui: &mut egui::Ui, t: &Tokens, text: &str) {
    ui.label(egui::RichText::new(l(text)).font(t.font(14.0)).color(t.text_dim));
}

/// The toast for a finder's result: how many spots it added.
fn found(app: &mut LightcraftApp, ctx: &egui::Context, r: Result<serde_json::Value, String>, none: &str) {
    match r {
        Ok(v) => {
            let n = v["added"].as_u64().unwrap_or(0);
            if n == 0 {
                app.toast(ctx, l(none));
            } else {
                app.toast(ctx, format!("{n} {}", l("titik ditambal")));
            }
        }
        Err(e) => app.toast(ctx, format!("{}: {e}", l("Gagal mencari"))),
    }
}

pub(super) fn spots(app: &mut LightcraftApp, ui: &mut egui::Ui, t: &Tokens, d: &DevelopSettings) {
    let ctx = ui.ctx().clone();
    hint(ui, t, "Ketuk atau sapukan jari di noda untuk menghapusnya.");
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        for (tool, label) in SPOT_TOOLS {
            let on = app.ui.tool == tool;
            if chip(ui, t, label, on) && !on {
                app.ui.tool = tool.to_string();
            }
        }
    });
    // the brush size, as a fraction of the photo's long edge
    let (lo, hi) = (0.005f64, 0.15f64);
    let value = f64::from(app.ui.remove_size).clamp(lo, hi);
    let (pos, at, clamp) = (move |v: f64| (v - lo) / (hi - lo), move |p: f64| lo + p * (hi - lo), move |v: f64| v.clamp(lo, hi));
    let sc = Scale { value, default: 0.02, step: 0.001, centred: false, pos: &pos, at: &at, clamp: &clamp };
    let s = slide(ui, t, egui::Id::unique("phone-spot-size"), "Ukuran kuas", &format!("{:.0}", value * 1000.0), &sc);
    if let Some(v) = s.value {
        app.ui.remove_size = v as f32;
    }

    heading(ui, t, "Otomatis");
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        if chip(ui, t, "Cari noda kulit", false) {
            let r = app.run("spot.findBlemishes", json!({}));
            found(app, &ctx, r, "Tidak ada noda kulit yang ditemukan");
        }
        if chip(ui, t, "Cari debu sensor", false) {
            let r = app.run("spot.findDust", json!({}));
            found(app, &ctx, r, "Tidak ada debu yang ditemukan");
        }
    });

    heading(ui, t, &format!("{} {}", d.spots.len(), l("titik di foto ini")));
    if !d.spots.is_empty() {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            if chip(ui, t, "Hapus titik terakhir", false) {
                let _ = app.run("spot.delete", json!({"index": d.spots.len() - 1}));
            }
            if chip(ui, t, "Hapus semua titik", false) {
                let _ = app.run("develop.merge", json!({"settings": {"spots": []}, "label": "Remove"}));
            }
        });
    }
}

pub(super) fn red_eye(app: &mut LightcraftApp, ui: &mut egui::Ui, t: &Tokens, d: &DevelopSettings) {
    hint(ui, t, "Seret kotak di sekitar mata yang merah.");
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        if chip(ui, t, "Manusia", !app.ui.eye_pet) {
            app.ui.eye_pet = false;
        }
        if chip(ui, t, "Hewan", app.ui.eye_pet) {
            app.ui.eye_pet = true;
        }
    });
    heading(ui, t, &format!("{} {}", d.red_eye.len(), l("mata diperbaiki")));
    if !d.red_eye.is_empty() {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            if chip(ui, t, "Hapus yang terakhir", false) {
                let _ = app.run("redeye.delete", json!({"index": d.red_eye.len() - 1}));
            }
            if chip(ui, t, "Hapus semua", false) {
                let _ = app.run("develop.merge", json!({"settings": {"red_eye": []}, "label": "Red Eye"}));
            }
        });
    }
}
