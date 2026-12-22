#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! Prastuti Slides — write slides, show them full screen, share them as one HTML file.
//! FLOW: `slides` is the deck. The editor, the full-screen show and the HTML export draw the same data.
use eframe::egui;
use kala_core::{agent, serde_json::Value, *};
use serde::{Deserialize, Serialize};
use std::fmt::Write as _;

fn main() -> eframe::Result<()> {
    eframe::run_native("Prastuti Slides", default_native_options("Prastuti Slides", 1220.0, 760.0), Box::new(|cc| {
        apply_kala_theme(&cc.egui_ctx);
        Ok(Box::new(App::new()))
    }))
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Debug)]
struct Slide { heading: String, points: String, accent: [u8; 4], bg: [u8; 4] }

fn slide(h: &str, p: &str) -> Slide { Slide { heading: h.into(), points: p.into(), accent: [255, 150, 60, 255], bg: [24, 22, 40, 255] } }
/// White or near-black text, whichever is easier to read on the slide's background.
fn ink(bg: [u8; 4]) -> [u8; 3] { if bg[0] as f32 * 0.3 + bg[1] as f32 * 0.59 + bg[2] as f32 * 0.11 > 140.0 { [28, 26, 34] } else { [248, 244, 236] } }

/// One file that works in any browser: arrow keys or a click move on, printing gives one page per slide.
fn to_html(slides: &[Slide]) -> String {
    let mut b = String::new();
    for s in slides {
        let t = ink(s.bg);
        let li: String = s.points.lines().filter(|l| !l.trim().is_empty()).map(|l| format!("<li>{}</li>", esc(l.trim().trim_start_matches(['•', '-']).trim()))).collect();
        let _ = writeln!(b, "<section style=\"background:rgb({},{},{});color:rgb({},{},{})\"><h1 style=\"color:rgb({},{},{})\">{}</h1><ul>{li}</ul></section>", s.bg[0], s.bg[1], s.bg[2], t[0], t[1], t[2], s.accent[0], s.accent[1], s.accent[2], esc(&s.heading));
    }
    format!("<!DOCTYPE html>\n<html><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width\"><title>{}</title><style>body{{margin:0;font-family:'Segoe UI','Nirmala UI',sans-serif}}section{{box-sizing:border-box;min-height:100vh;padding:9vh 9vw;display:none}}section.on{{display:block}}h1{{font-size:7vh;margin:0 0 5vh}}li{{font-size:4vh;line-height:1.6}}@media print{{section{{display:block;page-break-after:always;print-color-adjust:exact}}}}</style></head><body>\n{b}<script>const s=[...document.querySelectorAll('section')];let i=0;const go=d=>{{s[i].classList.remove('on');i=Math.max(0,Math.min(s.length-1,i+d));s[i].classList.add('on')}};if(s.length)go(0);onkeydown=e=>{{if(['ArrowRight',' ','PageDown'].includes(e.key))go(1);if(['ArrowLeft','PageUp'].includes(e.key))go(-1)}};onclick=()=>go(1)</script></body></html>\n", esc(slides.first().map(|s| s.heading.as_str()).unwrap_or("Slides")))
}

struct App { slides: Vec<Slide>, cur: usize, show: bool, history: HistoryStack<Vec<Slide>>, before: Option<Vec<Slide>>, lang: Lang, status: String, ai: AiPanel }

impl App {
    fn new() -> Self {
        Self { slides: vec![slide("Save water, save our future", "One tap that drips can waste many buckets\nRainwater can be stored on every roof\nSmall habits make a big change"), slide("What we can do today", "Repair leaking taps\nReuse kitchen water for plants\nTell one more person")], cur: 0, show: false, history: HistoryStack::new(60), before: None, lang: Lang::English, status: String::new(), ai: AiPanel::default() }
    }
    fn keep(&mut self) { self.history.push(self.slides.clone()); }
    fn step(&mut self, d: isize) { self.cur = self.cur.saturating_add_signed(d).min(self.slides.len().saturating_sub(1)); }
    fn set_show(&mut self, on: bool, ctx: &egui::Context) { self.show = on; ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(on)); }
}

/// Draws a slide into any box. All sizes follow the box height, so the small and the big view look the same.
fn paint(ui: &egui::Ui, r: egui::Rect, s: &Slide) {
    let p = ui.painter_at(r);
    let c = |a: [u8; 4]| egui::Color32::from_rgb(a[0], a[1], a[2]);
    p.rect_filled(r, 0.0, c(s.bg));
    let (u, t) = (r.height() / 100.0, ink(s.bg));
    p.rect_filled(egui::Rect::from_min_size(r.min, egui::vec2(u * 1.4, r.height())), 0.0, c(s.accent));
    let w = r.width() - u * 20.0;
    let h = p.layout(s.heading.clone(), egui::FontId::proportional(u * 8.0), c(s.accent), w);
    let mut y = r.min.y + u * 10.0;
    let hh = h.size().y;
    p.galley(egui::pos2(r.min.x + u * 9.0, y), h, egui::Color32::WHITE);
    y += hh + u * 6.0;
    let lines: Vec<_> = s.points.lines().map(|l| l.trim().trim_start_matches(['•', '-']).trim()).filter(|l| !l.is_empty()).collect();
    // text gets smaller when there is a lot, instead of running off the slide
    let mut size = u * 5.0;
    let fit = |size: f32| lines.iter().map(|l| p.layout(l.to_string(), egui::FontId::proportional(size), egui::Color32::WHITE, w - u * 5.0).size().y + size * 0.55).sum::<f32>();
    while size > u * 1.8 && y + fit(size) > r.max.y - u * 5.0 { size *= 0.92; }
    for l in lines {
        let g = p.layout(l.to_string(), egui::FontId::proportional(size), egui::Color32::from_rgb(t[0], t[1], t[2]), w - u * 5.0);
        p.circle_filled(egui::pos2(r.min.x + u * 10.0, y + size * 0.62), size * 0.14, c(s.accent));
        let gh = g.size().y;
        p.galley(egui::pos2(r.min.x + u * 14.0, y), g, egui::Color32::WHITE);
        y += gh + size * 0.55;
    }
}

impl AgentApp for App {
    fn agent_spec(&self) -> &'static str {
        "{\"do\":\"add_slide\",\"heading\":\"...\",\"points\":[\"point 1\",\"point 2\"],\"accent\":\"#rrggbb\",\"background\":\"#rrggbb\"} (3 to 5 short points)\n{\"do\":\"edit_slide\",\"index\":0, plus any of heading,points,accent,background}\n{\"do\":\"delete_slide\",\"index\":0}\n{\"do\":\"clear\"} removes all slides"
    }
    fn agent_state(&self) -> String { self.slides.iter().enumerate().map(|(i, s)| format!("slide {i}: {}\n{}", s.heading, s.points)).collect::<Vec<_>>().join("\n") }
    fn agent_run(&mut self, c: &Value) -> Result<(), String> {
        let set = |s: &mut Slide| {
            if let Some(v) = agent::text(c, "heading") { s.heading = v; }
            if let Some(v) = agent::text(c, "points") { s.points = v; }
            if let Some(v) = agent::color(c, "accent") { s.accent = v; }
            if let Some(v) = agent::color(c, "background") { s.bg = v; }
        };
        let i = agent::num(c, "index").unwrap_or(-1.0);
        let there = i >= 0.0 && (i as usize) < self.slides.len();
        match c["do"].as_str() {
            Some("add_slide") => { let mut s = slide("", ""); set(&mut s); self.slides.push(s); }
            Some("edit_slide") if there => set(&mut self.slides[i as usize]),
            Some("delete_slide") if there => { self.slides.remove(i as usize); }
            Some("edit_slide" | "delete_slide") => return Err("there is no slide with that index".into()),
            Some("clear") => self.slides.clear(),
            _ => return Err(agent::unknown(c)),
        }
        self.step(0);
        Ok(())
    }
    fn agent_checkpoint(&mut self) { self.keep(); }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _f: &mut eframe::Frame) {
        use egui::Key;
        let l = self.lang;
        if ctx.input(|i| i.key_pressed(Key::F5)) && !self.slides.is_empty() { self.set_show(true, ctx); }
        if self.show {
            let (next, back, stop) = ctx.input(|i| (i.key_pressed(Key::ArrowRight) || i.key_pressed(Key::Space) || i.key_pressed(Key::PageDown) || i.pointer.primary_clicked(), i.key_pressed(Key::ArrowLeft) || i.key_pressed(Key::PageUp), i.key_pressed(Key::Escape)));
            if next { self.step(1); }
            if back { self.step(-1); }
            if stop || self.slides.is_empty() { self.set_show(false, ctx); }
            egui::CentralPanel::default().frame(egui::Frame::none().fill(egui::Color32::BLACK)).show(ctx, |ui| {
                if let Some(s) = self.slides.get(self.cur) {
                    let a = ui.max_rect();
                    let k = (a.width() / 16.0).min(a.height() / 9.0);
                    let r = egui::Rect::from_center_size(a.center(), egui::vec2(16.0, 9.0) * k);
                    paint(ui, r, s);
                    ui.painter().text(r.max - egui::vec2(16.0, 12.0), egui::Align2::RIGHT_BOTTOM, format!("{} / {}", self.cur + 1, self.slides.len()), egui::FontId::proportional(15.0), TEXT_MUTED);
                }
            });
            return;
        }
        let typing = ctx.memory(|m| m.focused().is_some());
        let (mut undo, mut redo) = ctx.input_mut(|i| (!typing && i.consume_key(egui::Modifiers::CTRL, Key::Z), !typing && i.consume_key(egui::Modifiers::CTRL, Key::Y)));
        egui::TopBottomPanel::top("top").show(ctx, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                studio_header_badge(ui, "Prastuti Slides", tr(l, "Offline slides", "Offline slides", ""), GOLD);
                ui.separator();
                if ui.button(tr(l, "New", "Naya", "")).clicked() { self.keep(); self.slides = vec![slide("Heading", "First point")]; self.cur = 0; }
                if ui.button(tr(l, "Open", "Kholo", "")).clicked() { match open_project("prastuti") { Some(Ok(d)) => { self.keep(); self.slides = d; self.step(0); } Some(Err(e)) => self.status = e, None => {} } }
                if ui.button(tr(l, "Save", "Save karo", "")).clicked() { if let Some(s) = save_project("slides", "prastuti", &self.slides) { self.status = s; } }
                if ui.button("Export HTML").clicked() {
                    if let Some(p) = pick_save_file("Export HTML", "slides.html", "HTML", &["html"]) { self.status = match std::fs::write(&p, to_html(&self.slides)) { Ok(()) => format!("Saved {}", p.display()), Err(e) => format!("Could not save: {e}") }; }
                }
                if ui.add_enabled(!self.slides.is_empty(), egui::Button::new(egui::RichText::new(tr(l, "Start show (F5)", "Show chalao (F5)", "")).color(SAFFRON))).clicked() { self.set_show(true, ctx); }
                undo |= ui.add_enabled(self.history.can_undo(), egui::Button::new("Undo")).clicked();
                redo |= ui.add_enabled(self.history.can_redo(), egui::Button::new("Redo")).clicked();
                self.ai.button(ui);
                lang_selector(ui, &mut self.lang);
                status_line(ui, &self.status);
            });
            ui.add_space(4.0);
        });
        if undo { if let Some(d) = self.history.undo(self.slides.clone()) { self.slides = d; self.step(0); } }
        if redo { if let Some(d) = self.history.redo(self.slides.clone()) { self.slides = d; self.step(0); } }
        let mut ai = std::mem::take(&mut self.ai);
        ai.show(ctx, self);
        self.ai = ai;

        egui::SidePanel::left("list").exact_width(190.0).resizable(false).show(ctx, |ui| {
            ui.add_space(6.0);
            egui::ScrollArea::vertical().max_height(ui.available_height() - 70.0).show(ui, |ui| {
                for i in 0..self.slides.len() {
                    let (r, resp) = ui.allocate_exact_size(egui::vec2(168.0, 94.5), egui::Sense::click());
                    paint(ui, r, &self.slides[i]);
                    if i == self.cur { ui.painter().rect_stroke(r, 0.0, egui::Stroke::new(2.5, GOLD)); }
                    if resp.clicked() { self.cur = i; }
                    ui.add_space(6.0);
                }
            });
            ui.horizontal(|ui| {
                if ui.button("+ Slide").clicked() { self.keep(); let mut s = slide("Heading", "First point"); if let Some(o) = self.slides.get(self.cur) { s.accent = o.accent; s.bg = o.bg; } let at = (self.cur + 1).min(self.slides.len()); self.slides.insert(at, s); self.cur = at; }
                if ui.add_enabled(self.slides.len() > 1, egui::Button::new(tr(l, "Delete", "Hatao", ""))).clicked() { self.keep(); self.slides.remove(self.cur); self.step(0); }
            });
            ui.horizontal(|ui| {
                if ui.add_enabled(self.cur > 0, egui::Button::new(tr(l, "Move up", "Upar", ""))).clicked() { self.keep(); self.slides.swap(self.cur, self.cur - 1); self.cur -= 1; }
                if ui.add_enabled(self.cur + 1 < self.slides.len(), egui::Button::new(tr(l, "Move down", "Neeche", ""))).clicked() { self.keep(); self.slides.swap(self.cur, self.cur + 1); self.cur += 1; }
            });
        });
        let old = self.slides.clone();
        egui::TopBottomPanel::bottom("edit").exact_height(190.0).show(ctx, |ui| {
            ui.add_space(6.0);
            if let Some(s) = self.slides.get_mut(self.cur) {
                ui.horizontal(|ui| {
                    ui.label(tr(l, "Heading", "Heading", ""));
                    ui.add(egui::TextEdit::singleline(&mut s.heading).desired_width(380.0));
                    ui.label(tr(l, "Colour", "Rang", ""));
                    ui.color_edit_button_srgba_unmultiplied(&mut s.accent);
                    ui.label(tr(l, "Background", "Background", ""));
                    ui.color_edit_button_srgba_unmultiplied(&mut s.bg);
                });
                ui.label(tr(l, "Points, one per line", "Har line me ek point", ""));
                ui.add(egui::TextEdit::multiline(&mut s.points).desired_rows(5).desired_width(f32::INFINITY));
            }
        });
        if old != self.slides && self.before.is_none() { self.before = Some(old); }
        if self.before.is_some() && !typing && !ctx.input(|i| i.pointer.any_down()) { if let Some(b) = self.before.take() { self.history.push(b); } }
        egui::CentralPanel::default().show(ctx, |ui| {
            if let Some(s) = self.slides.get(self.cur) {
                let a = ui.max_rect();
                let k = (a.width() / 16.0).min(a.height() / 9.0);
                paint(ui, egui::Rect::from_center_size(a.center(), egui::vec2(16.0, 9.0) * k), s);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kala_core::serde_json::json;
    #[test]
    fn ai_builds_a_deck_and_html_is_safe() {
        let mut a = App::new();
        a.cur = 1;
        let m = agent::apply(&mut a, &[json!({"do":"clear"}), json!({"do":"add_slide","heading":"जल <b>","points":["a","- b"]}), json!({"do":"edit_slide","index":4})]);
        assert!(m.starts_with("2 done, 1 skipped") && a.cur == 0, "{m}");
        let h = to_html(&a.slides);
        assert!(h.contains("जल &lt;b&gt;") && h.contains("<li>a</li><li>b</li>") && h.contains("utf-8"));
        assert_eq!(ink([255, 255, 255, 255]), [28, 26, 34]);
    }
}
