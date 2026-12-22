//! The phone layout under a finger: the same event order the Android build receives from
//! egui-winit (seen on a real phone with the touch diagnostics: `T+ P+ m1` on landing, `T- P- G` on
//! lifting, touch moves while dragging), at a phone's size and scale. Screenshots of each step go
//! to `$LC_PHONE_SHOTS` when it is set.

use std::time::Duration;

use egui::{Event, Modifiers, PointerButton, Pos2, TouchDeviceId, TouchId, TouchPhase, pos2, vec2};

use crate::headless::Headless;
use crate::state::ViewMode;
use crate::{LightcraftApp, Services};

const T: Duration = Duration::from_secs(30);
const SIZE: [f32; 2] = [411.0, 914.0];

struct Phone {
    h: Headless,
    shot: u32,
    failed: Vec<String>,
}

/// A JPEG's width and height, from its frame header.
fn jpeg_size(b: &[u8]) -> Option<(u32, u32)> {
    let mut i = 2;
    while i + 9 < b.len() {
        if b[i] != 0xFF {
            return None;
        }
        let marker = b[i + 1];
        let len = usize::from(u16::from_be_bytes([b[i + 2], b[i + 3]]));
        if matches!(marker, 0xC0..=0xC3) {
            let h = u32::from(u16::from_be_bytes([b[i + 5], b[i + 6]]));
            let w = u32::from(u16::from_be_bytes([b[i + 7], b[i + 8]]));
            return Some((w, h));
        }
        i += 2 + len;
    }
    None
}

fn touch(phase: TouchPhase, pos: Pos2) -> Event {
    Event::Touch { device_id: TouchDeviceId(1), id: TouchId(0), phase, pos, force: None }
}

impl Phone {
    fn new() -> Self {
        crate::phone::enable();
        // the writers the Android shell installs
        let services = Services {
            write_shared: Some(std::sync::Arc::new(lightcraft_engine::export::write_file)),
            write: Some(Box::new(lightcraft_engine::export::write_file)),
            ..Services::default()
        };
        let mut app = LightcraftApp::new(lightcraft_engine::Session::with_demo(), services);
        app.ui.view = ViewMode::PhotoGrid;
        app.ui.left_panel = false;
        // the checks below read the phone screens' own (Indonesian) words; the Android build starts in English
        app.ui.language = crate::i18n::Locale::Id;
        let mut h = Headless::new(app, SIZE, 2.625);
        h.settle(T);
        Phone { h, shot: 0, failed: Vec::new() }
    }

    fn frame(&mut self, events: Vec<Event>) {
        self.h.queue_events(events);
        self.h.step();
    }

    fn settle(&mut self) {
        self.h.settle(T);
        for _ in 0..3 {
            self.h.step();
        }
    }

    fn down(&mut self, at: Pos2) {
        self.frame(vec![
            touch(TouchPhase::Start, at),
            Event::PointerMoved(at),
            Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE },
        ]);
    }

    fn up(&mut self, at: Pos2) {
        self.frame(vec![
            touch(TouchPhase::End, at),
            Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE },
            Event::PointerGone,
        ]);
    }

    fn tap(&mut self, at: Pos2) {
        self.down(at);
        self.h.step();
        self.up(at);
        self.settle();
    }

    /// A finger dragged from `from` to `to` in `steps` moves.
    fn drag(&mut self, from: Pos2, to: Pos2, steps: usize) {
        self.down(from);
        for i in 1..=steps {
            let p = from + (to - from) * (i as f32 / steps as f32);
            self.frame(vec![touch(TouchPhase::Move, p), Event::PointerMoved(p)]);
        }
        self.up(to);
        self.settle();
    }

    /// Where `text` was painted (the centre of its first occurrence).
    fn find(&self, text: &str) -> Option<Pos2> {
        self.h.view.painted_shapes().iter().find_map(|s| match s {
            egui::epaint::Shape::Text(t) if t.galley.job.text == text => Some(t.pos + t.galley.rect.center().to_vec2()),
            _ => None,
        })
    }

    /// Taps `tool` in the tool row at `row_y`: the row is scrolled back to its start, then a
    /// little at a time until the tool shows.
    fn reach(&mut self, tool: &str, row_y: f32) {
        let near = |p: &Phone| {
            p.h.view.painted_shapes().iter().find_map(|s| match s {
                egui::epaint::Shape::Text(t) if t.galley.job.text == tool => {
                    let c = t.pos + t.galley.rect.center().to_vec2();
                    ((c.y - row_y).abs() < 40.0 && c.x > 10.0 && c.x < SIZE[0] - 10.0).then_some(c)
                }
                _ => None,
            })
        };
        for _ in 0..3 {
            self.drag(pos2(20.0, row_y), pos2(SIZE[0] - 20.0, row_y), 10);
        }
        for _ in 0..12 {
            if let Some(at) = near(self) {
                self.tap(at);
                return;
            }
            self.drag(pos2(300.0, row_y), pos2(160.0, row_y), 40);
        }
        self.failed.push(format!("`{tool}` is not in the tool row"));
    }

    fn at(&mut self, text: &str) -> Pos2 {
        match self.find(text) {
            Some(p) => p,
            None => {
                self.failed.push(format!("`{text}` is not on screen"));
                pos2(-100.0, -100.0)
            }
        }
    }

    /// `text` in the open sheet, scrolling the sheet until it is on screen. Text scrolled past the
    /// sheet's top is still painted (clipped) above it, so a find there scrolls back; the drags are slow,
    /// so the sheet does not fling past it.
    fn in_sheet(&mut self, text: &str) -> Pos2 {
        // the sheet's content, below its heading and above the tool row
        let (top, bottom) = (SIZE[1] * 0.6, SIZE[1] - 100.0);
        for _ in 0..16 {
            match self.find(text) {
                Some(p) if p.y >= top && p.y < bottom => return p,
                Some(p) if p.y < top => self.drag(pos2(SIZE[0] * 0.5, SIZE[1] * 0.65), pos2(SIZE[0] * 0.5, SIZE[1] * 0.8), 30),
                _ => self.drag(pos2(SIZE[0] * 0.5, SIZE[1] * 0.85), pos2(SIZE[0] * 0.5, SIZE[1] * 0.7), 30),
            }
        }
        self.at(text)
    }

    fn check(&mut self, ok: bool, what: String) {
        if !ok {
            let name = format!("GAGAL-{}", self.failed.len() + 1);
            self.shot(&name);
            self.failed.push(what);
        }
    }

    fn shows_prefix(&self, text: &str) -> bool {
        self.h.view.painted_shapes().iter().any(|s| matches!(s, egui::epaint::Shape::Text(t) if t.galley.job.text.starts_with(text)))
    }

    fn shows(&self, text: &str) -> bool {
        self.find(text).is_some()
    }

    fn value(&self, control: &str) -> f64 {
        let id = self.h.app.session.active().expect("a photo is open");
        let d = self.h.app.session.develop_of(id).expect("develop settings");
        lightcraft_develop::controls::get(&d, control).expect("known control")
    }

    fn shot(&mut self, name: &str) {
        let Some(dir) = std::env::var_os("LC_PHONE_SHOTS") else { return };
        self.shot += 1;
        let img = self.h.paint();
        let pixels = lightcraft_raster::Rgba8 {
            width: img.size[0],
            height: img.size[1],
            data: img.pixels.iter().map(|c| c.to_srgba_unmultiplied()).collect(),
        };
        let png = lightcraft_codecs::encode_png(&lightcraft_codecs::EncodeImage::rgba8(&pixels), &lightcraft_codecs::EncodeMeta::default()).unwrap();
        let _ = std::fs::create_dir_all(&dir);
        std::fs::write(std::path::Path::new(&dir).join(format!("{:02}-{name}.png", self.shot)), png).unwrap();
    }
}

#[test]
fn phone_layout_under_a_finger() {
    let mut p = Phone::new();
    p.settle();
    p.shot("galeri");

    // the bottom row's Menu opens the menu, and it stays open
    let menu = p.at("Menu");
    p.tap(menu);
    p.shot("menu-bawah");
    {
        let ok = p.shows("Impor foto…");
        p.check(ok, "the bottom Menu opens the menu".to_string());
    }
    // a tap outside closes it
    p.tap(pos2(200.0, 500.0));
    {
        let ok = !p.shows("Impor foto…");
        p.check(ok, "a tap outside closes the menu".to_string());
    }

    // the top ⋮ opens it too, and an entry runs
    p.tap(pos2(SIZE[0] - 32.0, 8.0 + 26.0));
    {
        let ok = p.shows("Impor foto…");
        p.check(ok, "the top ⋮ opens the menu".to_string());
    }
    {
        let ok = !p.shows("Diagnosa sentuh");
        p.check(ok, "the touch test is no longer in the menu".to_string());
    }
    {
        let at = p.at("Tentang & lisensi");
        p.tap(at);
    }
    {
        let ok = !p.shows("Impor foto…");
        p.check(ok, "choosing an entry closes the menu".to_string());
    }
    {
        let ok = p.shows("Tentang & lisensi");
        p.check(ok, "the about screen opens".to_string());
    }
    p.shot("tentang");
    let active = p.h.app.session.active();
    p.drag(pos2(200.0, 700.0), pos2(200.0, 200.0), 12);
    p.shot("tentang-gulir");
    for _ in 0..40 {
        if p.shows("NOTICE") {
            break;
        }
        // (the first drag already went past its heading, into its long text)
        p.drag(pos2(200.0, 400.0), pos2(200.0, 600.0), 40);
    }
    {
        let ok = p.shows("NOTICE");
        p.check(ok, "the about screen carries the NOTICE".to_string());
    }
    {
        let ok = p.h.app.ui.view == ViewMode::PhotoGrid && p.h.app.session.active() == active;
        p.check(ok, "a drag on the about screen does not reach the photos under it".into());
    }
    {
        let at = p.at("Tutup");
        p.tap(at);
    }
    {
        let ok = !p.shows("Tentang & lisensi");
        p.check(ok, "Tutup closes the about screen".to_string());
    }

    // a tap on a photo in the grid opens that photo (the second cell of the first row)
    let (_, ids) = p.h.app.session.visible_shared();
    let cell = ((SIZE[0] - 6.0) / 3.0).floor();
    p.tap(pos2(cell * 1.5 + 3.0, 60.0 + cell / 2.0));
    p.shot("galeri-ketuk");
    {
        let ok = p.h.app.ui.view == ViewMode::Detail && p.h.app.session.active() == ids.get(1).copied();
        p.check(ok, format!("a tap on the second photo opens it (view {:?}, active {:?})", p.h.app.ui.view, p.h.app.session.active()));
    }
    p.tap(pos2(28.0, 34.0));
    {
        let ok = p.h.app.ui.view == ViewMode::PhotoGrid;
        p.check(ok, "Back returns to the grid".into());
    }
    // a swipe scrolls the grid without opening anything
    p.drag(pos2(200.0, 700.0), pos2(200.0, 250.0), 12);
    p.shot("galeri-gulir");
    {
        let ok = p.h.app.ui.view == ViewMode::PhotoGrid;
        p.check(ok, "a swipe on the grid does not open a photo".into());
    }

    // Edit opens the photo
    {
        let at = p.at("Edit");
        p.tap(at);
    }
    {
        let ok = (p.h.app.ui.view) == (ViewMode::Detail);
        p.check(ok, "Edit opens the photo".to_string());
    }
    p.shot("edit");

    // Cahaya: the sheet opens with its sliders
    {
        let at = p.at("Cahaya");
        p.tap(at);
    }
    p.shot("cahaya");
    {
        let ok = p.shows("Eksposur");
        p.check(ok, "Light shows its sliders".to_string());
    }
    let label = p.at("Kontras");
    let track_y = label.y + 30.0;
    let before = p.value("light.contrast");
    // a tap right of the thumb adds one, left of it takes one away (no jump to the finger)
    p.tap(pos2(SIZE[0] * 0.85, track_y));
    {
        let v = p.value("light.contrast");
        p.check(v == before + 1.0, format!("a tap right of the thumb adds 1 ({before} → {v})"));
    }
    p.tap(pos2(SIZE[0] * 0.85, track_y));
    {
        let v = p.value("light.contrast");
        p.check(v == before + 2.0, format!("a second tap adds another 1 ({v})"));
    }
    p.tap(pos2(SIZE[0] * 0.15, track_y));
    p.tap(pos2(SIZE[0] * 0.15, track_y));
    p.tap(pos2(SIZE[0] * 0.15, track_y));
    {
        let v = p.value("light.contrast");
        p.check(v == before - 1.0, format!("three taps left of it take 3 away ({v})"));
    }
    p.shot("cahaya-ketuk");
    {
        let at = p.at("Reset");
        p.tap(at);
    }
    // a tap on Exposure moves it by its own step (0.01)
    let exposure = p.at("Eksposur");
    p.tap(pos2(SIZE[0] * 0.9, exposure.y + 30.0));
    {
        let v = p.value("light.exposure");
        p.check((v - 0.01).abs() < 1e-9, format!("a tap adds Exposure's one step ({v})"));
    }
    {
        let at = p.at("Reset");
        p.tap(at);
    }
    // the thumb (Contrast is centred: at 0 it sits mid-track): one tap leaves it alone, a quick
    // double tap puts the default back
    p.tap(pos2(SIZE[0] * 0.85, track_y));
    p.tap(pos2(SIZE[0] * 0.85, track_y));
    let thumb = pos2(SIZE[0] * 0.5, track_y);
    for _ in 0..40 {
        p.h.step(); // well past the double-tap window, so the last tap starts afresh
    }
    p.tap(thumb);
    {
        let v = p.value("light.contrast");
        p.check(v == before + 2.0, format!("one tap on the thumb changes nothing ({v})"));
    }
    for _ in 0..40 {
        p.h.step();
    }
    p.down(thumb);
    p.h.step();
    p.up(thumb);
    p.h.step();
    p.down(thumb);
    p.h.step();
    p.up(thumb);
    p.settle();
    {
        let v = p.value("light.contrast");
        p.check(v == 0.0, format!("a double tap on the thumb puts Contrast back to 0 ({v})"));
    }
    // a drag moves it by how far the finger went
    p.drag(pos2(SIZE[0] * 0.5, track_y), pos2(SIZE[0] * 0.5 + 80.0, track_y), 8);
    let after = p.value("light.contrast");
    p.shot("cahaya-geser");
    {
        let ok = after > before + 10.0;
        p.check(ok, format!("a drag to the right raises Contrast ({before} → {after})"));
    }
    // Reset puts it back
    {
        let at = p.at("Reset");
        p.tap(at);
    }
    {
        let ok = (p.value("light.contrast")) == (0.0);
        p.check(ok, "Reset puts the sliders back".to_string());
    }
    // Undo/redo run (the top bar's arrows)
    p.drag(pos2(SIZE[0] * 0.5, track_y), pos2(SIZE[0] * 0.5 - 60.0, track_y), 6);
    let lowered = p.value("light.contrast");
    {
        let ok = lowered < -5.0;
        p.check(ok, format!("dragged left: {lowered}"));
    }

    // every tool opens its sheet; the row scrolls sideways to reach the last ones
    for (tool, shows) in [("Warna", "Suhu"), ("HSL", "Merah"), ("Efek", "Tekstur")] {
        {
            let at = p.at(tool);
            p.tap(at);
        }
        p.shot(tool);
        {
            let ok = p.shows(shows);
            p.check(ok, format!("{tool} shows {shows}"));
        }
    }
    // HSL: a colour dot picks the band
    {
        let at = p.at("HSL");
        p.tap(at);
    }
    {
        let ok = p.shows("Merah");
        p.check(ok, "p.shows(\"Merah\")".into());
    }
    let row = p.at("Merah");
    // the dots sit above the band's heading
    p.tap(pos2(14.0 + 18.0 + 5.0 * 44.0, row.y - 36.0));
    p.shot("hsl-biru");
    {
        let ok = p.shows("Biru");
        p.check(ok, "the sixth dot picks Blue".to_string());
    }

    // scroll the tool row to its end
    let tools_y = p.at("Cahaya").y;
    // (Gradasi and Detail sit in the middle of the row: tapped after a short swipe, before they scroll off)
    p.drag(pos2(300.0, tools_y), pos2(150.0, tools_y), 10);
    for (tool, shows) in [("Gradasi", "Bayangan"), ("Detail", "Penajaman")] {
        {
            let at = p.at(tool);
            p.tap(at);
        }
        p.shot(tool);
        {
            let ok = p.shows(shows);
            p.check(ok, format!("{tool} shows {shows}"));
        }
    }
    p.drag(pos2(SIZE[0] - 20.0, tools_y), pos2(20.0, tools_y), 10);
    p.drag(pos2(SIZE[0] - 20.0, tools_y), pos2(20.0, tools_y), 10);
    p.shot("baris-alat-geser");
    for (tool, shows) in [("Optik", "Distorsi"), ("Kurva", "Sorotan"), ("Potong", "Rasio")] {
        p.reach(tool, tools_y);
        p.shot(tool);
        {
            let ok = p.shows(shows);
            p.check(ok, format!("{tool} shows {shows}"));
        }
    }
    // Potong: 1:1 makes a square crop, Asli resets it
    {
        let at = p.at("1:1");
        p.tap(at);
    }
    p.shot("potong-1-1");
    let id = p.h.app.session.active().unwrap();
    let crop = p.h.app.session.develop_of(id).unwrap().crop;
    {
        let ok = format!("{crop:?}") != format!("{:?}", lightcraft_develop::DevelopSettings::default().crop);
        p.check(ok, "1:1 changes the crop".to_string());
    }
    {
        let at = p.at("Asli");
        p.tap(at);
    }
    // Luruskan otomatis levels the photo or says there are no clear lines
    let angle = p.value("crop.angle");
    {
        let at = p.at("Luruskan otomatis");
        p.tap(at);
    }
    p.settle();
    p.shot("luruskan-otomatis");
    {
        let after = p.value("crop.angle");
        let ok = after != angle || p.shows("Tidak ada garis lurus yang jelas di foto ini");
        p.check(ok, format!("Luruskan otomatis levels or explains ({angle} → {after})"));
    }
    // (further down the sheet)
    p.drag(pos2(SIZE[0] * 0.5, SIZE[1] - 250.0), pos2(SIZE[0] * 0.5, SIZE[1] - 550.0), 30);
    p.shot("potong-gulir");
    {
        let ok = p.shows("Perspektif otomatis") && p.shows("Tegak");
        p.check(ok, "the crop sheet offers automatic perspective".into());
    }

    // Masker: an AI selection adds a mask (or says nothing was found); its sliders change that
    // mask, not the whole photo; Hapus masker takes it away again
    p.reach("Masker", tools_y);
    p.shot("masker");
    {
        let ok = p.shows("Pilih otomatis (AI)") && p.shows("Langit") && p.shows("Wajah");
        p.check(ok, "Masker shows the AI choices".into());
    }
    let masks = |p: &Phone| p.h.app.session.active().and_then(|id| p.h.app.session.develop_of(id)).map_or(0, |d| d.masks.len());
    let before = masks(&p);
    // this demo photo (an aurora over mountains) has no clear subject but a sky
    {
        let at = p.at("Subjek");
        p.tap(at);
    }
    p.settle();
    p.shot("masker-subjek");
    {
        let ok = masks(&p) == before + 1 || p.shows("Tidak ada subjek di foto ini");
        p.check(ok, format!("Subjek adds a mask or says none was found ({before} → {})", masks(&p)));
    }
    let before = masks(&p);
    {
        let at = p.at("Langit");
        p.tap(at);
    }
    p.settle();
    p.shot("masker-langit");
    let added = masks(&p) == before + 1;
    {
        let ok = added;
        p.check(ok, format!("Langit adds a sky mask ({before} → {})", masks(&p)));
    }
    if added {
        let exposure = p.value("light.exposure");
        // (the mask's sliders are under its list, further down the sheet)
        let label = p.in_sheet("Eksposur");
        p.tap(pos2(SIZE[0] * 0.9, label.y + 30.0));
        let id = p.h.app.session.active().unwrap();
        let mask_exposure = p.h.app.session.develop_of(id).unwrap().masks.last().map_or(0.0, |m| m.adjust.exposure);
        {
            let ok = mask_exposure > 0.0 && p.value("light.exposure") == exposure;
            p.check(ok, format!("the mask's Eksposur brightens the mask only ({mask_exposure})"));
        }
        {
            let at = p.in_sheet("Hapus masker");
            p.tap(at);
        }
        {
            let ok = masks(&p) == before;
            p.check(ok, "Hapus masker removes it".into());
        }
    }

    // Blur: on with a visible amount, a fixed focus shape, and the AI subject as the focus (or a
    // word that none was found)
    p.reach("Buram", tools_y);
    p.shot("blur");
    let lens = |p: &Phone| p.h.app.session.develop_of(id).unwrap().lens_blur.clone();
    {
        let at = p.at("Nyala");
        p.tap(at);
    }
    {
        let b = lens(&p);
        let ok = b.enabled && b.amount > 0.0;
        p.check(ok, format!("Nyala switches Lens Blur on with an amount ({}, {})", b.enabled, b.amount));
    }
    {
        let at = p.at("Bulat");
        p.tap(at);
    }
    {
        let b = lens(&p);
        let ok = b.shape == lightcraft_develop::FocusShape::Round && b.focus_mask.is_none();
        p.check(ok, format!("Bulat keeps a round area sharp ({:?})", b.shape));
    }
    {
        let at = p.at("Subjek AI");
        p.tap(at);
    }
    p.settle();
    p.shot("blur-subjek-ai");
    {
        let b = lens(&p);
        let ok = b.focus_mask.is_some() || p.shows("Tidak ada subjek di foto ini");
        p.check(ok, format!("Subjek AI focuses on the subject or says none was found ({:?})", b.focus_mask));
    }
    {
        let at = p.at("Mati");
        p.tap(at);
    }
    {
        let ok = !lens(&p).enabled;
        p.check(ok, "Mati switches Lens Blur off".into());
    }

    // the photo, between the top bar and an open sheet
    let photo_at = pos2(SIZE[0] * 0.5, SIZE[1] * 0.25);
    let develop = |p: &Phone| (*p.h.app.session.develop_of(id).unwrap()).clone();

    // Kurva: a tap right of Sorotan lifts the highlights' part of the tone curve
    p.reach("Kurva", tools_y);
    let label = p.at("Sorotan");
    p.tap(pos2(SIZE[0] * 0.9, label.y + 30.0));
    {
        let v = p.value("curve.highlights");
        p.check(v > 0.0, format!("a tap right of Sorotan raises the curve's highlights ({v})"));
    }

    // Noda: a tap on the photo removes a spot there; the last one can be taken back; the automatic
    // finders answer (the built-in face detector, no download)
    p.reach("Noda", tools_y);
    p.shot("noda");
    let spots = develop(&p).spots.len();
    p.tap(photo_at);
    p.shot("noda-ketuk");
    {
        let n = develop(&p).spots.len();
        p.check(n == spots + 1, format!("a tap on the photo adds a spot ({spots} → {n})"));
    }
    {
        let at = p.at("Hapus titik terakhir");
        p.tap(at);
    }
    {
        let n = develop(&p).spots.len();
        p.check(n == spots, format!("Hapus titik terakhir takes it back ({n})"));
    }
    {
        let at = p.at("Cari noda kulit");
        p.tap(at);
    }
    p.shot("noda-kulit");
    {
        let ok = !p.shows_prefix("Gagal mencari");
        p.check(ok, "finding blemishes runs with the built-in face detector".into());
    }

    // Mata merah: a box dragged around an eye adds a correction; Hapus semua removes them
    p.reach("Mata merah", tools_y);
    p.shot("mata-merah");
    let eyes = develop(&p).red_eye.len();
    p.drag(photo_at, photo_at + vec2(40.0, 30.0), 8);
    p.shot("mata-merah-kotak");
    {
        let n = develop(&p).red_eye.len();
        p.check(n == eyes + 1, format!("a box dragged on the photo fixes an eye ({eyes} → {n})"));
    }
    if p.shows("Hapus semua") {
        let at = p.at("Hapus semua");
        p.tap(at);
    }
    {
        let n = develop(&p).red_eye.len();
        p.check(n == 0, format!("Hapus semua removes the corrections ({n})"));
    }

    // a finger resting on the photo shows the original, until it lifts
    p.reach("Cahaya", tools_y);
    p.down(photo_at);
    for _ in 0..40 {
        p.frame(vec![]);
    }
    p.shot("tahan-asli");
    {
        let ok = p.h.app.ui.before_after == crate::state::BeforeAfter::Original && p.shows("Asli (sebelum diedit)");
        p.check(ok, "holding the photo shows the original".into());
    }
    // ...and keeps showing it past egui's 0.8 s click time, under a finger that trembles a little
    // (v36 on a tester's phone: the original flashed, then the edit came back under the finger)
    for k in 0..90 {
        let at = photo_at + vec2(if k % 2 == 0 { 3.0 } else { -2.0 }, if k % 3 == 0 { 2.0 } else { 0.0 });
        p.frame(vec![touch(TouchPhase::Move, at), Event::PointerMoved(at)]);
    }
    {
        let ok = p.h.app.ui.before_after == crate::state::BeforeAfter::Original && p.shows("Asli (sebelum diedit)");
        p.check(ok, "a 2-second hold still shows the original".into());
    }
    p.up(photo_at);
    p.settle();
    {
        let ok = p.h.app.ui.before_after != crate::state::BeforeAfter::Original && !p.shows("Asli (sebelum diedit)");
        p.check(ok, "lifting the finger shows the edit again".into());
    }

    // the ⋮ menu: copy this photo's edits and paste them onto every other photo
    let menu_at = pos2(SIZE[0] - 32.0, 8.0 + 26.0);
    let curve = p.value("curve.highlights");
    p.tap(menu_at);
    {
        let at = p.at("Salin edit");
        p.tap(at);
    }
    p.tap(menu_at);
    {
        let at = p.at("Tempel edit ke semua foto");
        p.tap(at);
    }
    p.shot("tempel-semua");
    {
        let (_, ids) = p.h.app.session.visible_shared();
        let pasted = ids
            .iter()
            .filter(|other| **other != id)
            .filter(|other| p.h.app.session.develop_of(**other).is_some_and(|d| d.curve.highlights == curve))
            .count();
        p.check(ids.len() > 1 && pasted == ids.len() - 1, format!("the edits reach every other photo ({pasted} of {})", ids.len() - 1));
    }
    // a virtual copy adds a photo
    let photos = |p: &mut Phone| p.h.app.session.visible_shared().1.len();
    let before = photos(&mut p);
    p.tap(menu_at);
    {
        let at = p.at("Buat salinan virtual");
        p.tap(at);
    }
    {
        let n = photos(&mut p);
        p.check(n == before + 1, format!("a virtual copy adds a photo ({before} → {n})"));
    }
    // (the copy is the photo open now)
    let id = p.h.app.session.active().unwrap();
    // save options: the size chosen here applies to Simpan below
    p.tap(menu_at);
    {
        let at = p.at("Simpan…");
        p.tap(at);
    }
    p.shot("opsi-simpan");
    {
        let ok = p.shows("Simpan cepat");
        p.check(ok, "Menu ▸ Simpan… opens the Simpan sheet".into());
    }
    {
        let at = p.in_sheet("1080 px");
        p.tap(at);
    }

    // Preset applies one (scroll the row back first)
    p.drag(pos2(20.0, tools_y), pos2(SIZE[0] - 20.0, tools_y), 10);
    p.drag(pos2(20.0, tools_y), pos2(SIZE[0] - 20.0, tools_y), 10);
    {
        let at = p.at("Preset");
        p.tap(at);
    }
    p.shot("preset");
    let history = |p: &Phone| p.h.app.session.catalog.photo(id).map(|ph| ph.history.len()).unwrap_or(0);
    let steps = history(&p);
    let first = p.find("Warm Glow").map(|at| ("Warm Glow".to_string(), at));
    if let Some((name, at)) = first {
        p.tap(at);
        {
            let ok = history(&p) > steps;
            p.check(ok, format!("tapping preset `{name}` applies it"));
        }
    }

    // Otomatis is a switch: on, then back to exactly the settings before it
    let settings = |p: &Phone| (*p.h.app.session.develop_of(id).unwrap()).clone();
    let before_auto = settings(&p);
    {
        let at = p.at("Otomatis");
        p.tap(at);
    }
    p.shot("otomatis");
    {
        let ok = (settings(&p)) != (before_auto);
        p.check(ok, "Otomatis edits the photo".to_string());
    }
    {
        let at = p.at("Otomatis");
        p.tap(at);
    }
    {
        let now = settings(&p);
        let ok = now == before_auto;
        p.check(ok, format!("a second tap puts the photo back: {}", json_diff(&before_auto, &now)));
    }
    // with edits after it (a 1:1 crop, Kontras moved), a second tap takes back only what Otomatis
    // changed: the crop and the moved slider stay (the crop used to come undone)
    {
        let at = p.at("Otomatis");
        p.tap(at);
    }
    let _ = p.h.app.run("crop.aspect", serde_json::json!({"aspect": [1, 1], "orientation": "given"}));
    p.settle();
    let cropped = settings(&p).crop;
    {
        let ok = format!("{cropped:?}") != format!("{:?}", before_auto.crop);
        p.check(ok, "1:1 crops the photo after Otomatis".into());
    }
    {
        let at = p.at("Cahaya");
        p.tap(at);
    }
    let label = p.at("Kontras");
    p.drag(pos2(SIZE[0] * 0.5, label.y + 30.0), pos2(SIZE[0] * 0.5 + 60.0, label.y + 30.0), 6);
    let contrast = settings(&p).light.contrast;
    {
        let at = p.at("Otomatis");
        p.tap(at);
    }
    {
        let now = settings(&p);
        let mut want = before_auto.clone();
        want.crop = cropped;
        want.light.contrast = contrast;
        let ok = now == want;
        p.check(ok, format!("Otomatis off keeps the crop and the moved Kontras, the rest back to before: {}", json_diff(&want, &now)));
    }
    let _ = p.h.app.run(
        "develop.merge",
        serde_json::json!({"settings": {"crop": serde_json::to_value(before_auto.crop).unwrap(), "light": {"contrast": before_auto.light.contrast}}}),
    );
    p.settle();
    {
        let at = p.at("Cahaya");
        p.tap(at);
    }

    // Watermark: at the end of the tool row
    p.drag(pos2(SIZE[0] - 20.0, tools_y), pos2(20.0, tools_y), 10);
    p.drag(pos2(SIZE[0] - 20.0, tools_y), pos2(20.0, tools_y), 10);
    {
        let name = if p.shows("Tanda air") { "Tanda air" } else { "Watermark" };
        let at = p.at(name);
        p.tap(at);
    }
    p.shot("watermark");
    {
        let ok = p.shows("Teks") && p.shows("Gambar");
        p.check(ok, "Watermark shows Teks and Gambar".into());
    }
    {
        let ok = crate::phone::watermark_export(&p.h.view.ctx).is_none();
        p.check(ok, "off until it is turned on".into());
    }
    // ✓ keeps what the sheet shows: the watermark is on afterwards (it used to vanish)
    crate::phone::watermark_confirm(&p.h.view.ctx);
    p.settle();
    {
        let ok = crate::phone::watermark_export(&p.h.view.ctx).is_some();
        p.check(ok, "✓ turns the watermark on".into());
    }
    {
        let ok = p.shows("Dipakai saat Simpan");
        p.check(ok, "the chip says it is used".into());
    }
    // turned off with the chip, ✓ leaves it off; typed text turns it on again only after the chip
    {
        let at = p.at("Dipakai saat Simpan");
        p.tap(at);
    }
    crate::phone::watermark_confirm(&p.h.view.ctx);
    p.settle();
    {
        let ok = crate::phone::watermark_export(&p.h.view.ctx).is_none();
        p.check(ok, "turned off by hand, ✓ leaves it off".into());
    }
    {
        let at = p.at("Tidak dipakai saat Simpan");
        p.tap(at);
    }
    crate::phone::reply(crate::phone::Reply::Text("© Fotografer Uji".into()));
    p.settle();
    {
        let ok = p.shows("© Fotografer Uji");
        p.check(ok, "the typed text shows in the sheet".into());
    }
    let wm = crate::phone::watermark_export(&p.h.view.ctx);
    {
        let ok = wm.as_ref().is_some_and(|w| w["text"] == "© Fotografer Uji" && w["anchor"] == "bottomRight");
        p.check(ok, format!("on, with the text, bottom right: {wm:?}"));
    }
    // a tap on the photo's top-left point moves it there: the photo's top-left corner changes
    let img = p.h.app.image_rect.expect("the photo is on screen");
    let corner = |p: &mut Phone| {
        let shot = p.h.paint();
        let ppp = 2.625;
        let (x0, x1) = (((img.left() + 4.0) * ppp) as usize, ((img.left() + img.width() * 0.45) * ppp) as usize);
        let (y0, y1) = (((img.top() + 4.0) * ppp) as usize, ((img.top() + img.height() * 0.2) * ppp) as usize);
        (y0..y1).flat_map(|y| (x0..x1).map(move |x| (x, y))).map(|(x, y)| shot.pixels[y * shot.size[0] + x]).collect::<Vec<_>>()
    };
    let before_corner = corner(&mut p);
    p.tap(pos2(
        img.left() + 22.0_f32.min(img.width() / 6.0).min(img.height() / 6.0),
        img.top() + 22.0_f32.min(img.width() / 6.0).min(img.height() / 6.0),
    ));
    p.shot("watermark-kiri-atas");
    let wm = crate::phone::watermark_export(&p.h.view.ctx);
    {
        let ok = wm.as_ref().is_some_and(|w| w["anchor"] == "topLeft");
        p.check(ok, format!("the top-left point places it top left: {wm:?}"));
    }
    let after_corner = corner(&mut p);
    let changed = before_corner.iter().zip(&after_corner).filter(|(a, b)| a != b).count();
    {
        let ok = changed > 200;
        p.check(ok, format!("the watermark is drawn in the photo's top-left corner ({changed} pixels changed)"));
    }
    // a graphic replaces the text
    let logo = std::env::temp_dir().join(format!("lc-phone-logo-{}.png", std::process::id()));
    {
        let px = lightcraft_raster::Rgba8 { width: 40, height: 20, data: vec![[220, 30, 30, 200]; 800] };
        let png = lightcraft_codecs::encode_png(&lightcraft_codecs::EncodeImage::rgba8(&px), &lightcraft_codecs::EncodeMeta::default()).unwrap();
        std::fs::write(&logo, png).unwrap();
    }
    crate::phone::reply(crate::phone::Reply::Image(logo.to_string_lossy().into_owned()));
    p.settle();
    p.shot("watermark-gambar");
    let wm = crate::phone::watermark_export(&p.h.view.ctx);
    {
        let ok = wm.as_ref().is_some_and(|w| w["image"] == logo.to_string_lossy().as_ref());
        p.check(ok, format!("a picked graphic is used: {wm:?}"));
    }
    {
        let ok = p.shows("Gambar terpasang");
        p.check(ok, "the sheet says the graphic is in".into());
    }
    // back to the text for the save below
    {
        let at = p.at("Teks");
        p.tap(at);
    }

    // Simpan exports a JPEG to the path the host hands out
    let dir = std::env::temp_dir().join(format!("lc-phone-save-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let out = dir.clone();
    crate::phone::set_save_hook(Box::new(move |name: &str| Some(out.join(name).to_string_lossy().into_owned())));
    // the top bar's save button opens the Simpan sheet; Menu ▸ Simpan langsung saves with the
    // choices kept there
    p.tap(pos2(SIZE[0] - 32.0 - 48.0, 34.0));
    p.shot("simpan");
    {
        let ok = p.shows("JPG kecil");
        p.check(ok, "the save button opens the Simpan sheet".into());
    }
    p.tap(menu_at);
    {
        let at = p.at("Simpan langsung");
        p.tap(at);
    }
    let deadline = std::time::Instant::now() + Duration::from_secs(60);
    let written = loop {
        p.h.step();
        let files: Vec<_> =
            std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.path()).filter(|f| f.extension().is_some_and(|x| x == "jpg")).collect();
        if let Some(f) = files.first().filter(|f| std::fs::metadata(f).map(|m| m.len() > 1000).unwrap_or(false)) {
            break Some(f.clone());
        }
        if std::time::Instant::now() > deadline {
            break None;
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    p.check(
        written.as_ref().is_some_and(|f| std::fs::read(f).map(|b| b.starts_with(&[0xFF, 0xD8])).unwrap_or(false)),
        format!("Simpan writes a JPEG ({written:?})"),
    );
    {
        let size = written.as_ref().and_then(|f| std::fs::read(f).ok()).and_then(|b| jpeg_size(&b));
        let ok = size.is_some_and(|(w, h)| w.max(h) <= 1080);
        p.check(ok, format!("1080 px in Opsi simpan limits the saved photo's long edge ({size:?})"));
    }
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_file(&logo);

    // Back returns to the photos
    p.tap(pos2(28.0, 34.0));
    {
        let ok = (p.h.app.ui.view) == (ViewMode::PhotoGrid);
        p.check(ok, "Back returns to the grid".to_string());
    }
    p.shot("kembali");

    // in the gallery, Android's Back once only warns; twice in a row closes the app
    let back =
        || egui::Event::Key { key: egui::Key::BrowserBack, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE };
    let _ = crate::phone::take_quit();
    p.frame(vec![back()]);
    p.settle();
    p.shot("kembali-sekali");
    {
        let ok = !crate::phone::take_quit() && p.shows("Geser sekali lagi untuk keluar");
        p.check(ok, "one Back in the gallery warns and stays".into());
    }
    p.frame(vec![back()]);
    {
        let ok = crate::phone::take_quit();
        p.check(ok, "a second Back closes the app".into());
    }
    assert!(p.failed.is_empty(), "GAGAL:\n{}", p.failed.join("\n"));
}

/// Screenshots for the promo reel (only with `LC_PHONE_SHOTS` set): one photo taken through the tools
/// with edits large enough to see. The values go through `develop.set`, the command the sliders use.
#[test]
fn phone_reel_shots() {
    if std::env::var_os("LC_PHONE_SHOTS").is_none() {
        return;
    }
    let set = |p: &mut Phone, v: serde_json::Value| {
        if let Err(e) = p.h.app.run("develop.set", serde_json::json!({ "values": v })) {
            p.failed.push(format!("develop.set: {e}"));
        }
        p.settle();
    };
    let mut p = Phone::new();
    p.settle();
    p.shot("r-galeri");
    // the lavender field: second row, first column
    let cell = ((SIZE[0] - 6.0) / 3.0).floor();
    p.tap(pos2(cell * 0.5, 60.0 + cell * 1.5 + 3.0));
    p.shot("r-asli");
    {
        let at = p.at("Cahaya");
        p.tap(at);
    }
    set(&mut p, serde_json::json!({ "light.exposure": 0.25, "light.contrast": 22, "light.highlights": -45, "light.shadows": 48 }));
    p.shot("r-cahaya");
    {
        let at = p.at("Warna");
        p.tap(at);
    }
    set(&mut p, serde_json::json!({ "color.vibrance": 38, "color.saturation": 8 }));
    p.shot("r-warna");
    {
        let at = p.at("HSL");
        p.tap(at);
    }
    let row = p.at("Rona warna");
    p.tap(pos2(14.0 + 18.0 + 6.0 * 44.0, row.y - 36.0));
    let sat = p.at("Saturasi");
    p.drag(pos2(SIZE[0] * 0.5, sat.y + 30.0), pos2(SIZE[0] * 0.5 + 70.0, sat.y + 30.0), 8);
    p.shot("r-hsl");
    {
        let at = p.at("Efek");
        p.tap(at);
    }
    set(&mut p, serde_json::json!({ "effects.clarity": 25, "effects.dehaze": 12, "vignette.amount": -28 }));
    p.shot("r-efek");
    let tools_y = p.at("Cahaya").y;
    p.drag(pos2(SIZE[0] - 20.0, tools_y), pos2(20.0, tools_y), 10);
    p.drag(pos2(SIZE[0] - 20.0, tools_y), pos2(20.0, tools_y), 10);
    {
        let at = p.at("Gradasi");
        p.tap(at);
    }
    set(
        &mut p,
        serde_json::json!({ "grading.highlights.hue": 42, "grading.highlights.sat": 28, "grading.shadows.hue": 215, "grading.shadows.sat": 22 }),
    );
    p.shot("r-gradasi");
    {
        let at = p.at("Potong");
        p.tap(at);
    }
    {
        let at = p.at("4:5");
        p.tap(at);
    }
    p.shot("r-potong");
    {
        let at = p.at("Asli");
        p.tap(at);
    }
    {
        let name = if p.shows("Tanda air") { "Tanda air" } else { "Watermark" };
        let at = p.at(name);
        p.tap(at);
    }
    {
        let at = p.at("Tidak dipakai saat Simpan");
        p.tap(at);
    }
    crate::phone::reply(crate::phone::Reply::Text("© Fotoku 2026".into()));
    p.settle();
    p.shot("r-watermark");
    {
        let at = p.at("Dipakai saat Simpan");
        p.tap(at);
    }
    // presets and Otomatis start from the untouched photo
    let _ = p.h.app.run("develop.reset", serde_json::json!({}));
    p.settle();
    p.drag(pos2(20.0, tools_y), pos2(SIZE[0] - 20.0, tools_y), 10);
    p.drag(pos2(20.0, tools_y), pos2(SIZE[0] - 20.0, tools_y), 10);
    {
        let at = p.at("Preset");
        p.tap(at);
    }
    for (name, shot) in [("Warm Film", "r-preset-warm"), ("Teal & Orange", "r-preset-teal"), ("High Contrast B&W", "r-preset-bw")] {
        let at = p.at(name);
        p.tap(at);
        p.shot(shot);
    }
    let _ = p.h.app.run("develop.reset", serde_json::json!({}));
    p.settle();
    {
        let at = p.at("Otomatis");
        p.tap(at);
    }
    p.shot("r-otomatis");
    assert!(p.failed.is_empty(), "GAGAL:\n{}", p.failed.join("\n"));
}

/// Screenshots for the second promo reel, of the tools added in 0.23.0-android.14 (only with
/// `LC_PHONE_SHOTS` and `LC_REEL_V36` set). Demo photos are opened by their place in the grid.
#[test]
fn phone_reel_shots_v36() {
    if std::env::var_os("LC_PHONE_SHOTS").is_none() || std::env::var_os("LC_REEL_V36").is_none() {
        return;
    }
    let mut p = Phone::new();
    p.settle();
    let open = |p: &mut Phone, i: usize| {
        let cell = ((SIZE[0] - 6.0) / 3.0).floor();
        let (row, col) = ((i / 3) as f32, (i % 3) as f32);
        p.tap(pos2(cell * (col + 0.5) + 3.0 * col, 60.0 + cell * (row + 0.5) + 3.0 * row));
        p.settle();
    };
    let back = |p: &mut Phone| {
        p.tap(pos2(28.0, 34.0));
        p.settle();
    };
    let run = |p: &mut Phone, cmd: &str, v: serde_json::Value| {
        if let Err(e) = p.h.app.run(cmd, v) {
            p.failed.push(format!("{cmd}: {e}"));
        }
        p.settle();
    };
    let tools_y = |p: &Phone| p.find("Cahaya").map_or(SIZE[1] - 60.0, |q| q.y);

    // the sea at sunset: the AI picks the sky; its own sliders warm it
    // (the lavender field under the evening sky: second row, first column)
    open(&mut p, 3);
    p.shot("v-laut-asli");
    let y = tools_y(&p);
    p.reach("Masker", y);
    p.shot("v-masker");
    {
        let at = p.at("Langit");
        p.tap(at);
    }
    p.settle();
    p.shot("v-masker-langit");
    if let Some(id) = p.h.app.session.active() {
        let mask = p.h.app.session.develop_of(id).and_then(|d| d.masks.last().map(|m| m.id));
        if let Some(m) = mask {
            run(&mut p, "mask.adjust", serde_json::json!({ "id": m, "values": { "exposure": 0.35, "temp": 35, "saturation": 30, "dehaze": 20 } }));
        }
    }
    p.reach("Cahaya", y);
    p.shot("v-masker-hasil");
    // hold the photo: the original
    let photo_at = pos2(SIZE[0] * 0.5, SIZE[1] * 0.25);
    p.down(photo_at);
    for _ in 0..40 {
        p.frame(vec![]);
    }
    p.shot("v-tahan-asli");
    p.up(photo_at);
    p.settle();
    // the menu: copy, paste to all, virtual copy, save options
    let menu_at = pos2(SIZE[0] - 32.0, 8.0 + 26.0);
    p.tap(menu_at);
    p.shot("v-menu");
    {
        let at = p.at("Simpan…");
        p.tap(at);
    }
    {
        let at = p.in_sheet("2048 px");
        p.tap(at);
    }
    p.shot("v-opsi-simpan");
    back(&mut p);

    // flowers: the AI subject stays sharp, the rest goes soft
    // (the cosmos flower: first row, last column)
    open(&mut p, 2);
    p.shot("v-bunga-asli");
    let y = tools_y(&p);
    p.reach("Buram", y);
    {
        let at = p.at("Nyala");
        p.tap(at);
    }
    // (a drawn flower: the subject model, made for photos, finds only its middle; the round
    // area shows the blur honestly)
    {
        let at = p.at("Bulat");
        p.tap(at);
    }
    run(&mut p, "develop.merge", serde_json::json!({ "settings": { "lens_blur": { "amount": 80, "boost": 40 } }, "label": "Lens Blur" }));
    p.shot("v-blur");
    // the tone curve
    p.reach("Kurva", y);
    run(
        &mut p,
        "develop.set",
        serde_json::json!({ "values": { "curve.highlights": 25, "curve.lights": 10, "curve.darks": -15, "curve.shadows": -25 } }),
    );
    p.shot("v-kurva");
    // spots and red eye
    p.reach("Noda", y);
    p.tap(photo_at);
    p.shot("v-noda");
    p.reach("Mata merah", y);
    p.shot("v-mata-merah");
    // crop: a ratio fills the screen with the box at once
    p.reach("Potong", y);
    {
        let at = p.at("4:5");
        p.tap(at);
    }
    for _ in 0..60 {
        p.frame(vec![]);
    }
    p.shot("v-potong-besar");
    {
        let at = p.at("Luruskan otomatis");
        p.tap(at);
    }
    p.settle();
    p.shot("v-luruskan");
    assert!(p.failed.is_empty(), "GAGAL:\n{}", p.failed.join("\n"));
}

/// Otomatis switched off after a later crop and slider: only what Otomatis changed and nobody
/// touched since goes back (the crop and the moved slider stay).
#[test]
fn otomatis_off_keeps_later_edits() {
    use serde_json::json;
    let before = json!({"light": {"exposure": 0.0, "contrast": 0, "shadows": 0}, "crop": {"left": 0.0, "angle": 0.0}, "color": {"vibrance": 0}});
    let after = json!({"light": {"exposure": 0.6, "contrast": 12, "shadows": 30}, "crop": {"left": 0.0, "angle": 0.0}, "color": {"vibrance": 15}});
    let now = json!({"light": {"exposure": 0.6, "contrast": 40, "shadows": 30}, "crop": {"left": 0.2, "angle": 3.0}, "color": {"vibrance": 15}});
    let back = serde_json::Value::Object(crate::phone::auto_revert_for_test(&before, &after, &now));
    assert_eq!(back, json!({"light": {"exposure": 0.0, "shadows": 0}, "color": {"vibrance": 0}}));
}

/// Where two develop settings differ, as `path: want → got` (test messages).
fn json_diff(want: &lightcraft_develop::DevelopSettings, got: &lightcraft_develop::DevelopSettings) -> String {
    fn walk(path: &str, a: &serde_json::Value, b: &serde_json::Value, out: &mut Vec<String>) {
        match (a, b) {
            (serde_json::Value::Object(x), serde_json::Value::Object(y)) => {
                for k in x.keys().chain(y.keys().filter(|k| !x.contains_key(*k))) {
                    walk(&format!("{path}.{k}"), x.get(k).unwrap_or(&serde_json::Value::Null), y.get(k).unwrap_or(&serde_json::Value::Null), out);
                }
            }
            _ if a != b => out.push(format!("{path}: {a} → {b}")),
            _ => {}
        }
    }
    let mut out = Vec::new();
    walk("", &serde_json::to_value(want).unwrap(), &serde_json::to_value(got).unwrap(), &mut out);
    out.join("; ")
}
