#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! Roop Layout — one-page A4 posters, notices and newsletters, exported as a print-ready HTML page.
//! UNITS: millimetres on an A4 page (210 x 297), so the screen and the printed page match.
use eframe::egui;
use kala_core::{agent, serde_json::Value, *};
use serde::{Deserialize, Serialize};
use std::fmt::Write as _;

fn main() -> eframe::Result<()> {
    eframe::run_native("Roop Layout", default_native_options("Roop Layout", 1220.0, 800.0), Box::new(|cc| {
        apply_kala_theme(&cc.egui_ctx);
        Ok(Box::new(App::new()))
    }))
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Debug)]
struct Frame { title: String, body: String, x: f32, y: f32, w: f32, h: f32, size: f32, center: bool, ink: [u8; 4], paper: [u8; 4], border: bool }
fn frame(t: &str, b: &str, r: [f32; 4], size: f32) -> Frame { Frame { title: t.into(), body: b.into(), x: r[0], y: r[1], w: r[2], h: r[3], size, center: false, ink: [30, 26, 36, 255], paper: [255, 255, 255, 0], border: false } }
fn css(c: [u8; 4]) -> String { format!("rgba({},{},{},{:.2})", c[0], c[1], c[2], c[3] as f32 / 255.0) }

/// Body text size in points; the title is 1.6 times as big. 1 pt = 0.3528 mm.
fn to_html(f: &[Frame]) -> String {
    let mut b = String::new();
    for f in f {
        let _ = writeln!(b, "<div style=\"left:{}mm;top:{}mm;width:{}mm;height:{}mm;color:{};background:{};font-size:{}pt;text-align:{};{}\">{}<p>{}</p></div>", f.x, f.y, f.w, f.h, css(f.ink), css(f.paper), f.size, if f.center { "center" } else { "left" }, if f.border { "border:0.4mm solid" } else { "" }, if f.title.is_empty() { String::new() } else { format!("<h2>{}</h2>", esc(&f.title)) }, esc(&f.body));
    }
    format!("<!DOCTYPE html>\n<html><head><meta charset=\"utf-8\"><title>Page</title><style>@page{{size:A4;margin:0}}*{{box-sizing:border-box;print-color-adjust:exact}}body{{margin:0;background:#ccc}}main{{position:relative;width:210mm;height:297mm;margin:auto;background:#fff;overflow:hidden;font-family:'Segoe UI','Nirmala UI',sans-serif}}main div{{position:absolute;padding:3mm;overflow:hidden}}h2{{font-size:1.6em;line-height:1.2;margin:0 0 .4em}}p{{margin:0;line-height:1.4;white-space:pre-wrap}}</style></head><body><main>\n{b}</main></body></html>\n")
}

struct App { frames: Vec<Frame>, sel: Option<usize>, history: HistoryStack<Vec<Frame>>, before: Option<Vec<Frame>>, lang: Lang, status: String, ai: AiPanel }

impl App {
    fn new() -> Self {
        let mut head = frame("SCHOOL SCIENCE FAIR", "Everyone is welcome", [0.0, 0.0, 210.0, 52.0], 20.0);
        (head.center, head.ink, head.paper) = (true, [255, 255, 255, 255], [32, 74, 120, 255]);
        let mut side = frame("When and where", "Saturday, 10 am\nMain hall, first floor", [142.0, 64.0, 56.0, 60.0], 12.0);
        (side.paper, side.border) = ([255, 236, 200, 255], true);
        Self { frames: vec![head, frame("See 30 working models", "Students of Class 6 to 12 show their own models: solar cookers, water filters, simple robots and more. Ask them how each one works.", [12.0, 64.0, 122.0, 60.0], 14.0), side], sel: None, history: HistoryStack::new(60), before: None, lang: Lang::English, status: String::new(), ai: AiPanel::default() }
    }
    fn keep(&mut self) { self.history.push(self.frames.clone()); }
}

/// Lays the text out inside a frame; `k` = screen pixels per millimetre. Returns the height it needs.
fn text_in(p: &egui::Painter, f: &Frame, r: egui::Rect, k: f32, draw: bool) -> f32 {
    let (pad, px, ink) = (3.0 * k, f.size * 0.3528 * k, egui::Color32::from_rgba_unmultiplied(f.ink[0], f.ink[1], f.ink[2], f.ink[3]));
    let mut y = pad;
    for (t, s, gap) in [(&f.title, px * 1.6, px * 0.6), (&f.body, px, 0.0)] {
        if t.is_empty() { continue; }
        let mut job = egui::text::LayoutJob::simple(t.clone(), egui::FontId::proportional(s.clamp(1.0, 300.0)), ink, (r.width() - 2.0 * pad).max(1.0));
        if f.center { job.halign = egui::Align::Center; }
        let g = p.layout_job(job);
        let h = g.size().y;
        if draw { p.galley(egui::pos2(if f.center { r.center().x } else { r.min.x + pad }, r.min.y + y), g, ink); }
        y += h + gap;
    }
    y + pad
}

impl AgentApp for App {
    fn agent_spec(&self) -> &'static str {
        "The page is A4: 210 wide, 297 high, in millimetres, (0,0) is top left. Do not let frames overlap.\n{\"do\":\"add_frame\",\"title\":\"...\",\"body\":\"...\",\"x\":12,\"y\":60,\"w\":90,\"h\":60,\"size\":12,\"center\":false,\"border\":false,\"ink\":\"#rrggbb\",\"paper\":\"#rrggbb\"} (size = letter size in points; paper = background)\n{\"do\":\"edit_frame\",\"index\":0, plus any of those}\n{\"do\":\"delete_frame\",\"index\":0}\n{\"do\":\"clear\"}"
    }
    fn agent_state(&self) -> String { self.frames.iter().enumerate().map(|(i, f)| format!("{i}: x={:.0} y={:.0} w={:.0} h={:.0} size={:.0} title={:?} body={:?}", f.x, f.y, f.w, f.h, f.size, f.title, f.body)).collect::<Vec<_>>().join("\n") }
    fn agent_run(&mut self, c: &Value) -> Result<(), String> {
        let set = |f: &mut Frame| {
            if let Some(v) = agent::text(c, "title") { f.title = v; }
            if let Some(v) = agent::text(c, "body") { f.body = v; }
            for (k, v, lo, hi) in [("x", &mut f.x, 0.0, 200.0), ("y", &mut f.y, 0.0, 287.0), ("w", &mut f.w, 10.0, 210.0), ("h", &mut f.h, 10.0, 297.0), ("size", &mut f.size, 6.0, 120.0)] { if let Some(q) = agent::num(c, k) { *v = q.clamp(lo, hi); } }
            f.w = f.w.min(210.0 - f.x);
            f.h = f.h.min(297.0 - f.y);
            if let Some(v) = agent::color(c, "ink") { f.ink = v; }
            if let Some(v) = agent::color(c, "paper") { f.paper = v; }
            if let Some(v) = c["center"].as_bool() { f.center = v; }
            if let Some(v) = c["border"].as_bool() { f.border = v; }
        };
        let i = agent::num(c, "index").unwrap_or(-1.0);
        let there = i >= 0.0 && (i as usize) < self.frames.len();
        match c["do"].as_str() {
            Some("add_frame") => { let mut f = frame("", "", [12.0, 60.0, 90.0, 60.0], 12.0); set(&mut f); self.frames.push(f); }
            Some("edit_frame") if there => set(&mut self.frames[i as usize]),
            Some("delete_frame") if there => { self.frames.remove(i as usize); }
            Some("edit_frame" | "delete_frame") => return Err("there is no frame with that index".into()),
            Some("clear") => self.frames.clear(),
            _ => return Err(agent::unknown(c)),
        }
        self.sel = None;
        Ok(())
    }
    fn agent_checkpoint(&mut self) { self.keep(); }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _f: &mut eframe::Frame) {
        let l = self.lang;
        let typing = ctx.memory(|m| m.focused().is_some());
        let (mut undo, mut redo, mut del) = ctx.input_mut(|i| (!typing && i.consume_key(egui::Modifiers::CTRL, egui::Key::Z), !typing && i.consume_key(egui::Modifiers::CTRL, egui::Key::Y), !typing && i.key_pressed(egui::Key::Delete)));
        egui::TopBottomPanel::top("top").show(ctx, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                studio_header_badge(ui, "Roop Layout", tr(l, "A4 posters and notices", "A4 poster aur notice", ""), GOLD);
                ui.separator();
                if ui.button(tr(l, "New", "Naya", "")).clicked() { self.keep(); self.frames.clear(); self.sel = None; }
                if ui.button(tr(l, "Open", "Kholo", "")).clicked() { match open_project("roop") { Some(Ok(d)) => { self.keep(); self.frames = d; self.sel = None; } Some(Err(e)) => self.status = e, None => {} } }
                if ui.button(tr(l, "Save", "Save karo", "")).clicked() { if let Some(s) = save_project("page", "roop", &self.frames) { self.status = s; } }
                if ui.button("Export HTML").on_hover_text("Open it in a browser and print, or save as PDF from there").clicked() {
                    if let Some(p) = pick_save_file("Export HTML", "page.html", "HTML", &["html"]) { self.status = match std::fs::write(&p, to_html(&self.frames)) { Ok(()) => format!("Saved {}", p.display()), Err(e) => format!("Could not save: {e}") }; }
                }
                undo |= ui.add_enabled(self.history.can_undo(), egui::Button::new("Undo")).clicked();
                redo |= ui.add_enabled(self.history.can_redo(), egui::Button::new("Redo")).clicked();
                self.ai.button(ui);
                lang_selector(ui, &mut self.lang);
                status_line(ui, &self.status);
            });
            ui.add_space(4.0);
        });
        if undo { if let Some(d) = self.history.undo(self.frames.clone()) { self.frames = d; } }
        if redo { if let Some(d) = self.history.redo(self.frames.clone()) { self.frames = d; } }
        self.sel = self.sel.filter(|i| *i < self.frames.len());
        let mut ai = std::mem::take(&mut self.ai);
        ai.show(ctx, self);
        self.ai = ai;

        let old = self.frames.clone();
        egui::SidePanel::left("props").exact_width(260.0).resizable(false).show(ctx, |ui| {
            ui.add_space(6.0);
            if ui.button(tr(l, "+ Text frame", "+ Naya frame", "")).clicked() {
                let y = 130.0 + (self.frames.len() as f32 * 12.0) % 100.0;
                self.frames.push(frame("Heading", "Write here", [12.0, y, 90.0, 50.0], 12.0));
                self.sel = Some(self.frames.len() - 1);
            }
            ui.separator();
            if let Some(i) = self.sel {
                let f = &mut self.frames[i];
                ui.label(tr(l, "Heading", "Heading", ""));
                ui.text_edit_singleline(&mut f.title);
                ui.label(tr(l, "Text", "Text", ""));
                ui.add(egui::TextEdit::multiline(&mut f.body).desired_rows(8));
                egui::Grid::new("g").num_columns(2).show(ui, |ui| {
                    for (t, v, hi) in [("X mm", &mut f.x, 200.0), ("Y mm", &mut f.y, 287.0), ("Width mm", &mut f.w, 210.0), ("Height mm", &mut f.h, 297.0), ("Letters pt", &mut f.size, 120.0)] { ui.label(t); ui.add(egui::DragValue::new(v).range(0.0..=hi).speed(0.5).max_decimals(1)); ui.end_row(); }
                    ui.label(tr(l, "Text colour", "Text ka rang", "")); ui.color_edit_button_srgba_unmultiplied(&mut f.ink); ui.end_row();
                    ui.label(tr(l, "Background", "Background", "")); ui.color_edit_button_srgba_unmultiplied(&mut f.paper); ui.end_row();
                });
                (f.w, f.h, f.size) = (f.w.max(10.0), f.h.max(10.0), f.size.max(6.0));
                ui.checkbox(&mut f.center, tr(l, "Centre", "Beech me", ""));
                ui.checkbox(&mut f.border, tr(l, "Border", "Border", ""));
                del |= ui.button(tr(l, "Delete frame", "Frame hatao", "")).clicked();
            } else { ui.label(egui::RichText::new(tr(l, "Click a frame to change it. Drag to move; drag the corner to resize.", "Frame par click karke badlo. Kheench kar hatao, kone se size badlo.", "")).color(TEXT_MUTED)); }
        });
        if del { if let Some(i) = self.sel.take() { self.frames.remove(i); } }

        egui::CentralPanel::default().show(ctx, |ui| {
            let a = ui.available_rect_before_wrap().shrink(8.0);
            let k = (a.width() / 210.0).min(a.height() / 297.0).max(0.2);
            let page = egui::Rect::from_center_size(a.center(), egui::vec2(210.0, 297.0) * k);
            let resp = ui.allocate_rect(page, egui::Sense::click_and_drag());
            let p = ui.painter_at(page);
            p.rect_filled(page, 0.0, egui::Color32::WHITE);
            let rect = |f: &Frame| egui::Rect::from_min_size(page.min + egui::vec2(f.x, f.y) * k, egui::vec2(f.w, f.h) * k);
            for (i, f) in self.frames.iter().enumerate() {
                let r = rect(f);
                p.rect_filled(r, 0.0, egui::Color32::from_rgba_unmultiplied(f.paper[0], f.paper[1], f.paper[2], f.paper[3]));
                if f.border { p.rect_stroke(r, 0.0, egui::Stroke::new(0.4 * k, egui::Color32::from_rgb(f.ink[0], f.ink[1], f.ink[2]))); }
                let q = p.with_clip_rect(r.intersect(page));
                let need = text_in(&q, f, r, k, true);
                // a red edge warns that some text does not fit and would be cut in print
                if need > r.height() + 1.0 { p.line_segment([r.left_bottom(), r.right_bottom()], egui::Stroke::new(3.0, egui::Color32::RED)); }
                if self.sel == Some(i) { p.rect_stroke(r, 0.0, egui::Stroke::new(1.5, SAFFRON)); p.rect_filled(egui::Rect::from_center_size(r.max, egui::vec2(12.0, 12.0)), 2.0, SAFFRON); }
            }
            let grip = egui::Id::new("grip");
            if resp.clicked() || resp.drag_started() {
                if let Some(o) = ctx.input(|i| i.pointer.press_origin()).or(resp.interact_pointer_pos()) {
                    let on_grip = self.sel.is_some_and(|i| (rect(&self.frames[i]).max - o).length() < 14.0);
                    if !on_grip { self.sel = self.frames.iter().rposition(|f| rect(f).contains(o)); }
                    ctx.data_mut(|d| d.insert_temp(grip, on_grip));
                }
            }
            if resp.dragged() {
                if let Some(i) = self.sel {
                    let (d, f) = (resp.drag_delta() / k, &mut self.frames[i]);
                    if ctx.data(|d| d.get_temp(grip)).unwrap_or(false) { f.w = (f.w + d.x).clamp(10.0, 210.0); f.h = (f.h + d.y).clamp(10.0, 297.0); } else { f.x = (f.x + d.x).clamp(0.0, 200.0); f.y = (f.y + d.y).clamp(0.0, 287.0); }
                }
            }
        });
        // One Undo step per finished edit: remember the state before it, store it when the mouse and keyboard rest.
        if old != self.frames && self.before.is_none() { self.before = Some(old); }
        if !typing && !ctx.input(|i| i.pointer.any_down()) { if let Some(b) = self.before.take() { self.history.push(b); } }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kala_core::serde_json::json;
    #[test]
    fn ai_page_stays_on_paper() {
        let mut a = App::new();
        let m = agent::apply(&mut a, &[json!({"do":"clear"}), json!({"do":"add_frame","title":"सूचना <x>","x":150,"y":10,"w":500,"h":20,"paper":"#102030"}), json!({"do":"delete_frame","index":7})]);
        assert!(m.starts_with("2 done, 1 skipped"), "{m}");
        assert_eq!(a.frames[0].w, 60.0);
        let h = to_html(&a.frames);
        assert!(h.contains("left:150mm") && h.contains("सूचना &lt;x&gt;") && h.contains("size:A4"));
    }
}
