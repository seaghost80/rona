//! The phone layout's Simpan sheet, after a mobile photo editor's export menu: two one-tap saves
//! (a small JPEG for sharing, a full-size JPEG) and "export as" with the file type, size, quality,
//! colour space, sharpening, metadata, location and watermark. The choices are kept in the host's
//! data directory between launches; Menu ▸ Simpan langsung saves with them as they stand.

use egui::{Align2, Rect, Sense, vec2};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{HOST, Tokens, chip, heading, lang::l};

/// File types offered on a phone (what galleries open).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Format {
    #[default]
    Jpeg,
    Png,
    Tiff,
}

impl Format {
    fn engine(self) -> &'static str {
        match self {
            Format::Jpeg => "jpeg",
            Format::Png => "png",
            Format::Tiff => "tiff",
        }
    }

    /// The saved file's extension (the system picker reads the type from it).
    pub(super) fn ext(self) -> &'static str {
        match self {
            Format::Jpeg => "jpg",
            Format::Png => "png",
            Format::Tiff => "tif",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Prefs {
    format: Format,
    /// The long edge in pixels; 0 keeps the photo's own size.
    long_edge: u32,
    /// JPEG quality, 1..100.
    quality: u8,
    /// Display P3 instead of sRGB.
    p3: bool,
    /// Output sharpening for screens.
    sharpen: bool,
    /// `all`, `copyright` or `none` (the engine's metadata policies).
    metadata: Metadata,
    remove_location: bool,
    /// The watermark tool's mark goes on (when it is set up and switched on there).
    watermark: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Metadata {
    #[default]
    All,
    Copyright,
    None,
}

impl Default for Prefs {
    fn default() -> Self {
        Prefs {
            format: Format::Jpeg,
            long_edge: 0,
            quality: 92,
            p3: false,
            sharpen: false,
            metadata: Metadata::All,
            remove_location: false,
            watermark: true,
        }
    }
}

impl Prefs {
    /// The quick "small JPEG" save: 2048 px, sRGB, sharpened for screens.
    fn small(self) -> Self {
        Prefs { format: Format::Jpeg, long_edge: 2048, quality: 85, p3: false, sharpen: true, ..self }
    }

    /// The quick full-size JPEG save.
    fn full(self) -> Self {
        Prefs { format: Format::Jpeg, long_edge: 0, quality: 92, ..self }
    }

    pub(super) fn format(&self) -> Format {
        self.format
    }

    pub(super) fn watermark(&self) -> bool {
        self.watermark
    }
}

const FILE: &str = "phone-save.json";

const SIZES: [(u32, &str); 4] = [(0, "Asli"), (4096, "4096 px"), (2048, "2048 px"), (1080, "1080 px")];
const QUALITIES: [(u8, &str); 3] = [(92, "Terbaik"), (80, "Sedang"), (65, "Hemat")];
const FORMATS: [(Format, &str); 3] = [(Format::Jpeg, "JPG"), (Format::Png, "PNG"), (Format::Tiff, "TIFF")];
const METADATA: [(Metadata, &str); 3] = [(Metadata::All, "Semua"), (Metadata::Copyright, "Hak cipta saja"), (Metadata::None, "Tanpa metadata")];

fn key() -> egui::Id {
    egui::Id::unique("lightcraft-phone-save-options")
}

pub(super) fn prefs(ctx: &egui::Context) -> Prefs {
    if let Some(p) = ctx.data(|d| d.get_temp::<Prefs>(key())) {
        return p;
    }
    let p = HOST
        .get()
        .and_then(|h| std::fs::read_to_string(h.data_dir.join(FILE)).ok())
        .and_then(|text| serde_json::from_str::<Prefs>(&text).ok())
        .unwrap_or_default();
    ctx.data_mut(|d| d.insert_temp(key(), p));
    p
}

fn store(ctx: &egui::Context, p: Prefs) {
    if let Some(h) = HOST.get()
        && let Ok(text) = serde_json::to_string_pretty(&p)
        && let Err(e) = std::fs::write(h.data_dir.join(FILE), text)
    {
        log::warn!("phone: cannot keep the save options: {e}");
    }
    ctx.data_mut(|d| d.insert_temp(key(), p));
}

/// `p`'s choices, added to `app.export`'s parameters.
pub(super) fn apply(p: &Prefs, params: &mut Value) {
    params["format"] = json!(p.format.engine());
    if p.format == Format::Jpeg {
        params["quality"] = json!(p.quality.clamp(1, 100));
    }
    if p.long_edge > 0 {
        params["longEdge"] = json!(p.long_edge);
        params["dontEnlarge"] = json!(true);
    }
    params["colorSpace"] = json!(if p.p3 { "displayP3" } else { "srgb" });
    params["sharpen"] = json!(if p.sharpen { "screen" } else { "none" });
    params["metadata"] = json!(match p.metadata {
        Metadata::All => "all",
        Metadata::Copyright => "copyright",
        Metadata::None => "none",
    });
    params["removeLocation"] = json!(p.remove_location);
}

/// A row of choices; true when one was tapped.
fn choices<T: Copy + PartialEq>(ui: &mut egui::Ui, t: &Tokens, options: &[(T, &str)], value: &mut T) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        for (v, label) in options {
            if chip(ui, t, label, *value == *v) {
                *value = *v;
            }
        }
    });
}

/// A wide button: `accent` fills it (the sheet's main action).
fn wide(ui: &mut egui::Ui, t: &Tokens, title: &str, detail: &str, accent: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), if detail.is_empty() { 46.0 } else { 54.0 }), Sense::click());
    let p = ui.painter();
    let (fill, text) = if accent { (t.accent, egui::Color32::BLACK) } else { (t.canvas, t.text) };
    let fill = if resp.is_pointer_button_down_on() { fill.gamma_multiply(0.75) } else { fill };
    p.rect_filled(rect, 12.0, fill);
    if !accent {
        p.rect_stroke(rect, 12.0, egui::Stroke::new(1.0, t.divider), egui::StrokeKind::Inside);
    }
    if detail.is_empty() {
        p.text(rect.center(), Align2::CENTER_CENTER, l(title), t.semibold(15.0), text);
    } else {
        let inner = Rect::from_min_max(rect.min + vec2(16.0, 0.0), rect.max);
        p.text(pos(inner, 0.36), Align2::LEFT_CENTER, l(title), t.semibold(15.0), text);
        p.text(pos(inner, 0.70), Align2::LEFT_CENTER, l(detail), t.font(12.5), t.text_dim);
    }
    resp.clicked()
}

fn pos(r: Rect, y: f32) -> egui::Pos2 {
    egui::pos2(r.left(), r.top() + r.height() * y)
}

/// The Simpan sheet. Returns the choices to save with when a save was tapped.
pub(super) fn sheet(ui: &mut egui::Ui, t: &Tokens) -> Option<Prefs> {
    let ctx = ui.ctx().clone();
    let mut p = prefs(&ctx);
    let before = p;
    let mut save = None;

    heading(ui, t, "Simpan cepat");
    ui.add_space(4.0);
    if wide(ui, t, "JPG kecil", "2048 px · untuk WhatsApp dan media sosial", false) {
        save = Some(p.small());
    }
    ui.add_space(6.0);
    if wide(ui, t, "JPG ukuran penuh", "Ukuran asli · kualitas terbaik", false) {
        save = Some(p.full());
    }

    ui.add_space(10.0);
    heading(ui, t, "Ekspor sebagai");
    heading(ui, t, "Jenis file");
    choices(ui, t, &FORMATS, &mut p.format);
    heading(ui, t, "Ukuran (sisi terpanjang)");
    choices(ui, t, &SIZES, &mut p.long_edge);
    if p.format == Format::Jpeg {
        heading(ui, t, "Kualitas JPEG");
        choices(ui, t, &QUALITIES, &mut p.quality);
    }
    heading(ui, t, "Ruang warna");
    choices(ui, t, &[(false, "sRGB"), (true, "Display P3")], &mut p.p3);
    heading(ui, t, "Penajaman keluaran");
    choices(ui, t, &[(false, "Tidak"), (true, "Untuk layar")], &mut p.sharpen);
    heading(ui, t, "Metadata");
    choices(ui, t, &METADATA, &mut p.metadata);
    ui.add_space(6.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        if chip(ui, t, "Hapus info lokasi", p.remove_location) {
            p.remove_location = !p.remove_location;
        }
        if chip(ui, t, "Tanda air", p.watermark) {
            p.watermark = !p.watermark;
        }
    });
    ui.add_space(4.0);
    ui.label(
        egui::RichText::new(l("Tanda air diatur di alat Tanda air. sRGB paling aman untuk dibagikan; Display P3 untuk layar HP yang mendukung."))
            .font(t.font(12.5))
            .color(t.text_dim),
    );
    ui.add_space(10.0);
    if wide(ui, t, "Simpan", "", true) {
        save = Some(p);
    }
    ui.add_space(16.0);
    if p != before {
        store(&ctx, p);
    }
    save
}
