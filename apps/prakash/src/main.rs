#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! Prakash Photo — a small offline photo editor.
//! FLOW: open photo -> small preview copy -> sliders -> export at FULL size.
//! WHY two copies: a 24 MP photo is too slow to recalculate on every slider move,
//! so the sliders work on a preview and the full photo is processed only on export.

mod develop;
use develop::{develop, Settings};
use eframe::egui;
use image::{ImageDecoder, ImageReader, RgbaImage};
use kala_core::*;
use std::path::{Path, PathBuf};

const PREVIEW_MAX: u32 = 1400;
/// Crop shapes people need most, named by where they are used.
const CROPS: [((u8, u8), &str); 6] = [((0, 0), "No crop"), ((1, 1), "Square 1:1"), ((4, 5), "Post 4:5"), ((9, 16), "Reel 9:16"), ((16, 9), "YouTube 16:9"), ((3, 2), "Print 3:2")];

fn main() -> eframe::Result<()> {
    // A photo path given on the command line (Explorer's "Open with") opens at once.
    let first = std::env::args_os().nth(1).map(PathBuf::from);
    eframe::run_native(
        "Prakash Photo",
        default_native_options("Prakash Photo", 1220.0, 760.0),
        Box::new(move |cc| {
            apply_kala_theme(&cc.egui_ctx);
            let mut app = PrakashApp::new();
            if let Some(p) = first {
                app.open(&p);
            }
            Ok(Box::new(app))
        }),
    )
}

struct PrakashApp {
    full: Option<RgbaImage>,
    preview: RgbaImage,
    name: String,
    settings: Settings,
    history: HistoryStack<Settings>,
    before: Settings, // value when a slider drag began, so one drag = one Undo
    show_original: bool,
    histogram: [u32; 32],
    tex: Option<egui::TextureHandle>,
    dirty: bool,
    lang: Lang,
    status: String,
    ai: AiPanel,
}

/// Loads a photo and turns it upright (phones store the rotation in EXIF data).
fn load_photo(path: &Path) -> Result<RgbaImage, String> {
    let mut dec = ImageReader::open(path)
        .map_err(|e| e.to_string())?
        .with_guessed_format()
        .map_err(|e| e.to_string())?
        .into_decoder()
        .map_err(|e| e.to_string())?;
    let turn = dec.orientation().unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut img = image::DynamicImage::from_decoder(dec).map_err(|e| e.to_string())?;
    img.apply_orientation(turn);
    Ok(img.to_rgba8())
}

fn make_preview(full: &RgbaImage) -> RgbaImage {
    let big = full.width().max(full.height());
    if big <= PREVIEW_MAX {
        return full.clone();
    }
    let k = PREVIEW_MAX as f32 / big as f32;
    image::imageops::thumbnail(
        full,
        ((full.width() as f32 * k) as u32).max(1),
        ((full.height() as f32 * k) as u32).max(1),
    )
}

/// Saves as JPG or PNG depending on the file name. JPG has no transparency.
fn save_photo(img: RgbaImage, path: &Path) -> Result<(), String> {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
    if ext == "jpg" || ext == "jpeg" {
        let rgb = image::DynamicImage::ImageRgba8(img).to_rgb8();
        let f = std::fs::File::create(path).map_err(|e| e.to_string())?;
        let mut w = std::io::BufWriter::new(f);
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut w, 93)
            .encode_image(&rgb)
            .map_err(|e| e.to_string())
    } else {
        img.save_with_format(path, image::ImageFormat::Png).map_err(|e| e.to_string())
    }
}

impl PrakashApp {
    fn new() -> Self {
        Self {
            full: None,
            preview: RgbaImage::new(1, 1),
            name: String::new(),
            settings: Settings::default(),
            history: HistoryStack::new(60),
            before: Settings::default(),
            show_original: false,
            histogram: [0; 32],
            tex: None,
            dirty: false,
            lang: Lang::English,
            status: String::new(),
            ai: AiPanel::default(),
        }
    }

    fn open(&mut self, path: &Path) {
        match load_photo(path) {
            Ok(img) => {
                self.status = format!("{} x {}", img.width(), img.height());
                self.preview = make_preview(&img);
                self.full = Some(img);
                self.name = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                self.settings = Settings::default();
                self.before = self.settings;
                self.history = HistoryStack::new(60);
                self.dirty = true;
            }
            Err(e) => self.status = format!("Could not open this photo: {e}"),
        }
    }

    fn export(&mut self, ext: &str) {
        let Some(full) = &self.full else { return };
        let name = format!("{}-prakash.{ext}", self.name);
        if let Some(mut p) = pick_save_file("Export photo", &name, ext, &[ext]) {
            if p.extension().is_none() {
                p.set_extension(ext);
            }
            let (img, _) = develop(full, &self.settings);
            self.status = match save_photo(img, &p) {
                Ok(()) => format!("Saved {}", p.display()),
                Err(e) => format!("Could not save: {e}"),
            };
        }
    }

    fn refresh(&mut self, ctx: &egui::Context) {
        if !self.dirty || self.full.is_none() {
            return;
        }
        // "Show original" compares colours only, so the photo must not jump to another shape
        let s = if self.show_original { Settings { turns: self.settings.turns, flip: self.settings.flip, crop: self.settings.crop, ..Default::default() } } else { self.settings };
        let (img, hist) = develop(&self.preview, &s);
        self.histogram = hist;
        let ci = egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], &img);
        match &mut self.tex {
            Some(t) => t.set(ci, egui::TextureOptions::LINEAR),
            None => self.tex = Some(ctx.load_texture("photo", ci, egui::TextureOptions::LINEAR)),
        }
        self.dirty = false;
    }
}

/// The AI moves the same sliders a person does; it never sees the photo itself.
impl AgentApp for PrakashApp {
    fn agent_spec(&self) -> &'static str {
        "{\"do\":\"set\", plus any of \"exposure\" -2..2 (0 = unchanged), \"contrast\" 0.4..1.8 (1 = unchanged), \"warmth\" -1..1 (0 = unchanged, + is golden), \"saturation\" 0..2 (1 = unchanged, 0 = black and white), \"vignette\" 0..1 (0 = none)}\n{\"do\":\"crop\",\"shape\":\"1:1\"} (0:0, 1:1, 4:5, 9:16, 16:9 or 3:2; 0:0 = no crop)\n{\"do\":\"rotate\"} (one quarter turn right)\n{\"do\":\"mirror\"}\n{\"do\":\"reset\"}"
    }
    fn agent_state(&self) -> String {
        let s = &self.settings;
        format!("exposure {:.2}, contrast {:.2}, warmth {:.2}, saturation {:.2}, vignette {:.2}. You cannot see the photo.", s.exposure, s.contrast, s.warmth, s.saturation, s.vignette)
    }
    fn agent_run(&mut self, c: &kala_core::serde_json::Value) -> Result<(), String> {
        match c["do"].as_str() {
            Some("rotate") => self.settings.turns = (self.settings.turns + 1) % 4,
            Some("mirror") => self.settings.flip = !self.settings.flip,
            Some("crop") => {
                let want = c["shape"].as_str().unwrap_or("");
                self.settings.crop = CROPS.iter().map(|c| c.0).find(|c| format!("{}:{}", c.0, c.1) == want).ok_or("\"crop\" needs a shape like 1:1 or 16:9")?;
            }
            Some("reset") => self.settings = Settings::default(),
            Some("set") => {
                let s = &mut self.settings;
                for (k, v, lo, hi) in [("exposure", &mut s.exposure, -2.0, 2.0), ("contrast", &mut s.contrast, 0.4, 1.8), ("warmth", &mut s.warmth, -1.0, 1.0), ("saturation", &mut s.saturation, 0.0, 2.0), ("vignette", &mut s.vignette, 0.0, 1.0)] {
                    if let Some(q) = agent::num(c, k) {
                        *v = q.clamp(lo, hi);
                    }
                }
            }
            _ => return Err(agent::unknown(c)),
        }
        self.before = self.settings;
        self.dirty = true;
        Ok(())
    }
    fn agent_checkpoint(&mut self) {
        self.history.push(self.settings);
    }
}

impl eframe::App for PrakashApp {
    fn update(&mut self, ctx: &egui::Context, _f: &mut eframe::Frame) {
        let l = self.lang;
        // Drag a photo from Explorer onto the window to open it.
        let dropped = ctx.input(|i| i.raw.dropped_files.iter().find_map(|f| f.path.clone()));
        if let Some(p) = dropped {
            self.open(&p);
        }
        let (mut open, mut undo, mut redo) = ctx.input_mut(|i| {
            use egui::{Key, Modifiers};
            (
                i.consume_key(Modifiers::CTRL, Key::O),
                i.consume_key(Modifiers::CTRL, Key::Z),
                i.consume_key(Modifiers::CTRL, Key::Y),
            )
        });
        let has = self.full.is_some();

        egui::TopBottomPanel::top("top").show(ctx, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                studio_header_badge(ui, "Prakash Photo", tr(l, "Photo editor", "Photo editor", "फ़ोटो एडिटर"), GOLD);
                ui.separator();
                open |= ui.button(tr(l, "Open photo", "Photo kholo", "फ़ोटो खोलें")).clicked();
                if ui.add_enabled(has, egui::Button::new(tr(l, "Save JPG", "JPG save karo", "JPG सहेजें"))).clicked() {
                    self.export("jpg");
                }
                if ui.add_enabled(has, egui::Button::new(tr(l, "Save PNG", "PNG save karo", "PNG सहेजें"))).clicked() {
                    self.export("png");
                }
                undo |= ui.add_enabled(self.history.can_undo(), egui::Button::new(tr(l, "Undo", "Undo", "पूर्ववत"))).clicked();
                redo |= ui.add_enabled(self.history.can_redo(), egui::Button::new(tr(l, "Redo", "Redo", "फिर से"))).clicked();
                ui.separator();
                self.ai.button(ui);
                lang_selector(ui, &mut self.lang);
            });
            ui.add_space(4.0);
        });
        egui::TopBottomPanel::bottom("status").show(ctx, |ui| {
            ui.label(egui::RichText::new(&self.status).color(TEXT_MUTED));
        });

        if open {
            if let Some(p) = pick_open_file("Open photo", "Photos", &["jpg", "jpeg", "png", "webp", "bmp", "tif", "tiff"]) {
                self.open(&p);
            }
        }
        if undo {
            if let Some(s) = self.history.undo(self.settings) {
                self.settings = s;
                self.dirty = true;
            }
        }
        if redo {
            if let Some(s) = self.history.redo(self.settings) {
                self.settings = s;
                self.dirty = true;
            }
        }

        egui::SidePanel::right("sliders").exact_width(290.0).resizable(false).show(ctx, |ui| {
            ui.add_space(8.0);
            ui.label(tr(l, "Brightness graph", "Brightness graph", "रोशनी का ग्राफ़"));
            let (r, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 80.0), egui::Sense::hover());
            ui.painter().rect_filled(r, 4.0, egui::Color32::from_rgb(14, 12, 18));
            if has {
                let max = *self.histogram.iter().max().unwrap_or(&1) as f32;
                let bw = r.width() / 32.0;
                for (i, c) in self.histogram.iter().enumerate() {
                    let h = *c as f32 / max.max(1.0) * (r.height() - 6.0);
                    let x = r.min.x + i as f32 * bw;
                    ui.painter().rect_filled(
                        egui::Rect::from_min_max(egui::pos2(x, r.max.y - h), egui::pos2(x + bw - 1.0, r.max.y)),
                        1.0,
                        GOLD,
                    );
                }
            }
            ui.add_space(12.0);
            ui.add_enabled_ui(has, |ui| {
                let old = self.settings;
                ui.horizontal(|ui| {
                    if ui.button(tr(l, "Rotate", "Ghumao", "")).clicked() {
                        self.settings.turns = (self.settings.turns + 1) % 4;
                    }
                    if ui.button(tr(l, "Mirror", "Ulta karo", "")).clicked() {
                        self.settings.flip = !self.settings.flip;
                    }
                    egui::ComboBox::from_id_salt("crop").selected_text(CROPS.iter().find(|c| c.0 == self.settings.crop).map(|c| c.1).unwrap_or("Crop")).show_ui(ui, |ui| {
                        for (c, name) in CROPS {
                            ui.selectable_value(&mut self.settings.crop, c, name);
                        }
                    });
                });
                if old != self.settings {
                    self.history.push(old);
                    self.before = self.settings;
                    self.dirty = true;
                }
                ui.add_space(6.0);
                ui.spacing_mut().slider_width = 190.0;
                let s = &mut self.settings;
                let rows: [(&str, &mut f32, std::ops::RangeInclusive<f32>); 5] = [
                    (tr(l, "Exposure", "Roshni", "रोशनी"), &mut s.exposure, -2.0..=2.0),
                    (tr(l, "Contrast", "Contrast", "कंट्रास्ट"), &mut s.contrast, 0.4..=1.8),
                    (tr(l, "Warmth", "Garmahat", "गर्माहट"), &mut s.warmth, -1.0..=1.0),
                    (tr(l, "Saturation", "Rang", "रंग"), &mut s.saturation, 0.0..=2.0),
                    (tr(l, "Vignette", "Vignette", "किनारे गहरे"), &mut s.vignette, 0.0..=1.0),
                ];
                let mut done = false;
                for (name, val, range) in rows {
                    ui.label(name);
                    let resp = ui.add(egui::Slider::new(val, range));
                    self.dirty |= resp.changed();
                    done |= resp.drag_stopped() || resp.lost_focus() || (resp.changed() && !resp.dragged());
                    ui.add_space(4.0);
                }
                // One finished drag = one Undo step.
                if done && self.before != self.settings {
                    self.history.push(self.before);
                }
                if ui.button(tr(l, "Reset all", "Sab reset karo", "सब रीसेट करें")).clicked() && self.settings != Settings::default() {
                    self.history.push(self.settings);
                    self.settings = Settings::default();
                    self.dirty = true;
                }
                if ui.checkbox(&mut self.show_original, tr(l, "Show original", "Original dikhao", "मूल फ़ोटो दिखाएँ")).changed() {
                    self.dirty = true;
                }
            });
            if !ui.ctx().is_using_pointer() {
                self.before = self.settings;
            }
        });

        let mut ai = std::mem::take(&mut self.ai);
        ai.show(ctx, self);
        self.ai = ai;
        self.refresh(ctx);
        egui::CentralPanel::default().show(ctx, |ui| match (&self.tex, has) {
            (Some(t), true) => {
                let a = ui.available_size();
                let s = t.size_vec2();
                let k = (a.x / s.x).min(a.y / s.y);
                ui.centered_and_justified(|ui| ui.image((t.id(), s * k)));
            }
            _ => {
                ui.centered_and_justified(|ui| {
                    ui.label(
                        egui::RichText::new(tr(
                            l,
                            "Drop a photo here, or press Open photo.\nYour photos stay on this computer.",
                            "Photo yahan chhodo, ya Photo kholo dabao.\nAapki photo isi computer par rehti hai.",
                            "फ़ोटो यहाँ छोड़ें, या फ़ोटो खोलें दबाएँ।\nआपकी फ़ोटो इसी कंप्यूटर पर रहती है।",
                        ))
                        .size(20.0)
                        .color(TEXT_MUTED),
                    );
                });
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kala_core::serde_json::json;
    #[test]
    fn ai_values_stay_in_range_and_undo_works() {
        let mut a = PrakashApp::new();
        let m = agent::apply(&mut a, &[json!({"do":"set","exposure":99,"warmth":"0.5"}), json!({"do":"crop","shape":"9:16"}), json!({"do":"crop","shape":"7:3"})]);
        assert!(m.starts_with("2 done, 1 skipped"), "{m}");
        assert_eq!((a.settings.exposure, a.settings.warmth, a.settings.crop), (2.0, 0.5, (9, 16)));
        assert_eq!(a.history.undo(a.settings), Some(Settings::default()));
    }
}
