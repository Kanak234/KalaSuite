#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! Patra PDF — join, split, reorder, turn and mark PDF pages, all on this computer.
//! FLOW: opened files (`sources`) never change; `pages` is the list for the new PDF; pdf.rs builds it.
mod pdf;
use eframe::egui;
use kala_core::{agent, serde_json::Value, *};
use pdf::{Marks, Page, Source};
use std::{collections::HashMap, path::Path};

fn main() -> eframe::Result<()> {
    let files: Vec<_> = std::env::args_os().skip(1).collect();
    eframe::run_native("Patra PDF", default_native_options("Patra PDF", 1220.0, 780.0), Box::new(move |cc| {
        apply_kala_theme(&cc.egui_ctx);
        let mut a = App::new();
        for f in &files { a.add(Path::new(f)); }
        Ok(Box::new(a))
    }))
}

#[derive(Clone, PartialEq, Default)]
struct Plan { pages: Vec<Page>, marks: Marks }

struct App { sources: Vec<Source>, plan: Plan, cur: usize, thumbs: HashMap<(usize, usize, i64), Option<egui::TextureHandle>>, big: Option<(Page, Marks, usize, usize, Option<egui::TextureHandle>)>, history: HistoryStack<Plan>, before: Option<Plan>, lang: Lang, status: String, ai: AiPanel }

fn texture(ctx: &egui::Context, p: Option<([usize; 2], Vec<u8>)>) -> Option<egui::TextureHandle> {
    p.map(|(s, d)| ctx.load_texture("page", egui::ColorImage::from_rgba_premultiplied(s, &d), egui::TextureOptions::LINEAR))
}

impl App {
    fn new() -> Self {
        Self { sources: vec![], plan: Plan::default(), cur: 0, thumbs: HashMap::new(), big: None, history: HistoryStack::new(100), before: None, lang: Lang::English, status: String::new(), ai: AiPanel::default() }
    }
    fn keep(&mut self) { self.history.push(self.plan.clone()); }
    fn set(&mut self, p: Plan) { self.plan = p; self.cur = self.cur.min(self.plan.pages.len().saturating_sub(1)); }
    fn add(&mut self, p: &Path) {
        let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        match std::fs::read(p).map_err(|e| format!("Could not open {name}: {e}")).and_then(|b| pdf::open(&name, b)) {
            Ok(s) => {
                self.keep();
                let src = self.sources.len();
                self.plan.pages.extend((0..s.pages.len()).map(|num| Page { src, num, turn: 0 }));
                self.status = format!("Added {name}: {} pages", s.pages.len());
                self.sources.push(s);
            }
            Err(e) => self.status = e,
        }
    }
    fn write(&mut self, pages: &[Page], name: &str) {
        let Some(mut p) = pick_save_file("Save PDF", name, "PDF", &["pdf"]) else { return };
        if p.extension().is_none() { p.set_extension("pdf"); }
        self.status = match pdf::build(&self.sources, pages, &self.plan.marks).and_then(|b| std::fs::write(&p, b).map_err(|e| e.to_string())) { Ok(()) => format!("Saved {} ({} pages)", p.display(), pages.len()), Err(e) => format!("Could not save: {e}") };
    }
}

impl AgentApp for App {
    fn agent_spec(&self) -> &'static str {
        "You arrange the pages of a PDF. Page numbers start at 1 and mean the list shown to you; they do not shift while your commands run.\n{\"do\":\"order\",\"pages\":[3,1,2]} the new PDF has exactly these pages in this order (leave pages out to remove them)\n{\"do\":\"delete\",\"pages\":[2,5]}\n{\"do\":\"rotate\",\"pages\":[1],\"turn\":90} (90, 180 or 270, to the right)\n{\"do\":\"watermark\",\"text\":\"DRAFT\"} (English letters only; empty text removes it)\n{\"do\":\"page_numbers\",\"on\":true}\nUse order at most once and as the last command."
    }
    fn agent_state(&self) -> String {
        // each page gets a share of the space, so a long PDF does not flood a small model
        let room = (9000 / self.plan.pages.len().max(1)).clamp(40, 500);
        self.plan.pages.iter().enumerate().map(|(i, p)| { let t = pdf::words(&self.sources[p.src], p.num, room); format!("page {} ({}): {}", i + 1, self.sources[p.src].name, if t.is_empty() { "[picture or scan, no text]" } else { &t }) }).collect::<Vec<_>>().join("\n")
    }
    fn agent_run(&mut self, c: &Value) -> Result<(), String> {
        let list = || -> Result<Vec<usize>, String> {
            let v: Vec<usize> = c["pages"].as_array().ok_or("this command needs a list of pages")?.iter().filter_map(|n| n.as_u64()).map(|n| n as usize).collect();
            // deleted pages stay in the list as empty places until the end, so the numbers do not shift
            if v.is_empty() || v.iter().any(|n| *n == 0 || *n > self.plan.pages.len()) { return Err(format!("a page number is wrong; there are {} pages", self.plan.pages.len())); }
            Ok(v)
        };
        match c["do"].as_str() {
            Some("order") => self.plan.pages = list()?.iter().map(|n| self.plan.pages[n - 1].clone()).filter(|p| p.src != GONE).collect(),
            Some("delete") => for n in list()? { self.plan.pages[n - 1].src = GONE; },
            Some("rotate") => {
                let t = agent::need(c, "turn")? as i64;
                if ![90, 180, 270].contains(&t) { return Err("turn must be 90, 180 or 270".into()); }
                for n in list()? { let p = &mut self.plan.pages[n - 1]; p.turn = (p.turn + t).rem_euclid(360); }
            }
            Some("watermark") => { let t = agent::text(c, "text").unwrap_or_default(); pdf::check_mark(&t)?; self.plan.marks.watermark = t; }
            Some("page_numbers") => self.plan.marks.numbers = c["on"].as_bool().unwrap_or(true),
            _ => return Err(agent::unknown(c)),
        }
        Ok(())
    }
    fn agent_checkpoint(&mut self) { self.keep(); }
}
/// Marks a page the AI has deleted; `tidy` removes such pages right after the batch.
const GONE: usize = usize::MAX;
impl App {
    fn tidy(&mut self) { self.plan.pages.retain(|p| p.src != GONE); self.cur = self.cur.min(self.plan.pages.len().saturating_sub(1)); }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _f: &mut eframe::Frame) {
        let l = self.lang;
        for f in ctx.input(|i| i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect::<Vec<_>>()) { self.add(&f); }
        let has = !self.plan.pages.is_empty();
        let (mut undo, mut redo, mut del) = (false, false, false);
        if ctx.memory(|m| m.focused().is_none()) {
            ctx.input_mut(|i| {
                use egui::{Key, Modifiers};
                undo = i.consume_key(Modifiers::CTRL, Key::Z);
                redo = i.consume_key(Modifiers::CTRL, Key::Y);
                del = i.key_pressed(Key::Delete);
                if i.key_pressed(Key::ArrowDown) { self.cur = (self.cur + 1).min(self.plan.pages.len().saturating_sub(1)); }
                if i.key_pressed(Key::ArrowUp) { self.cur = self.cur.saturating_sub(1); }
            });
        }
        egui::TopBottomPanel::top("top").show(ctx, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                studio_header_badge(ui, "Patra PDF", tr(l, "Join, split and arrange", "Jodo, todo, sajao", ""), GOLD);
                ui.separator();
                if ui.button(tr(l, "Add PDF", "PDF jodo", "")).clicked() { if let Some(p) = pick_open_file("Add PDF", "PDF", &["pdf"]) { self.add(&p); } }
                if ui.add_enabled(has, egui::Button::new(tr(l, "Save PDF", "PDF save karo", ""))).clicked() { let p = self.plan.pages.clone(); self.write(&p, "patra.pdf"); }
                if ui.add_enabled(has, egui::Button::new(tr(l, "Save this page only", "Sirf ye page save karo", ""))).clicked() { let p = [self.plan.pages[self.cur].clone()]; self.write(&p, &format!("page-{}.pdf", self.cur + 1)); }
                if ui.add_enabled(has, egui::Button::new(tr(l, "Close all", "Sab band karo", ""))).clicked() { self.keep(); self.plan.pages.clear(); self.cur = 0; }
                undo |= ui.add_enabled(self.history.can_undo(), egui::Button::new("Undo")).clicked();
                redo |= ui.add_enabled(self.history.can_redo(), egui::Button::new("Redo")).clicked();
                self.ai.button(ui);
                lang_selector(ui, &mut self.lang);
                status_line(ui, &self.status);
            });
            ui.add_space(4.0);
        });
        if undo { if let Some(p) = self.history.undo(self.plan.clone()) { self.set(p); } }
        if redo { if let Some(p) = self.history.redo(self.plan.clone()) { self.set(p); } }
        let mut ai = std::mem::take(&mut self.ai);
        ai.show(ctx, self);
        self.ai = ai;
        self.tidy();

        egui::SidePanel::left("pages").exact_width(215.0).resizable(false).show(ctx, |ui| {
            ui.add_space(6.0);
            let n = self.plan.pages.len();
            ui.horizontal_wrapped(|ui| {
                if ui.add_enabled(self.cur > 0 && n > 0, egui::Button::new(tr(l, "Up", "Upar", ""))).clicked() { self.keep(); self.plan.pages.swap(self.cur, self.cur - 1); self.cur -= 1; }
                if ui.add_enabled(self.cur + 1 < n, egui::Button::new(tr(l, "Down", "Neeche", ""))).clicked() { self.keep(); self.plan.pages.swap(self.cur, self.cur + 1); self.cur += 1; }
                if ui.add_enabled(n > 0, egui::Button::new(tr(l, "Turn", "Ghumao", ""))).clicked() { self.keep(); let p = &mut self.plan.pages[self.cur]; p.turn = (p.turn + 90) % 360; }
                del |= ui.add_enabled(n > 0, egui::Button::new(tr(l, "Delete", "Hatao", ""))).clicked();
            });
            if del && self.cur < self.plan.pages.len() { self.keep(); self.plan.pages.remove(self.cur); self.tidy(); }
            ui.separator();
            let old = self.plan.clone();
            ui.label("Watermark");
            ui.text_edit_singleline(&mut self.plan.marks.watermark);
            if let Err(e) = pdf::check_mark(&self.plan.marks.watermark) { ui.label(egui::RichText::new(e).color(egui::Color32::from_rgb(255, 120, 110)).size(11.5)); }
            ui.checkbox(&mut self.plan.marks.numbers, tr(l, "Page numbers", "Page number", ""));
            if old != self.plan && self.before.is_none() { self.before = Some(old); }
            if ctx.memory(|m| m.focused().is_none()) { if let Some(b) = self.before.take() { self.history.push(b); } }
            ui.separator();
            let mut drawn = false;
            egui::ScrollArea::vertical().auto_shrink(false).show_rows(ui, 158.0, self.plan.pages.len(), |ui, rows| {
                for i in rows {
                    let p = self.plan.pages[i].clone();
                    let (r, resp) = ui.allocate_exact_size(egui::vec2(190.0, 152.0), egui::Sense::click());
                    let key = (p.src, p.num, p.turn);
                    // one small picture per frame keeps scrolling smooth in long files
                    if !drawn && !self.thumbs.contains_key(&key) {
                        drawn = true;
                        let t = pdf::build(&self.sources, &[p.clone()], &Marks::default()).ok().and_then(|b| pdf::picture(&b, 0, 260.0));
                        self.thumbs.insert(key, texture(ctx, t));
                        ctx.request_repaint();
                    }
                    if i == self.cur { ui.painter().rect_filled(r, 4.0, egui::Color32::from_rgb(70, 44, 30)); }
                    if let Some(Some(t)) = self.thumbs.get(&key) {
                        let s = t.size_vec2();
                        let s = s * (130.0 / s.y).min(170.0 / s.x);
                        ui.painter().image(t.id(), egui::Rect::from_center_size(r.center() - egui::vec2(0.0, 8.0), s), egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
                    }
                    ui.painter().text(r.center_bottom() - egui::vec2(0.0, 3.0), egui::Align2::CENTER_BOTTOM, i + 1, egui::FontId::proportional(12.0), if i == self.cur { GOLD } else { TEXT_MUTED });
                    if resp.clicked() { self.cur = i; ctx.memory_mut(|m| if let Some(f) = m.focused() { m.surrender_focus(f) }); }
                }
            });
        });

        egui::CentralPanel::default().show(ctx, |ui| {
            let Some(p) = self.plan.pages.get(self.cur).cloned() else {
                ui.centered_and_justified(|ui| ui.label(egui::RichText::new(tr(l, "Drop PDF files here, or press Add PDF.\nYour files stay on this computer.", "PDF yahan chhodo, ya PDF jodo dabao.\nAapki file isi computer par rehti hai.", "")).size(20.0).color(TEXT_MUTED)));
                return;
            };
            // The preview is drawn from a finished PDF page, so what is seen here is what gets saved.
            let want = (p.clone(), self.plan.marks.clone(), self.cur, self.plan.pages.len());
            if self.big.as_ref().is_none_or(|b| (&b.0, &b.1, b.2, b.3) != (&want.0, &want.1, want.2, want.3)) {
                let t = pdf::build_part(&self.sources, &[p], &want.1, self.cur + 1, want.3).ok().and_then(|b| pdf::picture(&b, 0, 1300.0));
                self.big = Some((want.0, want.1, want.2, want.3, texture(ctx, t)));
            }
            match self.big.as_ref().and_then(|b| b.4.as_ref()) {
                Some(t) => {
                    let (a, s) = (ui.available_size(), t.size_vec2());
                    let k = (a.x / s.x).min(a.y / s.y);
                    ui.centered_and_justified(|ui| ui.image((t.id(), s * k)));
                }
                None => { ui.centered_and_justified(|ui| ui.label(tr(l, "This page cannot be shown here.", "Ye page yahan nahi dikh sakta.", ""))); }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kala_core::serde_json::json;
    #[test]
    fn ai_numbers_do_not_shift() {
        let mut a = App::new();
        a.sources.push(pdf::open("a.pdf", pdf::tests::sample("P", 5)).unwrap());
        a.plan.pages = (0..5).map(|num| Page { src: 0, num, turn: 0 }).collect();
        assert!(a.agent_state().contains("page 5 (a.pdf): P page 5"));
        let m = agent::apply(&mut a, &[json!({"do":"delete","pages":[2]}), json!({"do":"rotate","pages":[3],"turn":90}), json!({"do":"order","pages":[5,3,2,1]}), json!({"do":"delete","pages":[9]}), json!({"do":"watermark","text":"हिंदी"})]);
        a.tidy();
        assert!(m.starts_with("3 done, 2 skipped"), "{m}");
        assert_eq!(a.plan.pages.iter().map(|p| (p.num, p.turn)).collect::<Vec<_>>(), [(4, 0), (2, 90), (0, 0)]);
    }
}
