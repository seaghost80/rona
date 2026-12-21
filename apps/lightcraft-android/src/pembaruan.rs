#![cfg(target_os = "android")]

//! Update banner for this sideloaded build: there is no store to deliver updates, so the app asks
//! `lightcraft-versi.json` on aplikasi.seaghostcreative.com at start-up and then every hour, and when
//! that file names a newer `kode` (Android versionCode) it shows a banner whose button opens the
//! APK link in the browser. Failures (offline, bad JSON) are logged and otherwise silent.
//!
//! The file: `{"kode": 24, "nama": "0.24.0-android", "url": "https://…/lightcraft-….apk", "catatan": "…"}`.

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use lightcraft_fetch::http::{Limits, Url, get};

/// Where the newest version is announced.
const ALAMAT: &str = "https://aplikasi.seaghostcreative.com/unduh/rona-versi.json";
/// How often a running app asks again.
const JEDA: Duration = Duration::from_secs(60 * 60);
/// The announcement is a few hundred bytes; anything larger is not ours.
const BATAS: usize = 64 * 1024;

/// This build's versionCode: the same file `android/app/build.gradle` reads.
pub fn kode_ini() -> u32 {
    include_str!("../versi-kode.txt").trim().parse().unwrap_or(0)
}

/// A newer version than the one running.
#[derive(Clone, Debug)]
pub struct Info {
    pub kode: u32,
    pub nama: String,
    pub url: String,
    pub catatan: String,
}

/// Shared between the checker thread and the UI.
#[derive(Default)]
pub struct Keadaan {
    pub baru: Option<Info>,
    /// The person closed the banner for this `kode`; a later version shows it again.
    pub ditutup: Option<u32>,
}

pub type Bersama = Arc<Mutex<Keadaan>>;

/// Start the checker thread. `wake` asks the UI for a frame so the banner appears without a touch.
pub fn mulai(keadaan: Bersama, wake: fn(), data_dir: std::path::PathBuf) {
    std::thread::spawn(move || {
        // The check carries this install's random number and version, so the site can count how
        // many installs are in use and on which version. No personal data: the number is made here
        // from random bytes and means nothing outside this count.
        let alamat = format!("{ALAMAT}?v={}&id={}", kode_ini(), nomor_pemasangan(&data_dir));
        // Let the app finish starting before using the network.
        std::thread::sleep(Duration::from_secs(5));
        loop {
            match periksa(&alamat) {
                Ok(Some(info)) => {
                    log::info!("lightcraft-android: update available: {} (kode {})", info.nama, info.kode);
                    if let Ok(mut k) = keadaan.lock() {
                        k.baru = Some(info);
                    }
                    wake();
                }
                Ok(None) => log::info!("lightcraft-android: up to date (kode {})", kode_ini()),
                Err(e) => log::info!("lightcraft-android: update check failed: {e}"),
            }
            std::thread::sleep(JEDA);
        }
    });
}

/// This install's random number (32 hex digits), made once and kept in the app's own data folder.
fn nomor_pemasangan(data_dir: &std::path::Path) -> String {
    let path = data_dir.join("pemasangan-id");
    if let Ok(id) = std::fs::read_to_string(&path) {
        let id = id.trim();
        if id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit()) {
            return id.to_owned();
        }
    }
    let mut bytes = [0u8; 16];
    let random = std::fs::File::open("/dev/urandom").and_then(|mut f| std::io::Read::read_exact(&mut f, &mut bytes));
    if random.is_err() {
        return "0".repeat(32);
    }
    let id: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    if let Err(e) = std::fs::write(&path, &id) {
        log::warn!("lightcraft-android: cannot write {}: {e}", path.display());
    }
    id
}

fn periksa(alamat: &str) -> Result<Option<Info>, String> {
    let url = Url::parse(alamat).map_err(|e| format!("{e:?}"))?;
    let cancel = AtomicBool::new(false);
    let limits = Limits {
        connect: Duration::from_secs(10),
        stall: Duration::from_secs(10),
        cancel: &cancel,
        deadline: Some(Instant::now() + Duration::from_secs(30)),
    };
    let mut resp = get(&url, &[("Cache-Control", "no-cache".to_string())], &limits).map_err(|e| format!("{e:?}"))?;
    if resp.status != 200 {
        return Err(format!("HTTP {}", resp.status));
    }
    let mut isi = Vec::new();
    let mut buf = [0u8; 8192];
    loop {
        let n = resp.read(&mut buf, &limits).map_err(|e| format!("{e:?}"))?;
        if n == 0 {
            break;
        }
        isi.extend_from_slice(&buf[..n]);
        if isi.len() > BATAS {
            return Err("announcement too large".into());
        }
    }
    let v: serde_json::Value = serde_json::from_slice(&isi).map_err(|e| e.to_string())?;
    let kode = v.get("kode").and_then(serde_json::Value::as_u64).ok_or("no kode")? as u32;
    let url = v.get("url").and_then(serde_json::Value::as_str).ok_or("no url")?.to_string();
    if !url.starts_with("https://") {
        return Err("url is not https".into());
    }
    if kode <= kode_ini() {
        return Ok(None);
    }
    let teks = |k: &str| v.get(k).and_then(serde_json::Value::as_str).unwrap_or_default().to_string();
    Ok(Some(Info { kode, nama: teks("nama"), url, catatan: teks("catatan") }))
}

/// Draw the banner when there is a newer version the person has not closed. Returns the link to
/// open when they pressed "Unduh".
pub fn banner(ctx: &egui::Context, keadaan: &Bersama) -> Option<String> {
    let info = {
        let k = keadaan.lock().ok()?;
        let info = k.baru.clone()?;
        if k.ditutup == Some(info.kode) {
            return None;
        }
        info
    };
    let mut buka = None;
    let mut tutup = false;
    egui::Area::new(egui::Id::unique("lightcraft-android-pembaruan"))
        .order(egui::Order::Foreground)
        .anchor(egui::Align2::CENTER_BOTTOM, egui::vec2(0.0, -24.0))
        .show(ctx, |ui| {
            // bright amber with black text: it must stand out from the dark editor behind it
            let amber = egui::Color32::from_rgb(0xF5, 0xB3, 0x2E);
            let ink = egui::Color32::from_rgb(0x14, 0x10, 0x08);
            let l = lightcraft_ui_egui::phone::l;
            egui::Frame::NONE
                .fill(amber)
                .stroke(egui::Stroke::new(2.0, egui::Color32::WHITE))
                .corner_radius(14)
                .shadow(egui::epaint::Shadow { offset: [0, 6], blur: 18, spread: 2, color: egui::Color32::from_black_alpha(160) })
                .inner_margin(egui::Margin::same(16))
                .show(ui, |ui| {
                    ui.set_max_width((ctx.viewport_rect().width() - 32.0).min(460.0));
                    ui.label(egui::RichText::new(format!("{} {}", l("Versi baru Rona tersedia:"), info.nama)).size(17.0).strong().color(ink));
                    if !info.catatan.is_empty() {
                        ui.label(egui::RichText::new(&info.catatan).size(14.0).color(ink));
                    }
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 10.0;
                        let unduh = egui::Button::new(egui::RichText::new(l("Unduh pembaruan")).size(16.0).strong().color(egui::Color32::WHITE))
                            .fill(ink)
                            .corner_radius(10)
                            .min_size(egui::vec2(170.0, 44.0));
                        if ui.add(unduh).clicked() {
                            buka = Some(info.url.clone());
                        }
                        let nanti = egui::Button::new(egui::RichText::new(l("Nanti")).size(16.0).color(ink))
                            .fill(egui::Color32::TRANSPARENT)
                            .stroke(egui::Stroke::new(1.5, ink))
                            .corner_radius(10)
                            .min_size(egui::vec2(90.0, 44.0));
                        if ui.add(nanti).clicked() {
                            tutup = true;
                        }
                    });
                });
        });
    if tutup || buka.is_some() {
        if let Ok(mut k) = keadaan.lock() {
            k.ditutup = Some(info.kode);
        }
    }
    buka
}
