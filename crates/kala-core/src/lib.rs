use eframe::egui;
pub mod agent;
pub use agent::{AgentApp, AiPanel};
pub use serde_json;

pub const GOLD: egui::Color32 = egui::Color32::from_rgb(244, 196, 101);
pub const SAFFRON: egui::Color32 = egui::Color32::from_rgb(255, 123, 41);
pub const BG_DARK: egui::Color32 = egui::Color32::from_rgb(17, 15, 22);
pub const PANEL_DARK: egui::Color32 = egui::Color32::from_rgb(26, 23, 33);
pub const TEXT_MUTED: egui::Color32 = egui::Color32::from_rgb(178, 168, 156);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lang {
    English,
    Hinglish,
    Hindi,
}

pub fn tr<'a>(lang: Lang, en: &'a str, hg: &'a str, hi: &'a str) -> &'a str {
    match lang {
        Lang::English => en,
        Lang::Hinglish => hg,
        Lang::Hindi => hi,
    }
}

/// Loads Windows Devanagari font (`Nirmala.ttc`) when present so Hindi & Hinglish
/// render cleanly alongside the warm obsidian + saffron-gold studio theme.
pub fn apply_kala_theme(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    // WHY: every system keeps its Devanagari font in a different place, and a Mac or a fresh Linux may have none
    // we can use. So the downloads ship Noto Sans Devanagari, and the Snap sets KALA_FONT to its own copy.
    // FLOW: the first file that opens is added as a fallback font for Hindi letters.
    const NOTO: &str = "NotoSansDevanagari-Regular.ttf";
    let dir = std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.to_path_buf())).unwrap_or_default();
    let places = [
        std::env::var("KALA_FONT").unwrap_or_default().into(),
        std::path::PathBuf::from(r"C:\Windows\Fonts\Nirmala.ttc"),
        dir.join(NOTO),                      // next to the program (Windows, Linux)
        dir.join("../Resources").join(NOTO), // inside a macOS .app
        std::path::Path::new("/usr/share/fonts/truetype/noto").join(NOTO),
    ];
    if let Some(bytes) = places.iter().find_map(|p| std::fs::read(p).ok()) {
        fonts.font_data.insert(
            "nirmala".to_owned(),
            egui::FontData::from_owned(bytes).into(),
        );
        if let Some(fam) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
            fam.push("nirmala".to_owned());
        }
        if let Some(fam) = fonts.families.get_mut(&egui::FontFamily::Monospace) {
            fam.push("nirmala".to_owned());
        }
    }
    ctx.set_fonts(fonts);

    let mut visuals = egui::Visuals::dark();
    visuals.window_fill = BG_DARK;
    visuals.panel_fill = PANEL_DARK;
    visuals.extreme_bg_color = egui::Color32::from_rgb(11, 10, 15);
    visuals.selection.bg_fill = egui::Color32::from_rgb(212, 98, 28);
    visuals.selection.stroke = egui::Stroke::new(1.0, GOLD);
    visuals.widgets.inactive.bg_fill = egui::Color32::from_rgb(38, 34, 48);
    visuals.widgets.hovered.bg_fill = egui::Color32::from_rgb(56, 48, 68);
    visuals.widgets.active.bg_fill = SAFFRON;
    visuals.window_rounding = egui::Rounding::same(6.0);
    ctx.set_visuals(visuals);
}

/// Header: KP orbit logo + app name + short subtitle.
/// WHY: every Kanak Prabhakar app carries the same watermark, so it lives in the
/// shared crate. FLOW: PNG is embedded in the .exe, decoded once, then the
/// texture is kept in egui's memory and reused on every frame.
pub fn studio_header_badge(ui: &mut egui::Ui, name: &str, subtitle: &str, accent: egui::Color32) {
    let id = egui::Id::new("kp_logo_texture");
    let cached: Option<egui::TextureHandle> = ui.ctx().data(|d| d.get_temp(id));
    let tex = cached.or_else(|| {
        let img = image::load_from_memory(include_bytes!("kp.png")).ok()?.to_rgba8();
        let size = [img.width() as usize, img.height() as usize];
        let t = ui.ctx().load_texture(
            "kp_logo",
            egui::ColorImage::from_rgba_unmultiplied(size, &img),
            egui::TextureOptions::LINEAR,
        );
        ui.ctx().data_mut(|d| d.insert_temp(id, t.clone()));
        Some(t)
    });
    ui.horizontal(|ui| {
        if let Some(t) = tex {
            ui.image((t.id(), egui::vec2(26.0, 26.0))).on_hover_text("by Kanak Prabhakar");
        }
        ui.colored_label(accent, egui::RichText::new(name).strong().size(16.0));
        ui.label(egui::RichText::new(subtitle).color(TEXT_MUTED).size(12.0));
    });
}

pub fn lang_selector(ui: &mut egui::Ui, lang: &mut Lang) {
    ui.horizontal(|ui| {
        ui.selectable_value(lang, Lang::English, "EN");
        ui.selectable_value(lang, Lang::Hinglish, "Hinglish");
    });
}

#[derive(Clone, Debug)]
pub struct HistoryStack<T: Clone> {
    undo: Vec<T>,
    redo: Vec<T>,
    max_steps: usize,
}

impl<T: Clone> HistoryStack<T> {
    pub fn new(max_steps: usize) -> Self {
        Self {
            undo: Vec::new(),
            redo: Vec::new(),
            max_steps,
        }
    }

    pub fn push(&mut self, snapshot: T) {
        self.undo.push(snapshot);
        if self.undo.len() > self.max_steps {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    pub fn undo(&mut self, current: T) -> Option<T> {
        let prev = self.undo.pop()?;
        self.redo.push(current);
        Some(prev)
    }

    pub fn redo(&mut self, current: T) -> Option<T> {
        let next = self.redo.pop()?;
        self.undo.push(current);
        Some(next)
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
}

pub fn pick_open_file(title: &str, ext_label: &str, exts: &[&str]) -> Option<std::path::PathBuf> {
    rfd::FileDialog::new()
        .set_title(title)
        .add_filter(ext_label, exts)
        .pick_file()
}

pub fn pick_save_file(title: &str, default_name: &str, ext_label: &str, exts: &[&str]) -> Option<std::path::PathBuf> {
    rfd::FileDialog::new()
        .set_title(title)
        .set_file_name(default_name)
        .add_filter(ext_label, exts)
        .save_file()
}

pub fn default_native_options(title: &str, width: f32, height: f32) -> eframe::NativeOptions {
    eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(title)
            .with_inner_size([width, height])
            .with_min_inner_size([860.0, 560.0]),
        ..Default::default()
    }
}

/// Saves a project as JSON through the Save dialog. None = the person cancelled.
pub fn save_project<T: serde::Serialize>(name: &str, ext: &str, doc: &T) -> Option<String> {
    let path = pick_save_file("Save project", &format!("{name}.{ext}"), "Project", &[ext])?;
    let r = serde_json::to_string(doc).map_err(|e| e.to_string()).and_then(|s| std::fs::write(&path, s).map_err(|e| e.to_string()));
    Some(match r {
        Ok(()) => format!("Saved {}", path.display()),
        Err(e) => format!("Could not save: {e}"),
    })
}

/// Opens a project saved by `save_project`. A wrong or damaged file gives an error, never a crash.
pub fn open_project<T: serde::de::DeserializeOwned>(ext: &str) -> Option<Result<T, String>> {
    let path = pick_open_file("Open project", "Project", &[ext])?;
    Some(std::fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|s| serde_json::from_str(&s).map_err(|_| "This is not a project file of this app.".to_string())))
}

/// Makes text safe inside HTML and SVG.
pub fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// The muted status text at the right end of a top bar.
pub fn status_line(ui: &mut egui::Ui, status: &str) {
    ui.add(egui::Label::new(egui::RichText::new(status).color(TEXT_MUTED).size(11.5)).truncate());
}
