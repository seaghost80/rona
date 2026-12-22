//! Phone layout (the Android build): a compact top bar, the tools in a row along the bottom and
//! the chosen tool's controls in a sheet just above them, the way phone photo editors are laid out.
//!
//! Everything a finger touches here is a plain egui widget. The desktop panels are built from the
//! framework's own controls, which do not answer a tap on a phone, so the sheet does not show them:
//! it drives the engine with the same commands those panels send (`develop.set`, `preset.apply`,
//! `crop.set`, `app.export`, …).

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use egui::{Align2, Color32, Rect, Sense, Vec2, pos2, vec2};
use serde_json::{Value, json};

use crate::LightcraftApp;
use crate::icons::{Icon, paint};
use crate::state::{RightPanel, ViewMode};
use crate::theme::Tokens;
use lightcraft_develop::controls;

static ON: AtomicBool = AtomicBool::new(false);

// In tests the phone layout is per thread: a phone test must not turn it on for the desktop tests
// running beside it in the same process.
#[cfg(test)]
thread_local! {
    static ON_HERE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Use the phone layout for this process (called once by the Android shell before the first frame).
pub fn enable() {
    #[cfg(test)]
    ON_HERE.with(|on| on.set(true));
    #[cfg(not(test))]
    ON.store(true, Ordering::Relaxed);
}

/// Whether the phone layout is in use.
pub fn enabled() -> bool {
    #[cfg(test)]
    if ON_HERE.with(|on| on.get()) {
        return true;
    }
    ON.load(Ordering::Relaxed)
}

/// Where a saved photo goes: the host gets the file name, answers the path the export should write
/// and publishes the file once it is written (on Android: the system "save as" picker).
type SaveHook = Box<dyn Fn(&str) -> Option<String> + Send + Sync>;
static SAVE: OnceLock<SaveHook> = OnceLock::new();

/// Install the host's save hook (see [`SaveHook`]).
pub fn set_save_hook(hook: SaveHook) {
    let _ = SAVE.set(hook);
}

/// What the host does for the phone layout's watermark: where its settings and graphic are kept,
/// how a graphic is picked and how text is typed (egui has no soft keyboard on Android). Both
/// answer later through [`reply`].
pub struct Host {
    pub data_dir: std::path::PathBuf,
    pub pick_image: Box<dyn Fn() + Send + Sync>,
    /// `(title, current text)`.
    pub ask_text: Box<dyn Fn(&str, &str) + Send + Sync>,
}
static HOST: OnceLock<Host> = OnceLock::new();

/// Install the host (see [`Host`]).
pub fn set_host(host: Host) {
    let _ = HOST.set(host);
}

/// A host's answer, from any thread (wake the UI after it).
#[derive(Clone, Debug)]
pub enum Reply {
    /// The picked graphic's path.
    Image(String),
    /// The typed text.
    Text(String),
}
static REPLIES: std::sync::Mutex<Vec<Reply>> = std::sync::Mutex::new(Vec::new());

/// Hand the phone layout a host's answer (see [`Reply`]).
pub fn reply(r: Reply) {
    REPLIES.lock().unwrap_or_else(|e| e.into_inner()).push(r);
}

/// Photos handed to the app from outside (a gallery's "Open with" / "Share"), already copied into
/// the app's own storage by the host: imported and opened on the next frame.
static OPENED: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// Open these files in the app (from any thread; wake the UI after it).
pub fn open_files(paths: Vec<String>) {
    OPENED.lock().unwrap_or_else(|e| e.into_inner()).extend(paths);
}

/// Import what [`open_files`] handed over and open the first photo for editing. A photo the library
/// already has (opened from the gallery a second time) is opened as it is, and the extra copy goes.
fn open_handed(app: &mut LightcraftApp, ctx: &egui::Context) {
    let paths = std::mem::take(&mut *OPENED.lock().unwrap_or_else(|e| e.into_inner()));
    if paths.is_empty() {
        return;
    }
    let report = match app.run("library.import", json!({"paths": paths})) {
        Ok(r) => r,
        Err(e) => {
            log::warn!("phone: opening {paths:?}: {e}");
            app.toast(ctx, format!("{}: {e}", l("Foto tidak bisa dibuka")));
            return;
        }
    };
    let ids = |key: &str, field: Option<&str>| -> Vec<u64> {
        report[key]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|v| match field {
                Some(f) => v[f].as_u64(),
                None => v.as_u64(),
            })
            .collect()
    };
    let mut open = ids("imported", None);
    open.extend(ids("restored", None));
    open.extend(ids("duplicates", Some("existing")));
    for dup in report["duplicates"].as_array().into_iter().flatten() {
        if dup["existing"].is_u64()
            && let Some(path) = dup["path"].as_str()
            && paths.iter().any(|p| p == path)
        {
            let _ = std::fs::remove_file(path);
        }
    }
    let Some(&first) = open.first() else {
        log::warn!("phone: nothing to open from {paths:?}: {report}");
        app.toast(ctx, l("Foto tidak bisa dibuka"));
        return;
    };
    if let Err(e) = app.run("library.select", json!({"ids": [first]})) {
        log::warn!("phone: library.select: {e}");
    }
    close_sheet(app, ctx);
    app.ui.view = ViewMode::Detail;
    ctx.request_repaint();
}

fn take_replies() -> Vec<Reply> {
    std::mem::take(&mut *REPLIES.lock().unwrap_or_else(|e| e.into_inner()))
}

pub mod about;
mod blur;
mod lang;
mod masks;
mod retouch;
mod saving;
mod watermark;
pub use lang::l;

/// ✓ on the watermark sheet (tests).
#[cfg(test)]
pub(crate) fn watermark_confirm(ctx: &egui::Context) {
    watermark::confirm(ctx);
}

/// The watermark the next save would carry (tests).
#[cfg(test)]
pub(crate) fn watermark_export(ctx: &egui::Context) -> Option<Value> {
    watermark::for_export(ctx)
}

/// Room left above the top bar (the camera cutout) and below the tool row (the system gesture bar).
const TOP_INSET: f32 = 8.0;
const BOTTOM_INSET: f32 = 18.0;
const TOP_BAR_H: f32 = 52.0;
const TOOL_W: f32 = 68.0;
const TOOL_H: f32 = 62.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Tool {
    Presets,
    Auto,
    Light,
    Color,
    Hsl,
    Effects,
    Grading,
    Detail,
    Optics,
    Curve,
    Masks,
    Blur,
    Retouch,
    RedEye,
    Crop,
    Watermark,
    History,
    /// The save options (opened from the ⋮ menu, not in the tool row).
    SaveOptions,
}

const TOOLS: [(Tool, Icon, &str); 17] = [
    (Tool::Presets, Icon::Presets, "Preset"),
    (Tool::Auto, Icon::Edited, "Otomatis"),
    (Tool::Light, Icon::Sun, "Cahaya"),
    (Tool::Color, Icon::Circle, "Warna"),
    (Tool::Hsl, Icon::Picker, "HSL"),
    (Tool::Effects, Icon::Sky, "Efek"),
    (Tool::Grading, Icon::GradeAll, "Gradasi"),
    (Tool::Detail, Icon::Target, "Detail"),
    (Tool::Optics, Icon::Single, "Optik"),
    (Tool::Curve, Icon::Curve, "Kurva"),
    (Tool::Masks, Icon::Mask, "Masker"),
    (Tool::Blur, Icon::Radial, "Blur"),
    (Tool::Retouch, Icon::Eraser, "Noda"),
    (Tool::RedEye, Icon::Eye, "Mata merah"),
    (Tool::Crop, Icon::Crop, "Potong"),
    (Tool::Watermark, Icon::Pencil, "Watermark"),
    (Tool::History, Icon::Clock, "Riwayat"),
];

fn tool_key() -> egui::Id {
    egui::Id::unique("lightcraft-phone-tool")
}

fn menu_key() -> egui::Id {
    egui::Id::unique("lightcraft-phone-menu")
}

fn menu_opened_key() -> egui::Id {
    egui::Id::unique("lightcraft-phone-menu-opened")
}

/// Open or close the ⋮ menu, noting the frame: the tap that opened it must not close it again.
fn toggle_menu(ctx: &egui::Context) {
    let frame = ctx.cumulative_frame_nr();
    ctx.data_mut(|d| {
        let open = d.get_temp::<bool>(menu_key()).unwrap_or(false);
        d.insert_temp(menu_key(), !open);
        d.insert_temp(menu_opened_key(), frame);
    });
}

fn current_tool(ctx: &egui::Context) -> Option<Tool> {
    ctx.data(|d| d.get_temp::<Option<Tool>>(tool_key())).flatten()
}

fn set_tool(ctx: &egui::Context, tool: Option<Tool>) {
    ctx.data_mut(|d| d.insert_temp(tool_key(), tool));
}

/// The whole window in the phone layout.
pub(crate) fn show(app: &mut LightcraftApp, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    let t = Tokens::get(&ctx);
    // no filmstrip on a phone: the photo gets the room
    app.ui.filmstrip = false;
    app.ui.presets = false;
    crate::docking::keep_synced(app);
    open_handed(app, &ctx);
    watermark::poll(app, &ctx);
    let editing = matches!(app.ui.view, ViewMode::Detail);
    if !editing && current_tool(&ctx).is_some() {
        close_sheet(app, &ctx);
    }
    // a panel mode left from the desktop panels (restored settings) has no sheet here
    if app.ui.right != RightPanel::None && current_tool(&ctx).and_then(tool_panel) != Some(app.ui.right) {
        close_sheet(app, &ctx);
    }

    let bar = egui::Frame::NONE.fill(t.chrome).stroke(egui::Stroke::new(1.0, t.divider));
    egui::Panel::top("phone_top")
        .exact_size(TOP_BAR_H + TOP_INSET)
        .resizable(false)
        .frame(bar.inner_margin(egui::Margin { left: 6, right: 6, top: TOP_INSET as i8, bottom: 0 }))
        .show(ui, |ui| top_bar(app, ui, &t, editing));

    egui::Panel::bottom("phone_tools")
        .exact_size(TOOL_H + BOTTOM_INSET + 6.0)
        .resizable(false)
        .frame(bar.inner_margin(egui::Margin { left: 0, right: 0, top: 6, bottom: BOTTOM_INSET as i8 }))
        .show(ui, |ui| if editing { tool_row(app, ui) } else { library_row(app, ui) });

    if editing && let Some(tool) = current_tool(&ctx) {
        let pulled = ctx.data(|d| d.get_temp::<f32>(pull_key())).unwrap_or(0.0);
        let height = ((ctx.viewport_rect().height() * 0.40).max(230.0) - pulled).max(40.0);
        egui::Panel::bottom("phone_sheet")
            .exact_size(height)
            .resizable(false)
            .frame(egui::Frame::NONE.fill(t.chrome).inner_margin(egui::Margin { left: 14, right: 14, top: 8, bottom: 4 }))
            .show(ui, |ui| sheet(app, ui, &t, tool));
    }

    let bg = if editing { t.canvas } else { t.grid_bg };
    // with the menu or the diagnostics over it, a tap meant for them must not reach the photos
    let covered = ctx.data(|d| d.get_temp::<bool>(menu_key()).unwrap_or(false)) || diag::shown() || about::shown();
    egui::CentralPanel::default().frame(egui::Frame::NONE.fill(bg)).show(ui, |ui| {
        if covered {
            ui.disable();
        }
        crate::panels::library_problem::banner(app, ui);
        match app.ui.view {
            ViewMode::Detail => {
                let (original, lifted) = hold_for_original(app, ui);
                crate::panels::detail::show(app, ui);
                if original {
                    original_badge(ui, &t);
                }
                // the lift ending a hold is no tap: it leaves the zoom as it was
                if let Some((zoom, pan)) = lifted {
                    app.ui.zoom = zoom;
                    app.ui.pan = pan;
                }
                let tool = current_tool(ui.ctx());
                if tool != Some(Tool::Crop) {
                    watermark::overlay(app, ui, &t, tool == Some(Tool::Watermark));
                }
            }
            ViewMode::PhotoGrid | ViewMode::SquareGrid => photo_grid(app, ui, &t),
            ViewMode::Compare => crate::panels::compare::show_compare(app, ui),
            ViewMode::Survey => crate::panels::compare::show_survey(app, ui),
            ViewMode::Reference => crate::panels::compare::show_reference(app, ui),
            ViewMode::People => crate::panels::people::show(app, ui),
            ViewMode::Map => crate::panels::map::show(app, ui),
        }
    });

    menu(app, &ctx, &t);
    back_key(app, &ctx);
    diag::show(app, &ctx, &t);
    about::show(&ctx, &t);
}

/// How long a finger rests on the photo before it shows the original (seconds).
const HOLD_FOR_ORIGINAL: f64 = 0.35;
/// How far (points) a resting finger may wander and still hold the original: a finger on glass
/// is never quite still.
const HOLD_STILL: f32 = 16.0;

/// The original (before any edit) while a finger rests on the photo, without moving, in tools that
/// don't use the photo for touches; the view goes back to the edit when it lifts. Returns whether
/// the original shows this frame, and on the frame the finger lifts, the zoom and pan to keep.
fn hold_for_original(app: &mut LightcraftApp, ui: &egui::Ui) -> (bool, Option<(crate::state::Zoom, (f32, f32))>) {
    let ctx = ui.ctx();
    let area = ui.max_rect();
    let key = egui::Id::unique("lightcraft-phone-original");
    let free = current_tool(ctx).is_none_or(|t| tool_panel(t).is_none() && t != Tool::Watermark);
    let held = free
        && ctx.input(|i| {
            i.pointer.primary_down()
                // (not `is_decidedly_dragging`: egui turns every press longer than its click time,
                // 0.8 s, into a drag, which ended the hold under a still finger)
                && i.pointer.press_origin().is_some_and(|p| {
                    area.contains(p) && i.pointer.latest_pos().is_some_and(|at| at.distance(p) <= HOLD_STILL)
                })
                && i.pointer.press_start_time().is_some_and(|t0| i.time - t0 >= HOLD_FOR_ORIGINAL)
                && i.multi_touch().is_none()
        });
    type Saved = (crate::state::BeforeAfter, crate::state::Zoom, (f32, f32));
    let saved = ctx.data(|d| d.get_temp::<Saved>(key));
    let mut lifted = None;
    if held {
        if saved.is_none() {
            ctx.data_mut(|d| d.insert_temp::<Saved>(key, (app.ui.before_after, app.ui.zoom, app.ui.pan)));
        }
        app.ui.before_after = crate::state::BeforeAfter::Original;
    } else if let Some((mode, zoom, pan)) = saved {
        app.ui.before_after = mode;
        lifted = Some((zoom, pan));
        ctx.data_mut(|d| d.remove::<Saved>(key));
    }
    // a resting finger asks for no events: wake up when the hold is long enough
    if free && !held && ctx.input(|i| i.pointer.primary_down()) {
        ctx.request_repaint_after(std::time::Duration::from_millis(60));
    }
    (held, lifted)
}

/// "Asli" over the photo while the original shows.
fn original_badge(ui: &egui::Ui, t: &Tokens) {
    let area = ui.max_rect();
    let text = l("Asli (sebelum diedit)");
    let galley = ui.painter().layout_no_wrap(text.to_owned(), t.semibold(14.0), Color32::WHITE);
    let rect = Rect::from_center_size(pos2(area.center().x, area.top() + 24.0), galley.size() + vec2(24.0, 12.0));
    ui.painter().rect_filled(rect, 14.0, Color32::from_black_alpha(170));
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, text, t.semibold(14.0), Color32::WHITE);
}

/// Columns of the phone's photo grid.
const GRID_COLUMNS: usize = 3;
/// Space between its cells.
const GRID_GAP: f32 = 3.0;

/// The photos as a grid of squares, scrolled up and down with a finger; a tap opens one for editing.
fn photo_grid(app: &mut LightcraftApp, ui: &mut egui::Ui, t: &Tokens) {
    let (_, ids) = app.session.visible_shared();
    if ids.is_empty() {
        ui.centered_and_justified(|ui| {
            ui.label(egui::RichText::new(l("Belum ada foto. Ketuk Impor untuk menambah.")).font(t.font(15.0)).color(t.text_dim));
        });
        return;
    }
    let width = ui.available_width();
    let cell = ((width - GRID_GAP * (GRID_COLUMNS as f32 - 1.0)) / GRID_COLUMNS as f32).floor();
    let rows = ids.len().div_ceil(GRID_COLUMNS);
    let ppp = ui.ctx().pixels_per_point();
    let size = if cell * ppp <= 256.0 { 256 } else { 384 };
    let active = app.session.active();
    let mut open = None;
    egui::ScrollArea::vertical().id_salt("phone-grid").auto_shrink([false, false]).show_rows(ui, cell + GRID_GAP, rows, |ui, range| {
        for row in range {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing = vec2(GRID_GAP, GRID_GAP);
                for col in 0..GRID_COLUMNS {
                    let Some(&id) = ids.get(row * GRID_COLUMNS + col) else { break };
                    let (rect, resp) = ui.allocate_exact_size(vec2(cell, cell), Sense::click());
                    crate::panels::grid::request_thumb(app, id, size, 10);
                    let painter = ui.painter_at(rect);
                    if let Some(tex) = app.renderer.thumb(id) {
                        // fill the square: crop the longer side
                        let [tw, th] = tex.size;
                        let (tw, th) = (tw.max(1) as f32, th.max(1) as f32);
                        let uv = if tw > th {
                            let m = (1.0 - th / tw) / 2.0;
                            Rect::from_min_max(pos2(m, 0.0), pos2(1.0 - m, 1.0))
                        } else {
                            let m = (1.0 - tw / th) / 2.0;
                            Rect::from_min_max(pos2(0.0, m), pos2(1.0, 1.0 - m))
                        };
                        painter.image(tex.id(), rect, uv, Color32::WHITE);
                    } else {
                        painter.rect_filled(rect, 0.0, t.chrome);
                    }
                    if resp.is_pointer_button_down_on() {
                        painter.rect_filled(rect, 0.0, Color32::from_black_alpha(70));
                    }
                    if active == Some(id) {
                        painter.rect_stroke(rect.shrink(1.5), 0.0, egui::Stroke::new(3.0, t.accent), egui::StrokeKind::Inside);
                    }
                    if app.session.catalog.photo(id).is_some_and(|p| p.is_edited()) {
                        paint(
                            &painter,
                            Rect::from_center_size(rect.right_bottom() - vec2(14.0, 14.0), Vec2::splat(16.0)),
                            Icon::Sliders,
                            Color32::WHITE,
                        );
                    }
                    if resp.clicked() {
                        open = Some(id);
                    }
                }
            });
        }
    });
    if let Some(id) = open {
        if let Err(e) = app.run("library.select", json!({"ids": [id.0]})) {
            log::warn!("phone: library.select: {e}");
        }
        app.ui.view = ViewMode::Detail;
        ui.ctx().request_repaint();
    }
}

/// Open the Simpan sheet (the photo opened for it when the library is showing).
fn open_save_sheet(app: &mut LightcraftApp, ctx: &egui::Context) {
    if app.session.active().is_none() {
        app.toast(ctx, l("Buka foto dulu"));
        return;
    }
    close_sheet(app, ctx);
    app.ui.view = ViewMode::Detail;
    set_tool(ctx, Some(Tool::SaveOptions));
    ctx.request_repaint();
}

/// Export the open photo with the Simpan sheet's choices (`with`, else the ones kept) and hand it
/// to the host to save where the user picks.
fn save_photo(app: &mut LightcraftApp, ctx: &egui::Context, with: Option<saving::Prefs>) {
    let choice = with.unwrap_or_else(|| saving::prefs(ctx));
    let Some(id) = app.session.active() else { return };
    let stem = app
        .session
        .catalog
        .photo(id)
        .and_then(|p| std::path::Path::new(&p.file_name).file_stem().map(|s| s.to_string_lossy().into_owned()))
        .unwrap_or_else(|| "foto".into());
    let name = format!("{stem}-rona.{}", choice.format().ext());
    let Some(path) = SAVE.get().and_then(|hook| hook(&name)) else {
        app.toast(ctx, l("Tidak bisa menyimpan di perangkat ini"));
        return;
    };
    let mut params = json!({"id": id.0, "path": path, "quality": 92, "conflict": "overwrite", "background": true});
    saving::apply(&choice, &mut params);
    if choice.watermark()
        && let Some(wm) = watermark::for_export(ctx)
    {
        params["watermark"] = wm;
    }
    match app.run("app.export", params) {
        Ok(_) => app.toast(ctx, l("Menyiapkan foto… pilih tempat simpan")),
        Err(e) => {
            log::warn!("phone: app.export: {e}");
            app.toast(ctx, format!("{}: {e}", l("Gagal menyimpan")));
        }
    }
}

/// The ⋮ menu's save options (a sheet, not an app command).
const SAVE_OPTIONS_COMMAND: &str = "phone.saveOptions";
/// The ⋮ menu's paste onto every photo (`develop.paste` with all the other photos' ids).
const PASTE_ALL_COMMAND: &str = "phone.pasteAll";

/// The menu's copy, paste and virtual copy, with what to tell the user; `None` for other entries.
fn edits_command(app: &mut LightcraftApp, command: &str) -> Option<String> {
    let fail = |what: &str, e: String| format!("{}: {e}", l(what));
    Some(match command {
        "develop.copy" => match app.run(command, json!({})) {
            Ok(_) => l("Edit disalin. Buka foto lain lalu Tempel edit.").to_string(),
            Err(e) => fail("Gagal menyalin", e),
        },
        "develop.paste" => match app.run(command, json!({})) {
            Ok(_) => l("Edit ditempel").to_string(),
            Err(e) => fail("Gagal menempel", e),
        },
        PASTE_ALL_COMMAND => {
            let active = app.session.active();
            let (_, ids) = app.session.visible_shared();
            let others: Vec<u64> = ids.iter().filter(|id| Some(**id) != active).map(|id| id.0).collect();
            match app.run("develop.paste", json!({"ids": others})) {
                Ok(_) => format!("{} {} {}", l("Edit ditempel ke"), others.len(), l("foto")),
                Err(e) => fail("Gagal menempel", e),
            }
        }
        "photo.virtualCopy" => match app.run(command, json!({})) {
            Ok(_) => l("Salinan virtual dibuat di galeri").to_string(),
            Err(e) => fail("Gagal membuat salinan", e),
        },
        _ => return None,
    })
}

/// The ⋮ menu's entry for the about & licences screen (not an app command).
const ABOUT_COMMAND: &str = "phone.about";
/// The ⋮ menu's language switch, Indonesian ↔ English (not an app command).
const LANGUAGE_COMMAND: &str = "phone.language";
/// The ⋮ menu's Keluar: the host closes the app itself (an Android activity outlives the egui loop).
const QUIT_COMMAND: &str = "phone.quit";

static QUIT: AtomicBool = AtomicBool::new(false);

/// Whether Keluar was chosen since the last call: the Android shell saves, closes the activity and
/// ends the process.
pub fn take_quit() -> bool {
    QUIT.swap(false, Ordering::Relaxed)
}
/// The ⋮ menu's entry that saves the open photo (not an app command).
const SAVE_COMMAND: &str = "phone.save";

/// Android's Back key (a dialog's Back is turned into its Escape by the shell): the menu closes
/// first, then the tool sheet, then the photo goes back to the grid.
fn back_key(app: &mut LightcraftApp, ctx: &egui::Context) {
    if app.ui.dialog.is_some() || !ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::BrowserBack)) {
        return;
    }
    if about::shown() {
        about::close();
    } else if ctx.data(|d| d.get_temp::<bool>(menu_key()).unwrap_or(false)) {
        ctx.data_mut(|d| d.insert_temp(menu_key(), false));
    } else if current_tool(ctx).is_some() {
        close_sheet(app, ctx);
    } else if matches!(app.ui.view, ViewMode::Detail) {
        let _ = app.run("view.photoGrid", json!({}));
        app.ui.view = ViewMode::PhotoGrid;
    } else {
        // in the gallery: a second Back within EXIT_WINDOW seconds closes the app (as Keluar)
        let now = ctx.input(|i| i.time);
        let last = ctx.data(|d| d.get_temp::<f64>(exit_key()));
        if last.is_some_and(|t| now - t <= EXIT_WINDOW) {
            ctx.data_mut(|d| d.remove::<f64>(exit_key()));
            QUIT.store(true, Ordering::Relaxed);
        } else {
            ctx.data_mut(|d| d.insert_temp(exit_key(), now));
            app.toast(ctx, l("Geser sekali lagi untuk keluar"));
        }
    }
    ctx.request_repaint();
}

/// Seconds a second Back in the gallery has to close the app.
const EXIT_WINDOW: f64 = 2.0;

/// When Back was last pressed in the gallery (the first of the two that close the app).
fn exit_key() -> egui::Id {
    egui::Id::unique("lightcraft-phone-exit")
}

fn top_bar(app: &mut LightcraftApp, ui: &mut egui::Ui, t: &Tokens, editing: bool) {
    let sz = vec2(46.0, 46.0);
    ui.horizontal_centered(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        if editing {
            if button(ui, Icon::ChevronLeft, "Back", false, sz, false, true) {
                close_sheet(app, ui.ctx());
                let _ = app.run("view.photoGrid", json!({}));
                app.ui.view = ViewMode::PhotoGrid;
            }
        } else {
            ui.add_space(8.0);
            let count = app.session.catalog.len();
            ui.label(egui::RichText::new(crate::i18n::tr("All Photos")).font(t.semibold(18.0)).color(t.text));
            ui.label(egui::RichText::new(format!("{count}")).font(t.font(14.0)).color(t.text_dim));
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if button(ui, Icon::Dots, "Menu", false, sz, false, true) {
                toggle_menu(ui.ctx());
            }
            let has_photo = app.session.active().is_some();
            if editing {
                if button(ui, Icon::Save, "Simpan", false, sz, false, has_photo) {
                    open_save_sheet(app, ui.ctx());
                }
                if button(ui, Icon::Forward, "Redo", false, sz, false, true) {
                    let _ = app.run("edit.redo", json!({}));
                }
                if button(ui, Icon::Back, "Undo", false, sz, false, true) {
                    let _ = app.run("edit.undo", json!({}));
                }
            } else if button(ui, Icon::Plus, "Import", false, sz, false, true) {
                let _ = app.run("file.addPhotos", json!({}));
            }
        });
    });
}

/// The bottom row in the library: what to do with the photos.
fn library_row(app: &mut LightcraftApp, ui: &mut egui::Ui) {
    let has_photo = app.session.active().is_some();
    let n = 4.0;
    let w = (ui.available_width() / n).floor();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let sz = vec2(w, TOOL_H);
        if button(ui, Icon::Plus, "Impor", true, sz, false, true) {
            let _ = app.run("file.addPhotos", json!({}));
        }
        if button(ui, Icon::Sliders, "Edit", true, sz, false, has_photo) {
            app.ui.view = ViewMode::Detail;
        }
        if button(ui, Icon::Save, "Simpan", true, sz, false, has_photo) {
            open_save_sheet(app, ui.ctx());
        }
        if button(ui, Icon::Dots, "Menu", true, sz, false, true) {
            toggle_menu(ui.ctx());
        }
    });
}

/// The bottom row while a photo is open: every tool, scrolled sideways.
fn tool_row(app: &mut LightcraftApp, ui: &mut egui::Ui) {
    let has_photo = app.session.active().is_some();
    let ctx = ui.ctx().clone();
    let current = current_tool(&ctx);
    let out = egui::ScrollArea::horizontal().id_salt("phone-tools").scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden).show(
        ui,
        |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                for (tool, icon, label) in TOOLS {
                    let on = current == Some(tool) || (tool == Tool::Auto && auto_state(app, &ctx).is_some());
                    if button(ui, icon, label, true, vec2(TOOL_W, TOOL_H), on, has_photo) {
                        choose(app, &ctx, tool, on);
                    }
                }
            });
        },
    );
    // more tools past an edge: that edge fades out under an arrow, so the row reads as one to swipe
    let t = Tokens::get(&ctx);
    let view = out.inner_rect;
    let hidden = out.content_size.x - view.width();
    let offset = out.state.clamped_offset().x;
    more_tools_hint(ui, &t, view, false, offset > 1.0);
    more_tools_hint(ui, &t, view, true, offset < hidden - 1.0);
}

/// Width of the fade at an edge of the tool row that has more tools past it.
const MORE_TOOLS_FADE: f32 = 44.0;

/// The fade and arrow at one edge (`right` or left) of the tool row in `view`, when `shown`.
fn more_tools_hint(ui: &egui::Ui, t: &Tokens, view: Rect, right: bool, shown: bool) {
    if !shown {
        return;
    }
    let p = ui.painter();
    let (x0, x1) = if right { (view.right() - MORE_TOOLS_FADE, view.right()) } else { (view.left(), view.left() + MORE_TOOLS_FADE) };
    let clear = t.chrome.gamma_multiply(0.0);
    let (c0, c1) = if right { (clear, t.chrome) } else { (t.chrome, clear) };
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(pos2(x0, view.top()), c0);
    mesh.colored_vertex(pos2(x1, view.top()), c1);
    mesh.colored_vertex(pos2(x1, view.bottom()), c1);
    mesh.colored_vertex(pos2(x0, view.bottom()), c0);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    p.add(egui::Shape::mesh(mesh));
    // a chevron near the edge, at the icons' height
    let cx = if right { view.right() - 12.0 } else { view.left() + 12.0 };
    let cy = view.top() + TOOL_H * 0.38;
    let d = if right { 1.0 } else { -1.0 };
    let stroke = egui::Stroke::new(2.5, t.text);
    p.line_segment([pos2(cx - 5.0 * d, cy - 9.0), pos2(cx + 3.0 * d, cy)], stroke);
    p.line_segment([pos2(cx + 3.0 * d, cy), pos2(cx - 5.0 * d, cy + 9.0)], stroke);
}

fn choose(app: &mut LightcraftApp, ctx: &egui::Context, tool: Tool, on: bool) {
    if tool == Tool::Auto {
        auto_toggle(app, ctx);
        ctx.request_repaint();
        return;
    }
    if on {
        close_sheet(app, ctx);
        return;
    }
    close_sheet(app, ctx);
    if tool == Tool::Crop {
        // the crop frame on the photo (dragged with a finger) belongs to the crop panel's mode
        let _ = app.run("panel.crop", json!({}));
        app.ui.right = RightPanel::Crop;
        let entry = app.session.active().and_then(|id| {
            let before = app.session.develop_of(id).and_then(|d| serde_json::to_value(&*d).ok())?;
            let (at, len) = history_mark(app, id);
            Some(CropEntry { photo: id.0, before, at, len })
        });
        ctx.data_mut(|d| d.insert_temp(crop_entry_key(), entry));
    }
    if tool == Tool::Presets {
        ctx.data_mut(|d| d.remove::<Vec<(String, String, String)>>(presets_key()));
    }
    // tools worked with a finger on the photo: the detail view's mode for them
    if let Some(panel) = tool_panel(tool).filter(|p| *p != RightPanel::Crop) {
        app.ui.right = panel;
        app.ui.tool = match tool {
            Tool::Retouch => "remove".into(),
            _ => String::new(),
        };
        if tool == Tool::Masks {
            // the selected mask's area shows in red
            app.ui.mask_overlay = true;
        }
        app.ui.note_right();
    }
    set_tool(ctx, Some(tool));
    app.ui.view = ViewMode::Detail;
    ctx.request_repaint();
}

/// The detail view's mode a tool works the photo in (a finger on the photo crops, paints spots,
/// marks eyes or shows the mask), if any.
fn tool_panel(tool: Tool) -> Option<RightPanel> {
    Some(match tool {
        Tool::Crop => RightPanel::Crop,
        Tool::Retouch => RightPanel::Remove,
        Tool::RedEye => RightPanel::RedEye,
        Tool::Masks => RightPanel::Masking,
        _ => return None,
    })
}

/// What Otomatis replaced: the photo, its settings before, and where its history stood right after,
/// so a second tap can put the photo back.
#[derive(Clone)]
struct AutoUndo {
    photo: u64,
    before: Value,
    /// The settings right after Otomatis, to tell what it changed from what was edited later.
    after: Value,
    at: Option<usize>,
    len: usize,
}

fn auto_key() -> egui::Id {
    egui::Id::unique("lightcraft-phone-auto")
}

/// The Otomatis that can still be taken back on the open photo.
fn auto_state(app: &LightcraftApp, ctx: &egui::Context) -> Option<AutoUndo> {
    let id = app.session.active()?;
    ctx.data(|d| d.get_temp::<Option<AutoUndo>>(auto_key())).flatten().filter(|s| s.photo == id.0)
}

fn history_mark(app: &LightcraftApp, id: lightcraft_catalog::PhotoId) -> (Option<usize>, usize) {
    app.session.catalog.photo(id).map(|p| (p.history_index(), p.history.len())).unwrap_or((None, 0))
}

/// The settings to put back when Otomatis is switched off after later edits: each value Otomatis
/// changed (`before` ≠ `after`, compared field by field inside objects) that still has Otomatis's
/// value (`now` = `after`), with its value from before. A crop, a mask or a slider moved after
/// Otomatis is left as it is.
fn auto_revert(before: &Value, after: &Value, now: &Value) -> serde_json::Map<String, Value> {
    let (Some(b), Some(a)) = (before.as_object(), after.as_object()) else { return Default::default() };
    let n = now.as_object();
    let mut out = serde_json::Map::new();
    for (k, bv) in b {
        let Some(av) = a.get(k) else { continue };
        if av == bv {
            continue;
        }
        let nv = n.and_then(|n| n.get(k)).unwrap_or(&Value::Null);
        if bv.is_object() && av.is_object() {
            let inner = auto_revert(bv, av, nv);
            if !inner.is_empty() {
                out.insert(k.clone(), Value::Object(inner));
            }
        } else if nv == av {
            out.insert(k.clone(), bv.clone());
        }
    }
    out
}

#[cfg(test)]
pub(crate) fn auto_revert_for_test(before: &Value, after: &Value, now: &Value) -> serde_json::Map<String, Value> {
    auto_revert(before, after, now)
}

/// Otomatis is a switch: the first tap applies it, the next puts the photo back as it was before.
fn auto_toggle(app: &mut LightcraftApp, ctx: &egui::Context) {
    let Some(id) = app.session.active() else { return };
    if let Some(state) = auto_state(app, ctx) {
        // nothing edited since: one undo; otherwise the settings from before come back as one step
        let untouched = history_mark(app, id) == (state.at, state.len);
        let result = if untouched {
            app.run("edit.undo", json!({}))
        } else {
            // only what Otomatis changed and nobody touched since goes back: a crop, a mask or a
            // slider moved after it stays (before, the whole old settings came back, crop included)
            let now = app.session.develop_of(id).and_then(|d| serde_json::to_value(&*d).ok()).unwrap_or(Value::Null);
            let back = auto_revert(&state.before, &state.after, &now);
            if back.is_empty() {
                Ok(json!({}))
            } else {
                app.run("develop.merge", json!({"settings": Value::Object(back), "label": l("Batal otomatis")}))
            }
        };
        ctx.data_mut(|d| d.insert_temp::<Option<AutoUndo>>(auto_key(), None));
        match result {
            Ok(_) => app.toast(ctx, l("Otomatis dibatalkan")),
            Err(e) => app.toast(ctx, format!("{}: {e}", l("Gagal membatalkan otomatis"))),
        }
        return;
    }
    let before = app.session.develop_of(id).and_then(|d| serde_json::to_value(&*d).ok());
    // the engine's own Auto, here and now: the app's `develop.auto` runs as a background task and
    // lands frames later, so the settings and history read just after it were still the old ones
    // (then the switch could never tell what Otomatis changed, and switching it off after a crop
    // put the whole old settings back, crop included)
    match app.session.execute("develop.auto", &json!({})).map_err(|e| e.to_string()) {
        Ok(_) => {
            let after = app.session.develop_of(id).and_then(|d| serde_json::to_value(&*d).ok());
            if let (Some(before), Some(after)) = (before, after) {
                let (at, len) = history_mark(app, id);
                ctx.data_mut(|d| d.insert_temp(auto_key(), Some(AutoUndo { photo: id.0, before, after, at, len })));
            }
            app.toast(ctx, l("Otomatis diterapkan — ketuk lagi untuk membatalkan"));
        }
        Err(e) => {
            log::warn!("phone: develop.auto: {e}");
            app.toast(ctx, format!("{}: {e}", l("Otomatis gagal")));
        }
    }
}

/// How far the sheet is pulled down by its handle.
fn pull_key() -> egui::Id {
    egui::Id::unique("lightcraft-phone-sheet-pulled")
}

/// A pull longer than this closes the sheet when the finger lifts.
const PULL_TO_CLOSE: f32 = 70.0;

/// The open photo's settings when Potong opened, for its ✕.
#[derive(Clone)]
struct CropEntry {
    photo: u64,
    before: Value,
    at: Option<usize>,
    len: usize,
}

fn crop_entry_key() -> egui::Id {
    egui::Id::unique("lightcraft-phone-crop-entry")
}

/// ✕ in Potong: the photo goes back to how it was when Potong opened (one step, if anything changed).
fn crop_cancel(app: &mut LightcraftApp, ctx: &egui::Context) {
    let entry = ctx.data(|d| d.get_temp::<Option<CropEntry>>(crop_entry_key())).flatten();
    ctx.data_mut(|d| d.insert_temp::<Option<CropEntry>>(crop_entry_key(), None));
    let Some(entry) = entry else { return };
    let Some(id) = app.session.active().filter(|id| id.0 == entry.photo) else { return };
    if history_mark(app, id) == (entry.at, entry.len) {
        return;
    }
    if let Err(e) = app.run("develop.merge", json!({"settings": entry.before, "label": l("Batal potong")})) {
        log::warn!("phone: cancel crop: {e}");
    }
}

fn close_sheet(app: &mut LightcraftApp, ctx: &egui::Context) {
    set_tool(ctx, None);
    ctx.data_mut(|d| d.remove::<f32>(pull_key()));
    app.ui.presets = false;
    if app.ui.right != RightPanel::None {
        app.ui.right = RightPanel::None;
        app.ui.tool.clear();
        app.ui.note_right();
    }
}

/// The open tool's controls, scrolled up and down.
fn sheet(app: &mut LightcraftApp, ui: &mut egui::Ui, t: &Tokens, tool: Tool) {
    let Some(id) = app.session.active() else {
        ui.label(egui::RichText::new(l("Pilih foto dulu")).font(t.font(15.0)).color(t.text_dim));
        return;
    };
    let Some(develop) = app.session.develop_of(id) else { return };
    let title = l(if tool == Tool::SaveOptions { "Simpan" } else { TOOLS.iter().find(|(x, _, _)| *x == tool).map(|(_, _, l)| *l).unwrap_or("") });
    let ctx = ui.ctx().clone();
    let top = ui.cursor().min;
    // a finger pulling the handle or the title row down lowers the sheet; far enough, it closes.
    // Registered before the title row's buttons so they stay on top and keep their taps.
    let grip = Rect::from_min_size(top, vec2(ui.available_width(), 14.0 + 44.0));
    let pull = ui.interact(grip, egui::Id::unique("lightcraft-phone-sheet-pull"), Sense::drag());
    // the handle: a short bar to pull the sheet down by
    let (handle, _) = ui.allocate_exact_size(vec2(ui.available_width(), 14.0), Sense::hover());
    ui.painter().rect_filled(Rect::from_center_size(handle.center(), vec2(40.0, 5.0)), 2.5, t.divider);
    let mut done = false;
    let mut cancel = false;
    ui.horizontal(|ui| {
        ui.set_min_height(44.0);
        ui.label(egui::RichText::new(title).font(t.semibold(16.0)).color(t.text));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            // ✓: keep what was done and show the photo whole again
            if button(ui, Icon::Check, "Selesai", false, vec2(44.0, 40.0), true, true) {
                done = true;
            }
            if tool == Tool::Crop && button(ui, Icon::Close, "Batal", false, vec2(44.0, 40.0), false, true) {
                cancel = true;
            }
            if sheet_controls(tool).is_some() && chip(ui, t, "Reset", false) {
                let values: serde_json::Map<String, Value> = sheet_controls(tool)
                    .unwrap_or(&[])
                    .iter()
                    .filter_map(|(cid, _)| controls::find(cid).map(|s| (cid.to_string(), json!(s.default))))
                    .collect();
                if let Err(e) = app.run("develop.set", json!({"values": values})) {
                    log::warn!("phone: reset {title}: {e}");
                }
            }
        });
    });
    if pull.dragged() {
        let now = ctx.data(|d| d.get_temp::<f32>(pull_key())).unwrap_or(0.0);
        let next = (now + pull.drag_delta().y).max(0.0);
        ctx.data_mut(|d| d.insert_temp(pull_key(), next));
        ctx.request_repaint();
    }
    if pull.drag_stopped() {
        let pulled = ctx.data(|d| d.get_temp::<f32>(pull_key())).unwrap_or(0.0);
        ctx.data_mut(|d| d.remove::<f32>(pull_key()));
        if pulled > PULL_TO_CLOSE {
            done = true;
        }
        ctx.request_repaint();
    }
    if cancel {
        crop_cancel(app, &ctx);
    }
    if done && tool == Tool::Watermark {
        watermark::confirm(&ctx);
    }
    if done || cancel {
        close_sheet(app, &ctx);
        ctx.request_repaint();
        return;
    }
    ui.add_space(4.0);
    egui::ScrollArea::vertical().id_salt(("phone-sheet", tool as u8)).auto_shrink([false, false]).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        match tool {
            Tool::Presets => presets(app, ui, t),
            Tool::Hsl => hsl(app, ui, t, &develop),
            Tool::Crop => crop(app, ui, t, &develop),
            Tool::Watermark => watermark::sheet(app, ui, t),
            Tool::Masks => masks::sheet(app, ui, t),
            Tool::Blur => blur::sheet(app, ui, t, &develop),
            Tool::Retouch => retouch::spots(app, ui, t, &develop),
            Tool::RedEye => retouch::red_eye(app, ui, t, &develop),
            Tool::SaveOptions => {
                if let Some(choice) = saving::sheet(ui, t) {
                    save_photo(app, &ctx, Some(choice));
                    close_sheet(app, &ctx);
                }
            }
            Tool::History => history(app, ui, t),
            _ => {
                for (cid, label) in sheet_controls(tool).unwrap_or(&[]) {
                    if let Some(text) = label.strip_prefix('#') {
                        heading(ui, t, text);
                    } else {
                        slider(app, ui, t, cid, label, &develop);
                    }
                }
            }
        }
        ui.add_space(12.0);
    });
}

/// The sliders of a tool, in order; a label starting with `#` is a heading (its id is unused).
fn sheet_controls(tool: Tool) -> Option<&'static [(&'static str, &'static str)]> {
    Some(match tool {
        Tool::Light => &[
            ("light.exposure", "Eksposur"),
            ("light.contrast", "Kontras"),
            ("light.highlights", "Sorotan"),
            ("light.shadows", "Bayangan"),
            ("light.whites", "Putih"),
            ("light.blacks", "Hitam"),
        ],
        Tool::Color => &[("wb.temp", "Suhu"), ("wb.tint", "Rona"), ("color.vibrance", "Vibrance"), ("color.saturation", "Saturasi")],
        Tool::Effects => &[
            ("effects.texture", "Tekstur"),
            ("effects.clarity", "Kejernihan"),
            ("effects.dehaze", "Hilangkan kabut"),
            ("", "#Vinyet"),
            ("vignette.amount", "Jumlah"),
            ("vignette.midpoint", "Titik tengah"),
            ("vignette.roundness", "Kebulatan"),
            ("vignette.feather", "Kelembutan"),
            ("", "#Butiran"),
            ("grain.amount", "Jumlah"),
            ("grain.size", "Ukuran"),
            ("grain.roughness", "Kekasaran"),
        ],
        Tool::Grading => &[
            ("", "#Bayangan"),
            ("grading.shadows.hue", "Rona warna"),
            ("grading.shadows.sat", "Kepekatan"),
            ("grading.shadows.lum", "Terang"),
            ("", "#Tengah"),
            ("grading.midtones.hue", "Rona warna"),
            ("grading.midtones.sat", "Kepekatan"),
            ("grading.midtones.lum", "Terang"),
            ("", "#Sorotan"),
            ("grading.highlights.hue", "Rona warna"),
            ("grading.highlights.sat", "Kepekatan"),
            ("grading.highlights.lum", "Terang"),
            ("", "#Campuran"),
            ("grading.blending", "Pembauran"),
            ("grading.balance", "Keseimbangan"),
        ],
        Tool::Detail => &[
            ("", "#Penajaman"),
            ("detail.sharpenAmount", "Jumlah"),
            ("detail.sharpenRadius", "Radius"),
            ("detail.sharpenDetail", "Detail"),
            ("detail.sharpenMasking", "Masking"),
            ("", "#Pengurangan noise"),
            ("detail.nrLuminance", "Luminans"),
            ("detail.nrDetail", "Detail"),
            ("detail.nrColor", "Warna"),
        ],
        Tool::Curve => &[
            ("curve.highlights", "Sorotan"),
            ("curve.lights", "Terang"),
            ("curve.darks", "Gelap"),
            ("curve.shadows", "Bayangan"),
            ("", "#Batas wilayah"),
            ("curve.splitShadows", "Bayangan ↔ gelap"),
            ("curve.splitMid", "Gelap ↔ terang"),
            ("curve.splitHighlights", "Terang ↔ sorotan"),
        ],
        Tool::Optics => &[
            ("optics.distortion", "Distorsi"),
            ("optics.vignetting", "Vinyet lensa"),
            ("", "#Geometri"),
            ("geometry.vertical", "Vertikal"),
            ("geometry.horizontal", "Horizontal"),
            ("geometry.rotate", "Putar"),
            ("geometry.scale", "Skala"),
        ],
        Tool::Presets
        | Tool::Auto
        | Tool::Hsl
        | Tool::Crop
        | Tool::Watermark
        | Tool::History
        | Tool::Masks
        | Tool::Blur
        | Tool::Retouch
        | Tool::RedEye
        | Tool::SaveOptions => return None,
    })
}

fn heading(ui: &mut egui::Ui, t: &Tokens, text: &str) {
    ui.add_space(8.0);
    ui.label(egui::RichText::new(l(text)).font(t.semibold(13.0)).color(t.text_dim));
}

/// Which slider a finger is dragging (its key, start value and x), so a drag ends what it began.
fn drag_key() -> egui::Id {
    egui::Id::unique("lightcraft-phone-drag")
}

/// What a finger did to a slider this frame.
#[derive(Default)]
struct Slide {
    /// A drag began (the value is not changed yet).
    started: bool,
    /// The value the finger asks for (a drag, or a tap one step up or down).
    value: Option<f64>,
    /// It came from a tap: one change, not part of a drag.
    tapped: bool,
    /// The drag ended.
    stopped: bool,
}

/// A slider's numbers: where a value sits on the track (0..1) and back, its step and clamp.
struct Scale<'a> {
    value: f64,
    default: f64,
    step: f64,
    /// The fill starts at the default instead of the left end (a value centred on zero).
    centred: bool,
    pos: &'a dyn Fn(f64) -> f64,
    at: &'a dyn Fn(f64) -> f64,
    clamp: &'a dyn Fn(f64) -> f64,
}

/// How near the thumb (points either side of its centre) a tap counts as a tap on it.
const KNOB_TAP: f32 = 22.0;
/// Two taps on a thumb at most this far apart (seconds) are a double tap.
const DOUBLE_TAP: f64 = 0.45;

/// The last single tap on a slider's thumb (its key and time), waiting for a second one.
fn knob_tap_key() -> egui::Id {
    egui::Id::unique("lightcraft-phone-knob-tap")
}

/// A phone slider: a drag moves the thumb as far as the finger moves (it does not jump to the
/// finger); a tap right of the thumb adds one step, left of it takes one away; a double tap on the
/// thumb puts the default (zero, for most) back.
fn slide(ui: &mut egui::Ui, t: &Tokens, key: egui::Id, label: &str, text: &str, sc: &Scale) -> Slide {
    let width = ui.available_width();
    let step = if sc.step > 0.0 { sc.step } else { 1.0 };
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(l(label)).font(t.font(14.0)).color(t.text));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let changed = (sc.value - sc.default).abs() > step * 0.5;
            ui.label(egui::RichText::new(text).font(t.font(14.0)).color(if changed { t.accent } else { t.text_dim }));
        });
    });
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 34.0), Sense::click_and_drag());
    let pad = 12.0;
    let track = Rect::from_min_max(pos2(rect.left() + pad, rect.center().y - 2.0), pos2(rect.right() - pad, rect.center().y + 2.0));
    let x_of = |v: f64| track.left() + track.width() * (sc.pos)(v) as f32;
    let snap = |v: f64| (sc.clamp)((v / step).round() * step);
    let value_at = |x: f32| snap((sc.at)(((x - track.left()) / track.width().max(1.0)) as f64));
    let painter = ui.painter_at(rect);
    painter.rect_filled(track, 2.0, t.divider);
    let from = if sc.centred { x_of(sc.default) } else { track.left() };
    let knob = x_of(sc.value);
    let fill = Rect::from_min_max(pos2(from.min(knob), track.top()), pos2(from.max(knob), track.bottom()));
    painter.rect_filled(fill, 2.0, t.accent);
    let grab = ui.ctx().data(|m| m.get_temp::<(egui::Id, f64, f32)>(drag_key())).filter(|g| g.0 == key);
    let held = grab.is_some();
    painter.circle_filled(pos2(knob, rect.center().y), if held { 12.0 } else { 10.0 }, Color32::WHITE);

    let mut out = Slide::default();
    if resp.clicked()
        && let Some(p) = resp.interact_pointer_pos().or_else(|| release_pos(ui.ctx()))
    {
        if (p.x - knob).abs() <= KNOB_TAP {
            // on the thumb: one tap does nothing, a second one soon after puts the default back
            let now = ui.input(|i| i.time);
            let last = ui.ctx().data(|m| m.get_temp::<(egui::Id, f64)>(knob_tap_key())).filter(|(k, _)| *k == key);
            if last.is_some_and(|(_, at)| now - at <= DOUBLE_TAP) {
                ui.ctx().data_mut(|m| m.remove::<(egui::Id, f64)>(knob_tap_key()));
                let v = (sc.clamp)(sc.default);
                if (v - sc.value).abs() > f64::EPSILON {
                    out.value = Some(v);
                    out.tapped = true;
                }
            } else {
                ui.ctx().data_mut(|m| m.insert_temp(knob_tap_key(), (key, now)));
            }
        } else {
            let v = snap(if p.x >= knob { sc.value + step } else { sc.value - step });
            if (v - sc.value).abs() > f64::EPSILON {
                out.value = Some(v);
                out.tapped = true;
            }
        }
    } else if resp.drag_started() {
        // measured from where the finger came down, not where the drag was recognised
        let x0 = ui.input(|i| i.pointer.press_origin()).or(resp.interact_pointer_pos()).map_or(knob, |p| p.x);
        ui.ctx().data_mut(|m| m.insert_temp(drag_key(), (key, sc.value, x0)));
        out.started = true;
        if let Some(p) = resp.interact_pointer_pos() {
            out.value = Some(value_at(x_of(sc.value) + (p.x - x0))).filter(|v| (v - sc.value).abs() > f64::EPSILON);
        }
    } else if resp.dragged()
        && let (Some((_, start, x0)), Some(p)) = (grab, resp.interact_pointer_pos())
    {
        out.value = Some(value_at(x_of(start) + (p.x - x0))).filter(|v| (v - sc.value).abs() > f64::EPSILON);
    }
    if resp.drag_stopped() && held {
        ui.ctx().data_mut(|m| m.remove::<(egui::Id, f64, f32)>(drag_key()));
        out.stopped = true;
    }
    ui.add_space(4.0);
    out
}

/// A develop control's slider (see [`slide`]).
fn slider(app: &mut LightcraftApp, ui: &mut egui::Ui, t: &Tokens, cid: &'static str, label: &str, d: &lightcraft_develop::DevelopSettings) {
    let Some(spec) = controls::find(cid) else { return };
    let value = controls::get(d, cid).unwrap_or(spec.default);
    let (pos, at, clamp) = (|v: f64| spec.position(v), |p: f64| spec.value_at(p), |v: f64| spec.clamp(v));
    let sc = Scale { value, default: spec.default, step: spec.step, centred: spec.min < 0.0 && spec.max > 0.0, pos: &pos, at: &at, clamp: &clamp };
    let s = slide(ui, t, egui::Id::unique(("phone-slider", cid)), label, &spec.format(value), &sc);
    if s.started {
        let _ = app.run("develop.beginInteraction", json!({"label": spec.label}));
    }
    if let Some(v) = s.value
        && let Err(e) = app.run("develop.set", json!({"control": cid, "value": v}))
    {
        log::warn!("phone: develop.set {cid}: {e}");
    }
    if s.stopped {
        let _ = app.run("develop.endInteraction", json!({}));
    }
}

/// A finger-sized text button that can show as chosen.
fn chip(ui: &mut egui::Ui, t: &Tokens, text: &str, on: bool) -> bool {
    let text = l(text);
    let galley = ui.painter().layout_no_wrap(text.to_owned(), t.font(14.0), t.text);
    let size = vec2(galley.size().x + 26.0, 38.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let fill = if on {
        t.accent.gamma_multiply(0.30)
    } else if resp.is_pointer_button_down_on() {
        t.divider
    } else {
        t.canvas
    };
    ui.painter().rect_filled(rect, 19.0, fill);
    ui.painter().rect_stroke(rect, 19.0, egui::Stroke::new(1.0, if on { t.accent } else { t.divider }), egui::StrokeKind::Inside);
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, text, t.font(14.0), if on { t.accent } else { t.text });
    resp.clicked()
}

fn presets_key() -> egui::Id {
    egui::Id::unique("lightcraft-phone-presets")
}

/// Every preset, by group, as buttons: a tap applies it.
fn presets(app: &mut LightcraftApp, ui: &mut egui::Ui, t: &Tokens) {
    let ctx = ui.ctx().clone();
    let list = ctx.data(|d| d.get_temp::<Vec<(String, String, String)>>(presets_key())).unwrap_or_else(|| {
        let list: Vec<(String, String, String)> = app
            .run("presets.list", json!({}))
            .ok()
            .and_then(|v| v.as_array().cloned())
            .unwrap_or_default()
            .iter()
            .filter_map(|p| {
                let id = p.get("id").map(|v| v.as_str().map(str::to_owned).unwrap_or_else(|| v.to_string()))?;
                let name = p.get("name")?.as_str()?.to_owned();
                let group = p.get("group").and_then(Value::as_str).unwrap_or("").to_owned();
                Some((group, id, name))
            })
            .collect();
        ctx.data_mut(|d| d.insert_temp(presets_key(), list.clone()));
        list
    });
    if list.is_empty() {
        ui.label(egui::RichText::new(l("Belum ada preset")).font(t.font(14.0)).color(t.text_dim));
        return;
    }
    let mut group: Option<&str> = None;
    let mut i = 0;
    while i < list.len() {
        let g = list[i].0.as_str();
        if group != Some(g) {
            heading(ui, t, if g.is_empty() { "Preset" } else { g });
            group = Some(g);
        }
        let start = i;
        while i < list.len() && list[i].0 == g {
            i += 1;
        }
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            for (_, id, name) in &list[start..i] {
                if chip(ui, t, name, false) {
                    let id_value: Value = id.parse::<u64>().map(Value::from).unwrap_or_else(|_| Value::from(id.clone()));
                    match app.run("preset.apply", json!({"id": id_value})) {
                        Ok(_) => app.toast(&ctx, format!("Preset: {name}")),
                        Err(e) => app.toast(&ctx, format!("{}: {e}", l("Preset gagal"))),
                    }
                }
            }
        });
    }
}

const BANDS: [(&str, &str, Color32); 8] = [
    ("red", "Merah", Color32::from_rgb(0xe0, 0x4a, 0x3a)),
    ("orange", "Oranye", Color32::from_rgb(0xf0, 0x8c, 0x2a)),
    ("yellow", "Kuning", Color32::from_rgb(0xe8, 0xd0, 0x30)),
    ("green", "Hijau", Color32::from_rgb(0x4c, 0xb0, 0x50)),
    ("aqua", "Toska", Color32::from_rgb(0x30, 0xc0, 0xc8)),
    ("blue", "Biru", Color32::from_rgb(0x3a, 0x6c, 0xe0)),
    ("purple", "Ungu", Color32::from_rgb(0x8a, 0x50, 0xd8)),
    ("magenta", "Magenta", Color32::from_rgb(0xd8, 0x40, 0xb0)),
];

/// The colour mixer: pick a colour, then its hue, saturation and luminance.
fn hsl(app: &mut LightcraftApp, ui: &mut egui::Ui, t: &Tokens, d: &lightcraft_develop::DevelopSettings) {
    let key = egui::Id::unique("lightcraft-phone-band");
    let band = ui.ctx().data(|m| m.get_temp::<usize>(key)).unwrap_or(0).min(BANDS.len() - 1);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
        for (i, (_, _, color)) in BANDS.iter().enumerate() {
            let (rect, resp) = ui.allocate_exact_size(vec2(36.0, 36.0), Sense::click());
            ui.painter().circle_filled(rect.center(), 14.0, *color);
            if i == band {
                ui.painter().circle_stroke(rect.center(), 17.0, egui::Stroke::new(2.5, Color32::WHITE));
            }
            if resp.clicked() {
                ui.ctx().data_mut(|m| m.insert_temp(key, i));
            }
        }
    });
    let (name, label, _) = BANDS[band];
    heading(ui, t, label);
    // the ids are 'static: pick them from the full control table
    for (field, text) in [("hue", "Rona warna"), ("sat", "Saturasi"), ("lum", "Luminans")] {
        let want = format!("mixer.{name}.{field}");
        if let Some(spec) = lightcraft_develop::CONTROLS.iter().find(|c| c.id == want) {
            slider(app, ui, t, spec.id, text, d);
        }
    }
}

/// Crop: aspect ratios, turning and flipping, straightening. The frame on the photo can be
/// dragged as well.
fn crop(app: &mut LightcraftApp, ui: &mut egui::Ui, t: &Tokens, d: &lightcraft_develop::DevelopSettings) {
    let ctx = ui.ctx().clone();
    heading(ui, t, "Rasio");
    // the lock the frame keeps while a corner is dragged: Bebas has none
    let lock = d.crop.aspect;
    let ratio_of = |w: f64, h: f64| w / h;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        let mut picked: Option<Value> = None;
        if chip(ui, t, "Bebas", lock.is_none()) {
            picked = Some(json!({"aspect": "free"}));
        }
        if chip(ui, t, "Asli", false) {
            picked = Some(json!({"aspect": "original"}));
        }
        for (text, aw, ah) in [("1:1", 1u32, 1u32), ("4:5", 4, 5), ("5:4", 5, 4), ("3:2", 3, 2), ("2:3", 2, 3), ("16:9", 16, 9), ("9:16", 9, 16)] {
            let on = lock.is_some_and(|(lw, lh)| (ratio_of(lw as f64, lh as f64) - ratio_of(aw as f64, ah as f64)).abs() < 0.01);
            if chip(ui, t, text, on) {
                picked = Some(json!({"aspect": [aw, ah], "orientation": "given"}));
            }
        }
        if let Some(p) = picked
            && let Err(e) = app.run("crop.aspect", p)
        {
            app.toast(&ctx, format!("{}: {e}", l("Potong gagal")));
        }
    });
    heading(ui, t, "Putar & balik");
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        for (text, command) in [
            ("⟲ Kiri", "photo.rotateLeft"),
            ("⟳ Kanan", "photo.rotateRight"),
            ("Cermin ↔", "photo.flipHorizontal"),
            ("Cermin ↕", "photo.flipVertical"),
        ] {
            if chip(ui, t, text, false)
                && let Err(e) = app.run(command, json!({}))
            {
                log::warn!("phone: {command}: {e}");
            }
        }
    });
    ui.add_space(6.0);
    slider(app, ui, t, "crop.angle", "Luruskan", d);
    // level the horizon (or plumb lines) found in the photo, through the crop angle
    if chip(ui, t, "Luruskan otomatis", false) {
        match app.run("crop.autoStraighten", json!({})) {
            Ok(r) if r["changed"] == json!(true) => {
                let angle = r["angle"].as_f64().unwrap_or(0.0);
                app.toast(&ctx, format!("{} {angle:+.1}°", l("Diluruskan")));
            }
            Ok(_) => app.toast(&ctx, l("Tidak ada garis lurus yang jelas di foto ini")),
            Err(e) => app.toast(&ctx, format!("{}: {e}", l("Gagal meluruskan"))),
        }
    }
    heading(ui, t, "Perspektif otomatis");
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        use lightcraft_develop::Upright;
        for (text, mode, value) in [
            ("Mati", Upright::Off, "off"),
            ("Otomatis", Upright::Auto, "auto"),
            ("Datar", Upright::Level, "level"),
            ("Tegak", Upright::Vertical, "vertical"),
            ("Penuh", Upright::Full, "full"),
        ] {
            let on = d.geometry.upright == mode;
            if chip(ui, t, text, on) && !on {
                match app.run("geometry.upright", json!({"mode": value})) {
                    Ok(r) => {
                        if let Some(note) = r["note"].as_str().filter(|n| !n.is_empty()) {
                            app.toast(&ctx, note.to_owned());
                        }
                    }
                    Err(e) => app.toast(&ctx, format!("{}: {e}", l("Perspektif gagal"))),
                }
            }
        }
    });
}

/// The photo's edit history, newest first: a tap goes back (or forward again) to that step.
fn history(app: &mut LightcraftApp, ui: &mut egui::Ui, t: &Tokens) {
    let list = app.run("history.list", json!({})).unwrap_or(Value::Null);
    let steps: Vec<String> = list["history"].as_array().map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_owned)).collect()).unwrap_or_default();
    let cursor = list["cursor"].as_u64().map(|c| c as usize);
    if steps.is_empty() {
        ui.label(egui::RichText::new(l("Belum ada riwayat edit")).font(t.font(14.0)).color(t.text_dim));
        return;
    }
    ui.label(
        egui::RichText::new(l("Ketuk satu langkah untuk kembali ke keadaan itu. Langkah sesudahnya tetap ada sampai Anda mengedit lagi."))
            .font(t.font(12.0))
            .color(t.text_dim),
    );
    ui.add_space(4.0);
    let width = ui.available_width();
    let mut go = None;
    for i in (0..steps.len()).rev() {
        let here = cursor == Some(i);
        let later = cursor.is_some_and(|c| i > c);
        let (rect, resp) = ui.allocate_exact_size(vec2(width, 44.0), Sense::click());
        let name = format!("{}. {}", i + 1, crate::i18n::tr(&steps[i]));
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, here, name.clone()));
        let p = ui.painter();
        if here {
            p.rect_filled(rect, 8.0, t.accent.gamma_multiply(0.22));
        } else if resp.is_pointer_button_down_on() {
            p.rect_filled(rect, 8.0, t.divider);
        }
        let color = if here {
            t.accent
        } else if later {
            t.text_dim
        } else {
            t.text
        };
        p.text(pos2(rect.left() + 12.0, rect.center().y), Align2::LEFT_CENTER, &name, t.font(15.0), color);
        if here {
            p.text(pos2(rect.right() - 12.0, rect.center().y), Align2::RIGHT_CENTER, l("Sekarang"), t.semibold(12.0), t.accent);
        }
        if resp.clicked() && !here {
            go = Some(i);
        }
    }
    if let Some(i) = go
        && let Err(e) = app.run("history.restore", json!({"index": i}))
    {
        log::warn!("phone: history.restore {i}: {e}");
    }
}

/// The ⋮ menu: the commands the desktop menu bar carried.
fn menu(app: &mut LightcraftApp, ctx: &egui::Context, t: &Tokens) {
    if !ctx.data(|d| d.get_temp::<bool>(menu_key()).unwrap_or(false)) {
        return;
    }
    const ITEMS: [(&str, &str); 12] = [
        ("Impor foto…", "file.addPhotos"),
        ("Simpan langsung", SAVE_COMMAND),
        ("Simpan…", SAVE_OPTIONS_COMMAND),
        ("Salin edit", "develop.copy"),
        ("Tempel edit", "develop.paste"),
        ("Tempel edit ke semua foto", PASTE_ALL_COMMAND),
        ("Buat salinan virtual", "photo.virtualCopy"),
        ("Hapus semua edit", "develop.reset"),
        ("Urungkan", "edit.undo"),
        ("Tentang & lisensi", ABOUT_COMMAND),
        ("Ganti ke English", LANGUAGE_COMMAND),
        ("Keluar", QUIT_COMMAND),
    ];
    let mut close = false;
    let shown = egui::Area::new(egui::Id::unique("lightcraft-phone-menu-area"))
        .order(egui::Order::Foreground)
        .anchor(Align2::RIGHT_TOP, vec2(-8.0, TOP_BAR_H + TOP_INSET))
        .show(ctx, |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_width(240.0);
                ui.spacing_mut().item_spacing.y = 2.0;
                for (label, command) in ITEMS {
                    let text = egui::RichText::new(l(label)).font(t.font(16.0)).color(t.text);
                    if ui.add_sized([240.0, 48.0], egui::Button::new(text).frame(false)).clicked() {
                        if command == ABOUT_COMMAND {
                            about::open();
                        } else if command == LANGUAGE_COMMAND {
                            let next = if lang::english() { crate::i18n::Locale::Id } else { crate::i18n::Locale::En };
                            app.ui.language = next;
                            crate::i18n::set_language(next);
                        } else if command == QUIT_COMMAND {
                            QUIT.store(true, Ordering::Relaxed);
                        } else if command == SAVE_COMMAND {
                            save_photo(app, ctx, None);
                        } else if command == SAVE_OPTIONS_COMMAND {
                            open_save_sheet(app, ctx);
                        } else if let Some(message) = edits_command(app, command) {
                            app.toast(ctx, message);
                        } else if let Err(e) = app.run(command, json!({})) {
                            log::warn!("phone menu: {command}: {e}");
                        }
                        close = true;
                    }
                }
            });
        });
    // a tap anywhere else closes it (the ⋮ button toggles it itself)
    let menu_rect = shown.response.rect;
    // the tap that opened it (the bottom row's Menu) lifts in this same frame: not a tap outside
    let opened_now = ctx.data(|d| d.get_temp::<u64>(menu_opened_key())) == Some(ctx.cumulative_frame_nr());
    let outside = !opened_now && release_pos(ctx).is_some_and(|p| !menu_rect.contains(p) && p.y > TOP_BAR_H + TOP_INSET);
    if close || outside {
        ctx.data_mut(|d| d.insert_temp(menu_key(), false));
    }
}

/// Where the primary button (or finger) came up in this frame. Read from the release event itself:
/// a touch screen sends the pointer gone right after the lift, so `interact_pos` is empty by then.
fn release_pos(ctx: &egui::Context) -> Option<egui::Pos2> {
    ctx.input(|i| {
        i.events.iter().rev().find_map(|e| match e {
            egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: false, .. } => Some(*pos),
            _ => None,
        })
    })
}

/// A finger-sized button: the icon, with its label under it when `labelled`; `name` is what it is
/// called (shown under it, and given to the accessibility tree).
fn button(ui: &mut egui::Ui, icon: Icon, name: &str, labelled: bool, size: Vec2, on: bool, enabled: bool) -> bool {
    let t = Tokens::get(ui.ctx());
    let label = if labelled { Some(name) } else { None };
    let (rect, resp) = ui.allocate_exact_size(size, if enabled { Sense::click() } else { Sense::hover() });
    let name = crate::i18n::tr(l(name)).to_owned();
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, enabled, on, name.clone()));
    let p = ui.painter();
    if on {
        p.rect_filled(rect.shrink(3.0), 10.0, t.accent.gamma_multiply(0.22));
    } else if resp.is_pointer_button_down_on() {
        p.rect_filled(rect.shrink(3.0), 10.0, t.chrome.gamma_multiply(1.3));
    }
    let color = if !enabled {
        t.text_dim.gamma_multiply(0.5)
    } else if on {
        t.accent
    } else {
        t.icon
    };
    let icon_size = 24.0;
    let icon_center = if label.is_some() { pos2(rect.center().x, rect.top() + 22.0) } else { rect.center() };
    paint(p, Rect::from_center_size(icon_center, Vec2::splat(icon_size)), icon, color);
    if let Some(label) = label {
        let text_color = if on {
            t.accent
        } else if enabled {
            t.text
        } else {
            t.text_dim.gamma_multiply(0.5)
        };
        p.text(pos2(rect.center().x, rect.bottom() - 14.0), Align2::CENTER_CENTER, crate::i18n::tr(l(label)), t.font(12.0), text_color);
    }
    enabled && resp.clicked()
}

/// Touch diagnostics (⋮ → Touch diagnostics): what the app saw of each touch, shown on screen so a
/// phone user can report it with a screenshot. The Android shell feeds the raw input before and after
/// LightCraft's own input hook; the overlay adds the blocking state at each press and two test
/// buttons, one plain egui and one framework button, to compare.
pub mod diag {
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, Ordering};

    use crate::LightcraftApp;
    use crate::theme::Tokens;

    static ON: AtomicBool = AtomicBool::new(false);

    struct Log {
        lines: Vec<String>,
        egui_taps: u32,
        frame: u64,
        passes: u32,
        max_passes: u32,
    }

    static LOG: Mutex<Log> = Mutex::new(Log { lines: Vec::new(), egui_taps: 0, frame: u64::MAX, passes: 0, max_passes: 0 });

    pub(super) fn shown() -> bool {
        ON.load(Ordering::Relaxed)
    }

    fn push(line: String) {
        if let Ok(mut log) = LOG.lock() {
            log.lines.push(line);
            let n = log.lines.len();
            if n > 9 {
                log.lines.drain(..n - 9);
            }
        }
    }

    fn summary(events: &[egui::Event]) -> String {
        let mut out = String::new();
        for e in events {
            let s = match e {
                egui::Event::Touch { phase, .. } => match phase {
                    egui::TouchPhase::Start => "T+",
                    egui::TouchPhase::Move => "",
                    egui::TouchPhase::End => "T-",
                    egui::TouchPhase::Cancel => "Tx",
                },
                egui::Event::PointerMoved(_) => "",
                egui::Event::PointerButton { pressed: true, .. } => "P+",
                egui::Event::PointerButton { pressed: false, .. } => "P-",
                egui::Event::PointerGone => "G",
                egui::Event::Key { key, pressed: true, .. } => {
                    out.push_str(&format!("K:{key:?} "));
                    ""
                }
                _ => "",
            };
            if !s.is_empty() {
                out.push_str(s);
                out.push(' ');
            }
        }
        let moves = events.iter().filter(|e| matches!(e, egui::Event::PointerMoved(_))).count();
        let tmoves = events.iter().filter(|e| matches!(e, egui::Event::Touch { phase: egui::TouchPhase::Move, .. })).count();
        if moves + tmoves > 0 {
            out.push_str(&format!("m{moves}/t{tmoves}"));
        }
        out.trim().to_owned()
    }

    fn interesting(events: &[egui::Event]) -> bool {
        events.iter().any(|e| {
            matches!(
                e,
                egui::Event::Touch { phase: egui::TouchPhase::Start | egui::TouchPhase::End | egui::TouchPhase::Cancel, .. }
                    | egui::Event::PointerButton { .. }
                    | egui::Event::PointerGone
                    | egui::Event::Key { pressed: true, .. }
            )
        })
    }

    /// The Android shell's raw input, before and after LightCraft's input hook.
    pub fn note_raw(before: &[egui::Event], after: &[egui::Event]) {
        if !ON.load(Ordering::Relaxed) || !(interesting(before) || interesting(after)) {
            return;
        }
        let (b, a) = (summary(before), summary(after));
        push(if a == b { format!("in: {b}") } else { format!("in: {b}  →  {a}") });
    }

    pub(super) fn show(app: &mut LightcraftApp, ctx: &egui::Context, t: &Tokens) {
        // passes per host frame (a discarded pass reruns the frame)
        if let Ok(mut log) = LOG.lock() {
            let frame = ctx.cumulative_frame_nr();
            if log.frame == frame {
                log.passes += 1;
            } else {
                log.frame = frame;
                log.passes = 1;
            }
            log.max_passes = log.max_passes.max(log.passes);
        }
        if !ON.load(Ordering::Relaxed) {
            return;
        }
        let press = ctx.input(|i| {
            i.events.iter().find_map(|e| match e {
                egui::Event::PointerButton { pos, pressed: true, .. } => Some(*pos),
                _ => None,
            })
        });
        if let Some(at) = press {
            let layer = ctx.layer_id_at(at).map(|l| format!("{:?}", l.order)).unwrap_or_else(|| "-".into());
            let modal = ctx.memory(|m| m.top_modal_layer()).map(|l| format!("{:?}", l.order)).unwrap_or_else(|| "-".into());
            push(format!(
                "tekan ({:.0},{:.0}) layer={layer} modal={modal} dialog={} notice={} lib={} ukur={} pass#{}",
                at.x,
                at.y,
                app.ui.dialog.is_some(),
                crate::panels::notices::blocks_input(app),
                crate::panels::library_problem::blocks_dialog_input(app),
                craft::ui::runtime::measure::active(ctx),
                ctx.current_pass_index(),
            ));
        }
        let screen = ctx.content_rect();
        egui::Area::new(egui::Id::unique("lightcraft-phone-diag"))
            .order(egui::Order::Foreground)
            .fixed_pos(egui::pos2(screen.left() + 6.0, screen.top() + super::TOP_BAR_H + super::TOP_INSET + 4.0))
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).fill(egui::Color32::from_black_alpha(225)).show(ui, |ui| {
                    ui.set_width(screen.width() - 24.0);
                    let small = t.font(11.0);
                    let (egui_taps, max_passes, lines) = LOG.lock().map(|l| (l.egui_taps, l.max_passes, l.lines.clone())).unwrap_or_default();
                    ui.label(
                        egui::RichText::new(format!(
                            "Diagnosa sentuh  ppp={:.2} zoom={:.2} pass/frame maks={max_passes}",
                            ctx.pixels_per_point(),
                            ctx.zoom_factor()
                        ))
                        .font(t.semibold(12.0))
                        .color(egui::Color32::WHITE),
                    );
                    ui.horizontal(|ui| {
                        if ui.add_sized([150.0, 44.0], egui::Button::new(format!("Tes egui: {egui_taps}"))).clicked()
                            && let Ok(mut log) = LOG.lock()
                        {
                            log.egui_taps += 1;
                        }
                        if ui.add_sized([70.0, 44.0], egui::Button::new("Hapus")).clicked()
                            && let Ok(mut log) = LOG.lock()
                        {
                            log.lines.clear();
                        }
                    });
                    for line in &lines {
                        ui.label(egui::RichText::new(line).font(small.clone()).color(egui::Color32::from_gray(230)));
                    }
                });
            });
    }
}
