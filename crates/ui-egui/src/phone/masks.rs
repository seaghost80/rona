//! The phone layout's Masker sheet: AI selections from the models built into the app (sky,
//! subject, background, faces: the engine's `mask.ai`), the photo's masks to pick from, and the
//! picked mask's own light and colour sliders (`mask.adjust`). Masks by brightness (the engine's
//! luminance range) are added here too, with sliders for the range they cover (`mask.update`).

use egui::vec2;
use serde_json::json;

use super::{Scale, Tokens, chip, heading, lang::l, slide};
use crate::LightcraftApp;

/// The AI selections offered, as `mask.ai` kinds and their labels.
const KINDS: [(&str, &str); 4] = [("sky", "Langit"), ("subject", "Subjek"), ("background", "Latar"), ("faces", "Wajah")];

/// A mask's sliders: `LocalAdjustments` field, label, lowest, highest, step.
const ADJUST: [(&str, &str, f64, f64, f64); 10] = [
    ("exposure", "Eksposur", -4.0, 4.0, 0.05),
    ("contrast", "Kontras", -100.0, 100.0, 1.0),
    ("highlights", "Sorotan", -100.0, 100.0, 1.0),
    ("shadows", "Bayangan", -100.0, 100.0, 1.0),
    ("temp", "Suhu", -100.0, 100.0, 1.0),
    ("tint", "Rona", -100.0, 100.0, 1.0),
    ("saturation", "Saturasi", -100.0, 100.0, 1.0),
    ("clarity", "Kejernihan", -100.0, 100.0, 1.0),
    ("dehaze", "Hilangkan kabut", -100.0, 100.0, 1.0),
    ("texture", "Tekstur", -100.0, 100.0, 1.0),
];

/// Masks by brightness: label, the mask's name, lowest and highest brightness (0..1), soft edges.
const LIGHT: [(&str, &str, f64, f64, f64, f64); 3] = [
    ("Bagian terang", "Terang", 0.6, 1.0, 0.15, 0.0),
    ("Nada tengah", "Tengah", 0.3, 0.7, 0.15, 0.15),
    ("Bagian gelap", "Gelap", 0.0, 0.35, 0.0, 0.15),
];

/// Masks drawn on the photo: the Masking tool the photo view runs for each (a drag draws a
/// gradient, a finger paints the brush).
const DRAW: [(&str, &str); 3] = [("brush", "Kuas"), ("draw:linear", "Gradasi linear"), ("draw:radial", "Gradasi radial")];

fn hint(ui: &mut egui::Ui, t: &Tokens, text: &str) {
    ui.label(egui::RichText::new(l(text)).font(t.font(13.0)).color(t.accent));
}

/// The brush's size and softness, and whether it paints or erases.
fn brush_controls(app: &mut LightcraftApp, ui: &mut egui::Ui, t: &Tokens) {
    hint(ui, t, "Sapukan jari di foto untuk melukis masker.");
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        if chip(ui, t, "Lukis", !app.ui.brush_erase) {
            app.ui.brush_erase = false;
        }
        if chip(ui, t, "Hapus sapuan", app.ui.brush_erase) {
            app.ui.brush_erase = true;
        }
    });
    let (lo, hi) = (0.005f64, 0.3f64);
    let value = f64::from(app.ui.brush_size).clamp(lo, hi);
    let (pos, at, clamp) = (move |v: f64| (v - lo) / (hi - lo), move |p: f64| lo + p * (hi - lo), move |v: f64| v.clamp(lo, hi));
    let sc = Scale { value, default: 0.04, step: 0.001, centred: false, pos: &pos, at: &at, clamp: &clamp };
    if let Some(v) = slide(ui, t, egui::Id::unique("phone-mask-brush-size"), "Ukuran kuas", &format!("{:.0}", value * 1000.0), &sc).value {
        app.ui.brush_size = v as f32;
    }
    let value = f64::from(app.ui.brush_feather).clamp(0.0, 100.0);
    let (pos, at, clamp) = (|v: f64| v / 100.0, |p: f64| p * 100.0, |v: f64| v.clamp(0.0, 100.0));
    let sc = Scale { value, default: 50.0, step: 1.0, centred: false, pos: &pos, at: &at, clamp: &clamp };
    if let Some(v) = slide(ui, t, egui::Id::unique("phone-mask-brush-feather"), "Kehalusan", &format!("{value:.0}"), &sc).value {
        app.ui.brush_feather = v as f32;
    }
}

/// The selection asked for and whether its "working" frame has been shown yet.
fn pending_key() -> egui::Id {
    egui::Id::unique("lightcraft-phone-mask-pending")
}

/// The last AI selection's error, shown under the buttons until the next try.
fn error_key() -> egui::Id {
    egui::Id::unique("lightcraft-phone-mask-error")
}

fn label_of(kind: &str) -> &'static str {
    KINDS.iter().find(|(k, _)| *k == kind).map_or("", |(_, label)| label)
}

/// Indonesian for the engine's English "nothing found" errors (the rest stay as they are).
pub(super) fn explain(e: &str) -> String {
    let id = if e.contains("No sky") {
        "Tidak ada langit di foto ini"
    } else if e.contains("No subject") {
        "Tidak ada subjek di foto ini"
    } else if e.contains("No faces") {
        "Tidak ada wajah di foto ini"
    } else {
        return e.to_string();
    };
    l(id).to_string()
}

pub(super) fn sheet(app: &mut LightcraftApp, ui: &mut egui::Ui, t: &Tokens) {
    let ctx = ui.ctx().clone();
    let Some(id) = app.session.active() else { return };

    // a selection asked for last frame runs now that "Memproses…" is on screen
    let pending = ctx.data(|d| d.get_temp::<(String, bool)>(pending_key()));
    if let Some((kind, shown)) = &pending {
        if *shown {
            ctx.data_mut(|d| d.remove::<(String, bool)>(pending_key()));
            let name = l(label_of(kind)).to_string();
            let err = app.run("mask.ai", json!({"kind": kind, "name": name})).err().map(|e| explain(&e.to_string()));
            ctx.data_mut(|d| d.insert_temp(error_key(), err));
        } else {
            ctx.data_mut(|d| d.insert_temp(pending_key(), (kind.clone(), true)));
        }
        ctx.request_repaint();
    }
    let busy = ctx.data(|d| d.get_temp::<(String, bool)>(pending_key())).is_some();

    heading(ui, t, "Pilih otomatis (AI)");
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        for (kind, label) in KINDS {
            if chip(ui, t, label, false) && !busy {
                app.ui.tool.clear();
                ctx.data_mut(|d| {
                    d.insert_temp(pending_key(), (kind.to_string(), false));
                    d.insert_temp::<Option<String>>(error_key(), None);
                });
                ctx.request_repaint();
            }
        }
    });
    if busy {
        ui.label(egui::RichText::new(l("Memproses… (beberapa detik)")).font(t.font(14.0)).color(t.accent));
    } else if let Some(Some(e)) = ctx.data(|d| d.get_temp::<Option<String>>(error_key())) {
        ui.label(egui::RichText::new(e).font(t.font(14.0)).color(t.text_dim));
    }

    heading(ui, t, "Gambar sendiri");
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        for (tool, label) in DRAW {
            let on = app.ui.tool == tool;
            if chip(ui, t, label, on) && !busy {
                if on {
                    app.ui.tool.clear();
                } else if tool == "brush" {
                    // a brush mask of its own, painted into while Kuas stays picked
                    if let Err(e) = app.run("mask.add", json!({"kind": "brush", "name": l("Kuas")})) {
                        log::warn!("phone: mask.add brush: {e}");
                    }
                    app.ui.brush_erase = false;
                    app.ui.tool = tool.to_string();
                } else {
                    app.ui.tool = tool.to_string();
                }
            }
        }
    });
    match app.ui.tool.as_str() {
        "draw:linear" => hint(ui, t, "Tarik jari di foto: dari bagian yang paling kena efek ke bagian yang tidak."),
        "draw:radial" => hint(ui, t, "Tarik jari di foto dari tengah ke luar untuk membuat lingkaran."),
        "brush" => brush_controls(app, ui, t),
        "colorRange" => hint(ui, t, "Ketuk warna di foto. Ketuk lagi untuk mengganti warnanya."),
        _ => {}
    }

    heading(ui, t, "Rentang");
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        if chip(ui, t, "Warna", app.ui.tool == "colorRange") && !busy {
            if app.ui.tool == "colorRange" {
                app.ui.tool.clear();
            } else {
                if let Err(e) = app.run("mask.add", json!({"kind": "colorRange", "name": l("Warna")})) {
                    log::warn!("phone: mask.add colorRange: {e}");
                }
                app.ui.tool = "colorRange".into();
            }
        }
        for (label, name, lo, hi, lo_feather, hi_feather) in LIGHT {
            if chip(ui, t, label, false) && !busy {
                app.ui.tool.clear();
                let params = json!({"kind": "luminanceRange", "name": l(name), "lo": lo, "hi": hi, "loFeather": lo_feather, "hiFeather": hi_feather});
                if let Err(e) = app.run("mask.add", params) {
                    log::warn!("phone: mask.add luminanceRange: {e}");
                }
            }
        }
    });

    let Some(develop) = app.session.develop_of(id) else { return };
    if develop.masks.is_empty() {
        ui.add_space(6.0);
        ui.label(egui::RichText::new(l("Belum ada masker. Ketuk salah satu di atas.")).font(t.font(14.0)).color(t.text_dim));
        return;
    }
    // the picked mask (the engine's active one, or the newest)
    let active = app.session.active_mask.filter(|a| develop.masks.iter().any(|m| m.id == *a)).or(develop.masks.last().map(|m| m.id));
    heading(ui, t, "Masker di foto ini");
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        for m in &develop.masks {
            if chip(ui, t, &m.name, Some(m.id) == active) && Some(m.id) != active {
                let _ = app.run("mask.select", json!({"id": m.id}));
            }
        }
    });
    let Some(mid) = active else { return };
    let Some(mask) = develop.masks.iter().find(|m| m.id == mid) else { return };
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        if chip(ui, t, "Balik", mask.invert) {
            let _ = app.run("mask.invert", json!({"id": mid}));
        }
        if chip(ui, t, "Hapus masker", false) {
            let _ = app.run("mask.delete", json!({"id": mid}));
        }
    });
    if let Some(lightcraft_develop::MaskShape::LuminanceRange { lo, hi, lo_feather, hi_feather }) = mask.components.first().map(|c| c.shape.clone()) {
        light_range(app, ui, t, mid, [lo, hi, lo_feather, hi_feather]);
    }
    heading(ui, t, "Atur bagian ini");
    let adjust = serde_json::to_value(mask.adjust).unwrap_or_default();
    for (field, label, lo, hi, step) in ADJUST {
        let value = adjust.get(field).and_then(serde_json::Value::as_f64).unwrap_or(0.0);
        let (pos, at, clamp) = (move |v: f64| (v - lo) / (hi - lo), move |p: f64| lo + p * (hi - lo), move |v: f64| v.clamp(lo, hi));
        let sc = Scale { value, default: 0.0, step, centred: true, pos: &pos, at: &at, clamp: &clamp };
        let text = if step < 1.0 { format!("{value:+.2}") } else { format!("{value:+.0}") };
        let s = slide(ui, t, egui::Id::unique(("phone-mask-slider", mid, field)), label, &text, &sc);
        if s.started {
            let _ = app.run("develop.beginInteraction", json!({"label": "Mask Adjustment"}));
        }
        if let Some(v) = s.value
            && let Err(e) = app.run("mask.adjust", json!({"id": mid, "values": {field: v}}))
        {
            log::warn!("phone: mask.adjust {field}: {e}");
        }
        if s.stopped {
            let _ = app.run("develop.endInteraction", json!({}));
        }
    }
}

/// A brightness mask's range: where it starts and ends (0 black … 100 white) and how softly its
/// edges fall off.
fn light_range(app: &mut LightcraftApp, ui: &mut egui::Ui, t: &Tokens, mid: u32, range: [f64; 4]) {
    let [lo, hi, lo_feather, hi_feather] = range;
    heading(ui, t, "Rentang cahaya");
    let soft = lo_feather.max(hi_feather);
    // (field, label, value 0..100, default)
    let rows = [("lo", "Mulai", lo * 100.0, 0.0), ("hi", "Sampai", hi * 100.0, 100.0), ("soft", "Kehalusan", soft * 100.0, 15.0)];
    for (field, label, value, default) in rows {
        let (pos, at, clamp) = (|v: f64| v / 100.0, |p: f64| p * 100.0, |v: f64| v.clamp(0.0, 100.0));
        let sc = Scale { value, default, step: 1.0, centred: false, pos: &pos, at: &at, clamp: &clamp };
        let s = slide(ui, t, egui::Id::unique(("phone-mask-light", mid, field)), label, &format!("{value:.0}"), &sc);
        if s.started {
            let _ = app.run("develop.beginInteraction", json!({"label": "Mask Range"}));
        }
        if let Some(v) = s.value {
            let v = v / 100.0;
            let (mut lo, mut hi, mut lf, mut hf) = (lo, hi, lo_feather, hi_feather);
            match field {
                "lo" => lo = v.min(hi),
                "hi" => hi = v.max(lo),
                _ => {
                    // the soft edge on the side(s) that are not the end of the scale
                    lf = if lo > 0.0 { v } else { 0.0 };
                    hf = if hi < 1.0 { v } else { 0.0 };
                }
            }
            // an edge moved off the end of the scale gets the softness the other edge has
            if field != "soft" {
                lf = if lo > 0.0 { if lf > 0.0 { lf } else { soft } } else { 0.0 };
                hf = if hi < 1.0 { if hf > 0.0 { hf } else { soft } } else { 0.0 };
            }
            let shape = json!({"kind": "luminanceRange", "lo": lo, "hi": hi, "loFeather": lf, "hiFeather": hf});
            if let Err(e) = app.run("mask.update", json!({"id": mid, "shape": shape})) {
                log::warn!("phone: mask.update range: {e}");
            }
        }
        if s.stopped {
            let _ = app.run("develop.endInteraction", json!({}));
        }
    }
}
