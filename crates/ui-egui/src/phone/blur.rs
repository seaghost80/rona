//! The phone layout's Blur sheet: the engine's Lens Blur (out-of-focus blur with bokeh), switched
//! on and off, its focus (the subject found by the built-in AI model, the engine's own estimate,
//! a fixed shape, or one of the photo's masks) and its sliders. Settings go through
//! `develop.merge` on `lens_blur`, as the desktop panel's do; the AI focus is a `mask.ai` subject.

use egui::vec2;
use lightcraft_develop::{DevelopSettings, FocusShape};
use serde_json::{Value, json};

use super::{Tokens, chip, heading, lang::l, slider};
use crate::LightcraftApp;

/// The name of the mask the AI focus adds (shown in Masker too).
const FOCUS_MASK_NAME: &str = "Fokus blur";

/// Whether the AI focus was asked for, and whether its "working" frame has been shown yet.
fn pending_key() -> egui::Id {
    egui::Id::unique("lightcraft-phone-blur-pending")
}

fn error_key() -> egui::Id {
    egui::Id::unique("lightcraft-phone-blur-error")
}

fn merge(app: &mut LightcraftApp, patch: Value, label: &str) {
    if let Err(e) = app.run("develop.merge", json!({"settings": {"lens_blur": patch}, "label": label})) {
        log::warn!("phone: lens blur {label}: {e}");
    }
}

/// The AI subject as the focus: a `mask.ai` subject mask, then Lens Blur on with that mask in focus.
fn ai_focus(app: &mut LightcraftApp, d: &DevelopSettings) -> Result<(), String> {
    let name = l(FOCUS_MASK_NAME).to_string();
    let out = app.run("mask.ai", json!({"kind": "subject", "name": name})).map_err(|e| e.to_string())?;
    let mask = out.get("activeMask").and_then(Value::as_u64).ok_or("the subject mask was not created")?;
    let mut patch = json!({"enabled": true, "focus_mask": mask});
    if d.lens_blur.amount == 0.0 {
        patch["amount"] = json!(50.0);
    }
    merge(app, patch, "Lens Blur Focus");
    Ok(())
}

pub(super) fn sheet(app: &mut LightcraftApp, ui: &mut egui::Ui, t: &Tokens, d: &DevelopSettings) {
    let ctx = ui.ctx().clone();
    let b = &d.lens_blur;

    // the AI focus asked for last frame runs now that "Memproses…" is on screen
    if let Some(shown) = ctx.data(|m| m.get_temp::<bool>(pending_key())) {
        if shown {
            ctx.data_mut(|m| m.remove::<bool>(pending_key()));
            let err = ai_focus(app, d).err().map(|e| super::masks::explain(&e));
            ctx.data_mut(|m| m.insert_temp(error_key(), err));
        } else {
            ctx.data_mut(|m| m.insert_temp(pending_key(), true));
        }
        ctx.request_repaint();
    }
    let busy = ctx.data(|m| m.get_temp::<bool>(pending_key())).is_some();

    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        if chip(ui, t, "Nyala", b.enabled) && !b.enabled {
            // switched on the first time: a visible starting amount
            let mut patch = json!({"enabled": true});
            if b.amount == 0.0 {
                patch["amount"] = json!(50.0);
            }
            merge(app, patch, "Lens Blur");
        }
        if chip(ui, t, "Mati", !b.enabled) && b.enabled {
            merge(app, json!({"enabled": false}), "Lens Blur");
        }
    });

    heading(ui, t, "Fokus (bagian yang tetap tajam)");
    let focus_mask = b.focus_mask.filter(|id| d.masks.iter().any(|m| m.id == *id));
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        if chip(ui, t, "Subjek AI", false) && !busy {
            ctx.data_mut(|m| {
                m.insert_temp(pending_key(), false);
                m.insert_temp::<Option<String>>(error_key(), None);
            });
            ctx.request_repaint();
        }
        for (text, shape, value) in [
            ("Otomatis", FocusShape::Auto, "auto"),
            ("Bulat", FocusShape::Round, "round"),
            ("Lebar", FocusShape::Wide, "wide"),
            ("Tinggi", FocusShape::Tall, "tall"),
        ] {
            let on = focus_mask.is_none() && b.shape == shape;
            if chip(ui, t, text, on) && !on {
                let mut patch = json!({"focus_mask": null, "shape": value, "area": null});
                if !b.enabled {
                    patch["enabled"] = json!(true);
                    if b.amount == 0.0 {
                        patch["amount"] = json!(50.0);
                    }
                }
                merge(app, patch, "Lens Blur Focus");
            }
        }
        // the photo's masks, any of which can be what stays sharp
        for m in &d.masks {
            let on = focus_mask == Some(m.id);
            if chip(ui, t, &m.name, on) && !on {
                let mut patch = json!({"focus_mask": m.id});
                if !b.enabled {
                    patch["enabled"] = json!(true);
                    if b.amount == 0.0 {
                        patch["amount"] = json!(50.0);
                    }
                }
                merge(app, patch, "Lens Blur Focus");
            }
        }
    });
    if busy {
        ui.label(egui::RichText::new(l("Memproses… (beberapa detik)")).font(t.font(14.0)).color(t.accent));
    } else if let Some(Some(e)) = ctx.data(|m| m.get_temp::<Option<String>>(error_key())) {
        ui.label(egui::RichText::new(e).font(t.font(14.0)).color(t.text_dim));
    }

    heading(ui, t, "Atur blur");
    slider(app, ui, t, "lensBlur.amount", "Jumlah blur", d);
    slider(app, ui, t, "lensBlur.boost", "Kilau bokeh", d);
    slider(app, ui, t, "lensBlur.transition", "Transisi", d);
}
