//! ⋮ → Tentang & lisensi: who made LightCraft, that this Android build is unofficial and changed, and
//! the full license texts (MIT, Apache-2.0, NOTICE, Inter's OFL) that Apache-2.0 §4 asks a
//! redistribution to carry.

use std::sync::atomic::{AtomicBool, Ordering};

use super::Tokens;

static ON: AtomicBool = AtomicBool::new(false);

pub fn shown() -> bool {
    ON.load(Ordering::Relaxed)
}

pub fn open() {
    ON.store(true, Ordering::Relaxed);
}

pub fn close() {
    ON.store(false, Ordering::Relaxed);
}

/// Version name of this build (set by the Android shell; empty elsewhere).
static VERSION: std::sync::OnceLock<String> = std::sync::OnceLock::new();

pub fn set_version(name: &str) {
    let _ = VERSION.set(name.to_owned());
}

const NOTICE: &str = include_str!("../../../../NOTICE");
const MIT: &str = include_str!("../../../../LICENSE-MIT");
const APACHE: &str = include_str!("../../../../LICENSE-APACHE");
const OFL_INTER: &str = include_str!("../../../../assets/fonts/OFL-Inter.txt");
const SKY_MIT: &str = include_str!("../../../../assets/ai-masks/LICENSE-sky-MIT.txt");
const YUNET_MIT: &str = include_str!("../../../../assets/ai-masks/LICENSE-yunet-MIT.txt");

const INTRO: &str = "Rona dibuat oleh Seaghost Creative (https://aplikasi.seaghostcreative.com/rona/) \
di atas LightCraft, editor foto sumber terbuka buatan ArtCraft Team dan para kontributor \
LightCraft (MIT/Apache-2.0).\n\
Kode sumber LightCraft: https://github.com/storytold/lightcraft\n\
Situs LightCraft: https://getartcraft.com/apps/lightcraft\n\n\
Rona bukan produk resmi LightCraft dan tidak dibuat, disponsori, atau didukung oleh ArtCraft \
Team. Laporkan masalah Rona ke Seaghost Creative, bukan ke ArtCraft Team.\n\n\
Saat memeriksa pembaruan, aplikasi mengirim versinya dan sebuah nomor acak pemasangan ke \
aplikasi.seaghostcreative.com, untuk menghitung berapa pemasangan yang dipakai dan versinya. Tidak \
ada data pribadi, foto, atau isi pustaka yang dikirim.\n\n\
Perubahan dari LightCraft v0.23.0 oleh Seaghost Creative:\n\
• aplikasi Android (apps/lightcraft-android) berdasarkan PR #2802 proyek LightCraft;\n\
• tampilan khusus HP (crates/ui-egui/src/phone.rs dan phone/): galeri, baris alat, lembar \
Preset, Otomatis, Cahaya, Warna, HSL, Efek, Gradasi, Detail, Optik, Kurva, Masker, Blur, Noda, \
Mata merah, Potong (termasuk bebas, luruskan dan perspektif otomatis), Tanda air, Riwayat dan \
Opsi simpan, tahan foto untuk melihat aslinya, salin/tempel edit, salinan virtual, menu, geser \
dua kali untuk keluar, layar ini;\n\
• simpan lewat jendela \"simpan sebagai\" Android, dialog teks, banner pembaruan;\n\
• masker AI di perangkat (langit, subjek, latar, wajah) tanpa unduhan: pelaksana model \
crates/faces/src/segnet.rs, perintah mask.ai (crates/engine/src/ai_masks.rs); pencari noda \
kulit memakai YuNet bawaan bila belum diunduh.\n\n\
Model AI bawaan (assets/ai-masks/):\n\
• langit: U²-Net-small oleh xiongzhu666, \
https://github.com/xiongzhu666/Sky-Segmentation-and-Post-processing (MIT); diubah dari format \
ncnn fp16 ke ONNX fp32, bobot tidak diubah;\n\
• subjek/latar: U²-Net-p oleh Xuebin Qin dkk., https://github.com/xuebinqin/U-2-Net \
(Apache-2.0), ekspor ONNX dari rembg (Daniel Gatis); subgraf bentuk dilipat jadi konstanta dan \
keluaran samping dibuang, bobot tidak diubah;\n\
• wajah: YuNet oleh Shiqi Yu dkk., OpenCV Zoo, \
https://github.com/opencv/opencv_zoo (MIT), tanpa perubahan.\n\
• bahasa Inggris sebagai bawaan, bahasa Indonesia bisa dipilih.\n\n\
LightCraft dilisensikan di bawah MIT ATAU Apache-2.0, sesuai pilihan Anda. Model subjek memakai \
Apache-2.0; model langit dan YuNet memakai MIT. Teks lengkapnya ada di bawah.";

const INTRO_EN: &str = "Rona is made by Seaghost Creative (https://aplikasi.seaghostcreative.com/rona/) \
on top of LightCraft, the open-source photo editor by the ArtCraft Team and the LightCraft \
contributors (MIT/Apache-2.0).\n\
LightCraft source code: https://github.com/storytold/lightcraft\n\
LightCraft website: https://getartcraft.com/apps/lightcraft\n\n\
Rona is not an official LightCraft product and is not made, sponsored or endorsed by the \
ArtCraft Team. Please report problems with Rona to Seaghost Creative, not to the ArtCraft Team.\n\n\
When it checks for updates, the app sends its version and a random install number to \
aplikasi.seaghostcreative.com, to count how many installs are in use and on which version. No \
personal data, photos or library contents are sent.\n\n\
Changes from LightCraft v0.23.0 by Seaghost Creative:\n\
• the Android app (apps/lightcraft-android), based on LightCraft PR #2802;\n\
• a phone layout (crates/ui-egui/src/phone.rs and phone/): gallery, tool row, the Presets, \
Auto, Light, Color, HSL, Effects, Grading, Detail, Optics, Curve, Masks, Blur, Spots, Red eye, \
Crop (free, automatic straightening and perspective included), Watermark, History and Save \
options sheets, hold the photo to see the original, copy/paste edits, virtual copies, menu, \
swipe back twice to exit, this screen;\n\
• saving through the Android \"save as\" window, text dialogs, update banner;\n\
• on-device AI masks (sky, subject, background, faces) with no download: the model runner \
crates/faces/src/segnet.rs and the mask.ai command (crates/engine/src/ai_masks.rs); the \
blemish finder uses the built-in YuNet when none was downloaded.\n\n\
Built-in AI models (assets/ai-masks/):\n\
• sky: U²-Net-small by xiongzhu666, \
https://github.com/xiongzhu666/Sky-Segmentation-and-Post-processing (MIT); converted from ncnn \
fp16 to ONNX fp32, weights unchanged;\n\
• subject/background: U²-Net-p by Xuebin Qin et al., https://github.com/xuebinqin/U-2-Net \
(Apache-2.0), ONNX export from rembg (Daniel Gatis); shape sub-graphs folded into constants and \
side outputs dropped, weights unchanged;\n\
• faces: YuNet by Shiqi Yu et al., OpenCV Zoo, https://github.com/opencv/opencv_zoo (MIT), \
unchanged.\n\
• English as the default language, with Indonesian to choose.\n\n\
LightCraft is licensed under MIT OR Apache-2.0, at your option. The subject model is under \
Apache-2.0; the sky model and YuNet are under MIT. The full texts are below.";

pub fn show(ctx: &egui::Context, t: &Tokens) {
    if !shown() {
        return;
    }
    let screen = ctx.content_rect();
    let top = screen.top() + super::TOP_BAR_H + super::TOP_INSET;
    egui::Area::new(egui::Id::new("lightcraft-phone-about"))
        .order(egui::Order::Foreground)
        .fixed_pos(egui::pos2(screen.left(), top))
        .show(ctx, |ui| {
            egui::Frame::NONE.fill(t.chrome).inner_margin(egui::Margin::same(14)).show(ui, |ui| {
                let w = screen.width() - 28.0;
                ui.set_width(w);
                ui.set_height(screen.bottom() - top - 28.0);
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(super::l("Tentang & lisensi")).font(t.semibold(18.0)).color(t.text));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let close = egui::RichText::new(super::l("Tutup")).font(t.semibold(15.0)).color(t.accent);
                        if ui.add_sized([84.0, 44.0], egui::Button::new(close)).clicked() {
                            super::about::close();
                        }
                    });
                });
                ui.add_space(6.0);
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    ui.set_width(w - 8.0);
                    let version = VERSION.get().map(String::as_str).unwrap_or("");
                    ui.label(
                        egui::RichText::new(format!("Rona {version}").trim().to_owned())
                            .font(t.semibold(16.0))
                            .color(t.accent),
                    );
                    ui.add_space(4.0);
                    ui.label(egui::RichText::new(if super::lang::english() { INTRO_EN } else { INTRO }).font(t.font(13.0)).color(t.text));
                    let en = super::lang::english();
                    for (title, body) in [
                        ("NOTICE", NOTICE),
                        (if en { "MIT licence (LightCraft)" } else { "Lisensi MIT (LightCraft)" }, MIT),
                        (if en { "Apache License 2.0 (LightCraft, subject model)" } else { "Apache License 2.0 (LightCraft, model subjek)" }, APACHE),
                        ("Font Inter: SIL Open Font License 1.1", OFL_INTER),
                        (if en { "Sky model: MIT licence" } else { "Model langit: lisensi MIT" }, SKY_MIT),
                        (if en { "YuNet face detector: MIT licence" } else { "Pendeteksi wajah YuNet: lisensi MIT" }, YUNET_MIT),
                    ] {
                        ui.add_space(14.0);
                        ui.label(egui::RichText::new(title).font(t.semibold(15.0)).color(t.accent));
                        ui.add_space(4.0);
                        ui.label(egui::RichText::new(body).font(t.font(11.0)).color(t.text_dim));
                    }
                    ui.add_space(24.0);
                });
            });
        });
}
