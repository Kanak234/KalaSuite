#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! Lekh Writer — a quiet offline writing app (plain text / Markdown).
//! FLOW: type -> stats update live -> Save (.md/.txt) or Export HTML (export.rs).
//! SAFETY: unsaved work is never dropped silently; New, Open and Close ask first.

mod export;
use eframe::egui;
use kala_core::*;
use std::path::{Path, PathBuf};

fn main() -> eframe::Result<()> {
    let first = std::env::args_os().nth(1).map(PathBuf::from);
    eframe::run_native(
        "Lekh Writer",
        default_native_options("Lekh Writer", 1140.0, 720.0),
        Box::new(move |cc| {
            apply_kala_theme(&cc.egui_ctx);
            let mut app = LekhApp::new();
            if let Some(p) = first {
                app.open(&p);
            }
            Ok(Box::new(app))
        }),
    )
}

/// What the person asked for while there was unsaved text.
#[derive(Clone, Copy, PartialEq)]
enum Pending {
    New,
    Open,
    Close,
}

struct LekhApp {
    path: Option<PathBuf>,
    content: String,
    saved: String, // text as it is on disk; different from `content` = unsaved
    find: String,
    replace: String,
    font_size: f32,
    history: HistoryStack<String>, // for Replace All (typing has egui's own Ctrl+Z)
    pending: Option<Pending>,
    allow_close: bool,
    lang: Lang,
    status: String,
    ai: AiPanel,
}

impl LekhApp {
    fn new() -> Self {
        Self {
            path: None,
            content: String::new(),
            saved: String::new(),
            find: String::new(),
            replace: String::new(),
            font_size: 18.0,
            history: HistoryStack::new(40),
            pending: None,
            allow_close: false,
            lang: Lang::English,
            status: String::new(),
            ai: AiPanel::default(),
        }
    }
    fn unsaved(&self) -> bool {
        self.content != self.saved
    }
    fn name(&self) -> String {
        self.path.as_ref().and_then(|p| p.file_stem()).map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "Untitled".into())
    }
    fn open(&mut self, p: &Path) {
        match std::fs::read(p).map_err(|e| e.to_string()).and_then(|b| {
            String::from_utf8(b).map_err(|_| "it is not a UTF-8 text file".to_string())
        }) {
            Ok(s) => {
                let s = s.trim_start_matches('\u{feff}').replace("\r\n", "\n");
                self.content = s.clone();
                self.saved = s;
                self.path = Some(p.to_path_buf());
                self.history = HistoryStack::new(40);
                self.status = format!("Opened {}", p.display());
            }
            Err(e) => self.status = format!("Could not open the file: {e}"),
        }
    }
    /// Returns true only when the text is really on disk.
    fn save(&mut self, ask_name: bool) -> bool {
        let target = match (&self.path, ask_name) {
            (Some(p), false) => Some(p.clone()),
            _ => pick_save_file("Save", &format!("{}.md", self.name()), "Text", &["md", "txt"]),
        };
        let Some(mut p) = target else { return false };
        if p.extension().is_none() {
            p.set_extension("md");
        }
        match std::fs::write(&p, &self.content) {
            Ok(()) => {
                self.saved = self.content.clone();
                self.status = format!("Saved {}", p.display());
                self.path = Some(p);
                true
            }
            Err(e) => {
                self.status = format!("Could not save: {e}");
                false
            }
        }
    }
    fn run(&mut self, what: Pending, ctx: &egui::Context) {
        match what {
            Pending::New => {
                self.content.clear();
                self.saved.clear();
                self.path = None;
                self.history = HistoryStack::new(40);
            }
            Pending::Open => {
                if let Some(p) = pick_open_file("Open", "Text", &["md", "txt"]) {
                    self.open(&p);
                }
            }
            Pending::Close => {
                self.allow_close = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }
    fn request(&mut self, what: Pending, ctx: &egui::Context) {
        if self.unsaved() {
            self.pending = Some(what);
        } else {
            self.run(what, ctx);
        }
    }
}

/// What an AI may do to the text. Files are never touched: saving stays the person's own step.
impl AgentApp for LekhApp {
    fn agent_spec(&self) -> &'static str {
        "The document is Markdown text.\n{\"do\":\"write\",\"text\":\"...\"} replaces the whole document\n{\"do\":\"append\",\"text\":\"...\"} adds at the end\n{\"do\":\"replace\",\"find\":\"exact old words\",\"with\":\"new words\"}"
    }
    fn agent_state(&self) -> String {
        // Small local models have a small memory, so a very long text is cut and the model is told so.
        let s: String = self.content.chars().take(12000).collect();
        if s.len() < self.content.len() { format!("{s}\n[the document goes on; use append or replace only]") } else { s }
    }
    fn agent_run(&mut self, c: &serde_json::Value) -> Result<(), String> {
        let text = |k| agent::text(c, k).ok_or_else(|| format!("{} needs \"{k}\"", c["do"]));
        match c["do"].as_str() {
            Some("write") => self.content = text("text")?,
            Some("append") => {
                if !self.content.is_empty() && !self.content.ends_with('\n') {
                    self.content.push_str("\n\n");
                }
                self.content.push_str(&text("text")?);
            }
            Some("replace") => {
                let (f, w) = (text("find")?, text("with")?);
                if f.is_empty() || !self.content.contains(&f) {
                    return Err(format!("these words are not in the text: {f}"));
                }
                self.content = self.content.replace(&f, &w);
            }
            _ => return Err(agent::unknown(c)),
        }
        Ok(())
    }
    fn agent_checkpoint(&mut self) {
        self.history.push(self.content.clone());
    }
}

impl eframe::App for LekhApp {
    fn update(&mut self, ctx: &egui::Context, _f: &mut eframe::Frame) {
        let l = self.lang;
        if ctx.input(|i| i.viewport().close_requested()) && !self.allow_close && self.unsaved() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.pending = Some(Pending::Close);
        }
        let mut act = None;
        let (mut save, mut save_as) = (false, false);
        ctx.input_mut(|i| {
            use egui::{Key, Modifiers};
            save_as = i.consume_key(Modifiers::CTRL | Modifiers::SHIFT, Key::S);
            save = i.consume_key(Modifiers::CTRL, Key::S);
            if i.consume_key(Modifiers::CTRL, Key::N) {
                act = Some(Pending::New);
            }
            if i.consume_key(Modifiers::CTRL, Key::O) {
                act = Some(Pending::Open);
            }
        });

        egui::TopBottomPanel::top("top").show(ctx, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                studio_header_badge(ui, "Lekh Writer", tr(l, "Quiet offline writing", "Shaant offline likhai", "शांत ऑफ़लाइन लेखन"), GOLD);
                ui.separator();
                if ui.button(tr(l, "New", "Naya", "नया")).clicked() {
                    act = Some(Pending::New);
                }
                if ui.button(tr(l, "Open", "Kholo", "खोलें")).clicked() {
                    act = Some(Pending::Open);
                }
                save |= ui.button(tr(l, "Save", "Save karo", "सहेजें")).clicked();
                save_as |= ui.button(tr(l, "Save as", "Naye naam se save", "नए नाम से सहेजें")).clicked();
                if ui.button(tr(l, "Export HTML", "HTML banao", "HTML बनाएँ")).clicked() {
                    if let Some(p) = pick_save_file("Export HTML", &format!("{}.html", self.name()), "HTML", &["html"]) {
                        self.status = match std::fs::write(&p, export::to_html(&self.name(), &self.content)) {
                            Ok(()) => format!("Saved {}", p.display()),
                            Err(e) => format!("Could not save: {e}"),
                        };
                    }
                }
                ui.separator();
                self.ai.button(ui);
                lang_selector(ui, &mut self.lang);
            });
            ui.add_space(4.0);
        });
        if save || save_as {
            self.save(save_as);
        }
        if let Some(a) = act {
            self.request(a, ctx);
        }
        egui::TopBottomPanel::bottom("status").show(ctx, |ui| {
            let mark = if self.unsaved() { tr(l, "Not saved", "Save nahi hua", "सहेजा नहीं गया") } else { "" };
            ui.label(egui::RichText::new(format!("{}   {mark}   {}", self.name(), self.status)).color(TEXT_MUTED));
        });

        egui::SidePanel::left("tools").exact_width(235.0).resizable(false).show(ctx, |ui| {
            ui.add_space(8.0);
            ui.heading(tr(l, "Writing", "Likhai", "लेखन"));
            let words = self.content.split_whitespace().count();
            ui.label(format!("{}: {words}", tr(l, "Words", "Shabd", "शब्द")));
            ui.label(format!("{}: {}", tr(l, "Letters", "Akshar", "अक्षर"), self.content.chars().count()));
            ui.label(format!("{}: {}", tr(l, "Minutes to read", "Padhne ke minute", "पढ़ने के मिनट"), words.div_ceil(200)));
            ui.add_space(8.0);
            ui.label(tr(l, "Text size", "Akshar ka size", "अक्षर का आकार"));
            ui.add(egui::Slider::new(&mut self.font_size, 12.0..=36.0));
            ui.separator();
            ui.heading(tr(l, "Find and replace", "Dhoondo aur badlo", "ढूँढें और बदलें"));
            ui.add(egui::TextEdit::singleline(&mut self.find).hint_text(tr(l, "Find", "Dhoondo", "ढूँढें")));
            ui.add(egui::TextEdit::singleline(&mut self.replace).hint_text(tr(l, "Replace with", "Isse badlo", "इससे बदलें")));
            let n = if self.find.is_empty() { 0 } else { self.content.matches(&self.find).count() };
            ui.label(format!("{n} {}", tr(l, "found", "mile", "मिले")));
            if ui.add_enabled(n > 0, egui::Button::new(tr(l, "Replace all", "Sab badlo", "सब बदलें"))).clicked() {
                self.history.push(self.content.clone());
                self.content = self.content.replace(&self.find, &self.replace);
                self.status = format!("Replaced {n}");
            }
            if self.history.can_undo() && ui.button(tr(l, "Undo replace / AI", "Badlav wapas lo", "बदलाव वापस लें")).clicked() {
                if let Some(p) = self.history.undo(self.content.clone()) {
                    self.content = p;
                }
            }
            ui.separator();
            ui.label(egui::RichText::new("# Heading\n## Smaller heading\n- List item\n**bold**  *italic*").monospace().color(TEXT_MUTED));
        });

        let mut ai = std::mem::take(&mut self.ai);
        ai.show(ctx, self);
        self.ai = ai;

        egui::CentralPanel::default().show(ctx, |ui| {
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                ui.add_sized(
                    ui.available_size(),
                    egui::TextEdit::multiline(&mut self.content)
                        .font(egui::FontId::proportional(self.font_size))
                        .margin(egui::Margin::symmetric(28.0, 22.0))
                        .hint_text(tr(l, "Start writing...", "Likhna shuru karo...", "लिखना शुरू करें...")),
                );
            });
        });

        if let Some(what) = self.pending {
            egui::Window::new(tr(l, "Save your work first?", "Pehle save karein?", "पहले सहेजें?"))
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    ui.label(tr(l, "This text has changes that are not saved.", "Is text me badlav save nahi hue hain.", "इस लेख के बदलाव सहेजे नहीं गए हैं।"));
                    ui.horizontal(|ui| {
                        if ui.button(tr(l, "Save", "Save karo", "सहेजें")).clicked() && self.save(false) {
                            self.pending = None;
                            self.run(what, ctx);
                        }
                        if ui.button(tr(l, "Do not save", "Save mat karo", "न सहेजें")).clicked() {
                            self.pending = None;
                            self.run(what, ctx);
                        }
                        if ui.button(tr(l, "Cancel", "Rehne do", "रद्द करें")).clicked() {
                            self.pending = None;
                        }
                    });
                });
        }
    }
}

#[cfg(test)]
mod ai_tests {
    use super::*;
    use kala_core::serde_json::json;
    #[test]
    fn ai_edits_are_one_undo_and_leave_text_unsaved() {
        let mut a = LekhApp::new();
        a.content = "old".into();
        let m = agent::apply(&mut a, &[json!({"do":"write","text":"नमस्ते duniya"}), json!({"do":"append","text":"end"}), json!({"do":"replace","find":"zzz","with":"y"})]);
        assert!(m.starts_with("2 done, 1 skipped"), "{m}");
        assert_eq!(a.content, "नमस्ते duniya\n\nend");
        assert!(a.unsaved());
        assert_eq!(a.history.undo(a.content.clone()).as_deref(), Some("old"));
    }
}
