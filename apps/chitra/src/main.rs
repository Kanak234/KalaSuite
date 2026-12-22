#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! Chitra Canvas — paint with layers on a blank canvas or on top of a photo.
//! FLOW: brush -> pixels of the active layer -> `flatten` mixes all layers -> screen / PNG.
use eframe::egui;
use image::{Rgba, RgbaImage};
use kala_core::{agent, serde_json::Value, *};
use std::sync::Arc;

/// Six ready colours, so nobody has to mix one first.
const COLOURS: [(&str, [u8; 4]); 6] = [("Kesar", [255, 122, 26, 255]), ("Haldi", [247, 190, 24, 255]), ("Udaya", [255, 128, 150, 255]), ("Sindoor", [206, 32, 41, 255]), ("Hara", [32, 140, 84, 255]), ("Indigo", [56, 52, 150, 255])];

fn main() -> eframe::Result<()> {
    eframe::run_native("Chitra Canvas", default_native_options("Chitra Canvas", 1220.0, 760.0), Box::new(|cc| {
        apply_kala_theme(&cc.egui_ctx);
        Ok(Box::new(App::new()))
    }))
}

#[derive(Clone, Copy, PartialEq)]
enum Tool { Brush, Eraser, Fill, Pick }

#[derive(Clone)]
/// The pixels are shared until someone paints on them, so an Undo step costs almost no memory.
struct Layer { name: String, on: bool, alpha: f32, img: Arc<RgbaImage> }

/// Brightness and contrast belong to the picture, not to a layer, so they are applied once at the end.
#[derive(Clone)]
struct Doc { layers: Vec<Layer>, bright: f32, contrast: f32 }

impl Doc {
    fn new(w: u32, h: u32) -> Self {
        Self { layers: vec![Layer { name: "Paper".into(), on: true, alpha: 1.0, img: Arc::new(RgbaImage::from_pixel(w, h, Rgba([255, 252, 246, 255]))) }, Layer { name: "Layer 1".into(), on: true, alpha: 1.0, img: Arc::new(RgbaImage::new(w, h)) }], bright: 0.0, contrast: 1.0 }
    }
    fn size(&self) -> (u32, u32) { self.layers.first().map(|l| l.img.dimensions()).unwrap_or((1, 1)) }
    fn flatten(&self) -> RgbaImage {
        let (w, h) = self.size();
        self.flatten_part([0, 0, w, h])
    }
    /// Mixes the layers inside x0..x1, y0..y1 only. A brush stroke touches a small part of the picture,
    /// and working on just that part keeps painting quick on large photos.
    fn flatten_part(&self, [x0, y0, x1, y1]: [u32; 4]) -> RgbaImage {
        let on: Vec<&Layer> = self.layers.iter().filter(|l| l.on && l.alpha > 0.0).collect();
        let tone = |v: f32| ((v - 128.0) * self.contrast + 128.0 + self.bright).round().clamp(0.0, 255.0) as u8;
        let w = self.size().0 as usize;
        let mut bytes = Vec::with_capacity(((x1 - x0) * (y1 - y0) * 4) as usize);
        for y in y0 as usize..y1 as usize {
            for x in x0 as usize..x1 as usize {
                let i = (y * w + x) * 4;
                let mut d = [0f32; 4];
                for l in &on {
                    let s = &l.img.as_raw()[i..i + 4];
                    let a = s[3] as f32 / 255.0 * l.alpha;
                    if a <= 0.0 { continue; }
                    let all = a + d[3] * (1.0 - a);
                    for c in 0..3 { d[c] = (s[c] as f32 * a + d[c] * d[3] * (1.0 - a)) / all; }
                    d[3] = all;
                }
                bytes.extend_from_slice(&[tone(d[0]), tone(d[1]), tone(d[2]), (d[3] * 255.0).round() as u8]);
            }
        }
        RgbaImage::from_raw(x1 - x0, y1 - y0, bytes).unwrap_or_else(|| RgbaImage::new(1, 1))
    }
}

/// Puts one colour over a pixel. `cover` (0..1) gives soft edges; None as colour erases.
fn blend(p: &mut Rgba<u8>, c: Option<[u8; 4]>, cover: f32) {
    let Some(c) = c else { p.0[3] = (p.0[3] as f32 * (1.0 - cover)) as u8; return };
    let a = c[3] as f32 / 255.0 * cover;
    let old = p.0[3] as f32 / 255.0;
    let all = a + old * (1.0 - a);
    if all <= 0.0 { return; }
    for i in 0..3 { p.0[i] = ((c[i] as f32 * a + p.0[i] as f32 * old * (1.0 - a)) / all).round() as u8; }
    p.0[3] = (all * 255.0).round() as u8;
}

/// A round line from a to b. Working out the distance to the whole line leaves no gaps, however fast the mouse is.
fn stroke(img: &mut RgbaImage, a: [f32; 2], b: [f32; 2], r: f32, c: Option<[u8; 4]>) {
    let (w, h) = (img.width() as f32, img.height() as f32);
    let (vx, vy) = (b[0] - a[0], b[1] - a[1]);
    let len2 = vx * vx + vy * vy;
    let x0 = (a[0].min(b[0]) - r - 1.0).clamp(0.0, w) as u32;
    let x1 = (a[0].max(b[0]) + r + 2.0).clamp(0.0, w) as u32;
    let y0 = (a[1].min(b[1]) - r - 1.0).clamp(0.0, h) as u32;
    let y1 = (a[1].max(b[1]) + r + 2.0).clamp(0.0, h) as u32;
    for y in y0..y1 {
        for x in x0..x1 {
            let (px, py) = (x as f32 + 0.5 - a[0], y as f32 + 0.5 - a[1]);
            let t = if len2 > 0.0 { ((px * vx + py * vy) / len2).clamp(0.0, 1.0) } else { 0.0 };
            let cover = (r + 0.5 - (px - t * vx).hypot(py - t * vy)).clamp(0.0, 1.0);
            if cover > 0.0 { blend(img.get_pixel_mut(x, y), c, cover); }
        }
    }
}

/// Fills the area of similar colour around a point (looks at the flattened picture, paints on one layer).
fn flood(img: &mut RgbaImage, seen: &RgbaImage, x: u32, y: u32, c: [u8; 4]) {
    let (w, h) = img.dimensions();
    let want = *seen.get_pixel(x, y);
    let mut done = vec![false; (w * h) as usize];
    let mut todo = vec![(x, y)];
    done[(y * w + x) as usize] = true;
    while let Some((x, y)) = todo.pop() {
        blend(img.get_pixel_mut(x, y), Some(c), 1.0);
        for (nx, ny) in [(x.wrapping_sub(1), y), (x + 1, y), (x, y.wrapping_sub(1)), (x, y + 1)] {
            if nx < w && ny < h && !done[(ny * w + nx) as usize] && seen.get_pixel(nx, ny).0.iter().zip(want.0).all(|(a, b)| a.abs_diff(b) < 24) {
                done[(ny * w + nx) as usize] = true;
                todo.push((nx, ny));
            }
        }
    }
}

struct App { doc: Doc, cur: usize, tool: Tool, size: f32, color: [u8; 4], zoom: f32, last: Option<[f32; 2]>, touched: Option<[u32; 4]>, history: HistoryStack<Doc>, before: Option<Doc>, tex: Option<egui::TextureHandle>, dirty: bool, lang: Lang, status: String, ai: AiPanel }

impl App {
    fn new() -> Self {
        Self { doc: Doc::new(960, 640), cur: 1, tool: Tool::Brush, size: 8.0, color: [232, 92, 34, 255], zoom: 0.8, last: None, touched: None, history: HistoryStack::new(40), before: None, tex: None, dirty: true, lang: Lang::English, status: String::new(), ai: AiPanel::default() }
    }
    fn keep(&mut self) { self.history.push(self.doc.clone()); }
    fn set(&mut self, d: Doc) { self.doc = d; self.cur = self.cur.min(self.doc.layers.len().saturating_sub(1)); self.dirty = true; }
    fn open(&mut self) {
        let Some(p) = pick_open_file("Open picture", "Pictures", &["png", "jpg", "jpeg", "bmp"]) else { return };
        match image::open(&p) {
            Ok(i) => {
                // very big photos are made smaller, since every Undo step keeps a copy of the layers
                let i = if i.width().max(i.height()) > 2400 { self.status = "Large picture: made smaller to 2400 px".into(); i.resize(2400, 2400, image::imageops::FilterType::Triangle) } else { self.status.clear(); i };
                let img = i.to_rgba8();
                self.keep();
                let (w, h) = img.dimensions();
                let mut d = Doc::new(w, h);
                d.layers[0] = Layer { name: "Photo".into(), on: true, alpha: 1.0, img: Arc::new(img) };
                self.cur = 1;
                self.zoom = (900.0 / w as f32).min(600.0 / h as f32).clamp(0.1, 1.0);
                self.set(d);
            }
            Err(e) => self.status = format!("Could not open: {e}"),
        }
    }
}

impl App {
    /// Paints from every single mouse report. WHY not one point per screen frame: a quick hand makes many
    /// moves between two frames, and skipping them turned curves into corners and joined separate strokes.
    fn paint(&mut self, ctx: &egui::Context, resp: &egui::Response, at: impl Fn(egui::Pos2) -> [f32; 2]) {
        use egui::{Event, PointerButton};
        for e in ctx.input(|i| i.events.clone()) {
            let to = match e {
                Event::PointerButton { pos, button: PointerButton::Primary, pressed: true, .. } if resp.contains_pointer() && resp.interact_rect.contains(pos) => {
                    self.history.push(self.doc.clone());
                    self.last = Some(at(pos));
                    pos
                }
                Event::PointerMoved(pos) if self.last.is_some() => pos,
                Event::PointerButton { button: PointerButton::Primary, pressed: false, .. } => {
                    self.last = None;
                    continue;
                }
                _ => continue,
            };
            let (Some(a), b, r) = (self.last, at(to), self.size * 0.5) else { continue };
            stroke(Arc::make_mut(&mut self.doc.layers[self.cur].img), a, b, r, (self.tool == Tool::Brush).then_some(self.color));
            self.last = Some(b);
            // remember which part of the screen picture is out of date
            let (w, h) = self.doc.size();
            let lim = |v: f32, m: u32| v.clamp(0.0, m as f32) as u32;
            let n = [lim(a[0].min(b[0]) - r - 2.0, w), lim(a[1].min(b[1]) - r - 2.0, h), lim(a[0].max(b[0]) + r + 3.0, w), lim(a[1].max(b[1]) + r + 3.0, h)];
            if n[0] < n[2] && n[1] < n[3] {
                self.touched = Some(self.touched.map_or(n, |o| [o[0].min(n[0]), o[1].min(n[1]), o[2].max(n[2]), o[3].max(n[3])]));
            }
        }
        if !ctx.input(|i| i.pointer.primary_down()) { self.last = None; }
    }
}

impl AgentApp for App {
    fn agent_spec(&self) -> &'static str {
        "You paint on the active layer. (0,0) is top left; sizes are pixels; later paint covers earlier paint.\n{\"do\":\"circle\",\"x\":100,\"y\":100,\"r\":40,\"color\":\"#rrggbb\"}\n{\"do\":\"rect\",\"x\":0,\"y\":0,\"w\":100,\"h\":50,\"color\":\"#rrggbb\"}\n{\"do\":\"line\",\"x1\":0,\"y1\":0,\"x2\":100,\"y2\":100,\"size\":6,\"color\":\"#rrggbb\"}\n{\"do\":\"new_layer\",\"name\":\"...\"}\n{\"do\":\"tone\",\"brightness\":0,\"contrast\":1.0} (-100..100, 0.4..1.8)\n{\"do\":\"clear_layer\"}"
    }
    fn agent_state(&self) -> String {
        let (w, h) = self.doc.size();
        format!("Canvas {w} x {h}. Layers from bottom: {}. Active: {}. You cannot see the picture.", self.doc.layers.iter().map(|l| l.name.as_str()).collect::<Vec<_>>().join(", "), self.doc.layers[self.cur].name)
    }
    fn agent_run(&mut self, c: &Value) -> Result<(), String> {
        let n = |k| agent::need(c, k);
        let col = agent::color(c, "color").unwrap_or(self.color);
        let (w, h) = self.doc.size();
        let img = Arc::make_mut(&mut self.doc.layers[self.cur].img);
        match c["do"].as_str() {
            Some("circle") => { let p = [n("x")?, n("y")?]; stroke(img, p, p, n("r")?.clamp(0.5, 5000.0), Some(col)); }
            Some("line") => stroke(img, [n("x1")?, n("y1")?], [n("x2")?, n("y2")?], agent::num(c, "size").unwrap_or(4.0).clamp(1.0, 400.0) / 2.0, Some(col)),
            Some("rect") => {
                let (x, y, rw, rh) = (n("x")?, n("y")?, n("w")?, n("h")?);
                for py in y.clamp(0.0, h as f32) as u32..(y + rh).clamp(0.0, h as f32) as u32 { for px in x.clamp(0.0, w as f32) as u32..(x + rw).clamp(0.0, w as f32) as u32 { blend(img.get_pixel_mut(px, py), Some(col), 1.0); } }
            }
            Some("clear_layer") => *img = RgbaImage::new(w, h),
            Some("new_layer") if self.doc.layers.len() >= 12 => return Err("a picture can have 12 layers".into()),
            Some("new_layer") => { self.doc.layers.push(Layer { name: agent::text(c, "name").unwrap_or_else(|| "AI layer".into()), on: true, alpha: 1.0, img: Arc::new(RgbaImage::new(w, h)) }); self.cur = self.doc.layers.len() - 1; }
            Some("tone") => { if let Some(v) = agent::num(c, "brightness") { self.doc.bright = v.clamp(-100.0, 100.0); } if let Some(v) = agent::num(c, "contrast") { self.doc.contrast = v.clamp(0.4, 1.8); } }
            _ => return Err(agent::unknown(c)),
        }
        self.dirty = true;
        Ok(())
    }
    fn agent_checkpoint(&mut self) { self.keep(); }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _f: &mut eframe::Frame) {
        let l = self.lang;
        let (mut undo, mut redo) = (false, false);
        if ctx.memory(|m| m.focused().is_none()) {
            ctx.input_mut(|i| {
                use egui::{Key, Modifiers};
                undo = i.consume_key(Modifiers::CTRL, Key::Z);
                redo = i.consume_key(Modifiers::CTRL, Key::Y);
                for (k, t) in [(Key::B, Tool::Brush), (Key::E, Tool::Eraser), (Key::G, Tool::Fill), (Key::I, Tool::Pick)] { if i.modifiers.is_none() && i.key_pressed(k) { self.tool = t; } }
            });
        }
        egui::TopBottomPanel::top("top").show(ctx, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                studio_header_badge(ui, "Chitra Canvas", tr(l, "Paint with layers", "Layers ke saath paint", ""), GOLD);
                ui.separator();
                if ui.button(tr(l, "New", "Naya", "")).clicked() { self.keep(); self.cur = 1; self.set(Doc::new(960, 640)); }
                if ui.button(tr(l, "Open picture", "Photo kholo", "")).clicked() { self.open(); }
                if ui.button("Export PNG").clicked() {
                    if let Some(p) = pick_save_file("Export PNG", "picture.png", "PNG", &["png"]) { self.status = match self.doc.flatten().save_with_format(&p, image::ImageFormat::Png) { Ok(()) => format!("Saved {}", p.display()), Err(e) => format!("Could not save: {e}") }; }
                }
                undo |= ui.add_enabled(self.history.can_undo(), egui::Button::new("Undo")).clicked();
                redo |= ui.add_enabled(self.history.can_redo(), egui::Button::new("Redo")).clicked();
                self.ai.button(ui);
                lang_selector(ui, &mut self.lang);
                status_line(ui, &self.status);
            });
            ui.add_space(4.0);
        });
        if undo { if let Some(d) = self.history.undo(self.doc.clone()) { self.set(d); } }
        if redo { if let Some(d) = self.history.redo(self.doc.clone()) { self.set(d); } }
        let mut ai = std::mem::take(&mut self.ai);
        ai.show(ctx, self);
        self.ai = ai;

        egui::SidePanel::left("tools").exact_width(230.0).resizable(false).show(ctx, |ui| {
            ui.add_space(6.0);
            for (t, n) in [(Tool::Brush, "Brush  (B)"), (Tool::Eraser, "Eraser  (E)"), (Tool::Fill, "Fill area  (G)"), (Tool::Pick, "Pick colour  (I)")] { ui.selectable_value(&mut self.tool, t, n); }
            ui.add(egui::Slider::new(&mut self.size, 1.0..=120.0).logarithmic(true).text(tr(l, "Size", "Size", "")));
            ui.horizontal(|ui| { ui.label(tr(l, "Colour", "Rang", "")); ui.color_edit_button_srgba_unmultiplied(&mut self.color); });
            ui.horizontal(|ui| {
                for (name, c) in COLOURS {
                    let (r, resp) = ui.allocate_exact_size(egui::vec2(26.0, 26.0), egui::Sense::click());
                    ui.painter().circle(r.center(), 11.0, egui::Color32::from_rgb(c[0], c[1], c[2]), egui::Stroke::new(2.0, if self.color == c { egui::Color32::WHITE } else { egui::Color32::TRANSPARENT }));
                    if resp.on_hover_text(name).clicked() { self.color = c; }
                }
            });
            ui.add(egui::Slider::new(&mut self.zoom, 0.1..=6.0).logarithmic(true).text("Zoom"));
            ui.separator();
            let snap = (self.doc.bright, self.doc.contrast);
            let a = ui.add(egui::Slider::new(&mut self.doc.bright, -100.0..=100.0).text(tr(l, "Brightness", "Roshni", "")));
            let b = ui.add(egui::Slider::new(&mut self.doc.contrast, 0.4..=1.8).text("Contrast"));
            if a.changed() || b.changed() {
                self.dirty = true;
                if self.before.is_none() { let mut d = self.doc.clone(); (d.bright, d.contrast) = snap; self.before = Some(d); }
            }
            ui.separator();
            ui.heading("Layers");
            let mut act = None;
            for i in (0..self.doc.layers.len()).rev() {
                ui.horizontal(|ui| {
                    self.dirty |= ui.checkbox(&mut self.doc.layers[i].on, "").changed();
                    if ui.selectable_label(i == self.cur, &self.doc.layers[i].name).clicked() { self.cur = i; }
                });
            }
            self.dirty |= ui.add(egui::Slider::new(&mut self.doc.layers[self.cur].alpha, 0.0..=1.0).text(tr(l, "Visible", "Dikhe", ""))).changed();
            ui.horizontal(|ui| {
                if ui.add_enabled(self.doc.layers.len() < 12, egui::Button::new("+ Layer")).clicked() { act = Some(0); }
                if ui.add_enabled(self.cur + 1 < self.doc.layers.len(), egui::Button::new(tr(l, "Up", "Upar", ""))).clicked() { act = Some(1); }
                if ui.add_enabled(self.cur > 0, egui::Button::new(tr(l, "Down", "Neeche", ""))).clicked() { act = Some(2); }
                if ui.add_enabled(self.doc.layers.len() > 1, egui::Button::new(tr(l, "Delete", "Hatao", ""))).clicked() { act = Some(3); }
            });
            if ui.button(tr(l, "Invert layer", "Rang ulta karo", "")).clicked() { act = Some(4); }
            if let Some(a) = act {
                self.keep();
                self.dirty = true;
                let ((w, h), c) = (self.doc.size(), self.cur);
                match a {
                    0 => { let n = self.doc.layers.len(); self.doc.layers.push(Layer { name: format!("Layer {n}"), on: true, alpha: 1.0, img: Arc::new(RgbaImage::new(w, h)) }); self.cur = n; }
                    1 => { self.doc.layers.swap(c, c + 1); self.cur += 1; }
                    2 => { self.doc.layers.swap(c, c - 1); self.cur -= 1; }
                    3 => { self.doc.layers.remove(c); self.cur = c.saturating_sub(1); }
                    _ => image::imageops::invert(Arc::make_mut(&mut self.doc.layers[c].img)),
                }
            }
        });
        if !ctx.input(|i| i.pointer.any_down()) { if let Some(b) = self.before.take() { self.history.push(b); } }

        if self.dirty || self.tex.is_none() {
            let f = self.doc.flatten();
            let img = egui::ColorImage::from_rgba_unmultiplied([f.width() as usize, f.height() as usize], f.as_raw());
            let opt = egui::TextureOptions { magnification: egui::TextureFilter::Nearest, ..egui::TextureOptions::LINEAR };
            match &mut self.tex { Some(t) => t.set(img, opt), None => self.tex = Some(ctx.load_texture("canvas", img, opt)) }
            self.dirty = false;
            self.touched = None;
        } else if let (Some(b), Some(t)) = (self.touched.take(), &mut self.tex) {
            let f = self.doc.flatten_part(b);
            let img = egui::ColorImage::from_rgba_unmultiplied([f.width() as usize, f.height() as usize], f.as_raw());
            t.set_partial([b[0] as usize, b[1] as usize], img, egui::TextureOptions { magnification: egui::TextureFilter::Nearest, ..egui::TextureOptions::LINEAR });
        }
        egui::CentralPanel::default().show(ctx, |ui| {
            egui::ScrollArea::both().auto_shrink(false).drag_to_scroll(false).show(ui, |ui| {
                let (w, h) = self.doc.size();
                let (rect, resp) = ui.allocate_exact_size(egui::vec2(w as f32, h as f32) * self.zoom, egui::Sense::click_and_drag());
                ui.painter().rect_filled(rect, 0.0, egui::Color32::from_gray(150));
                if let Some(t) = &self.tex { ui.painter().image(t.id(), rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE); }
                let zoom = self.zoom;
                let at = |q: egui::Pos2| { let d = (q - rect.min) / zoom; [d.x, d.y] };
                if let Some(q) = resp.hover_pos() { if matches!(self.tool, Tool::Brush | Tool::Eraser) { ui.painter().circle_stroke(q, self.size * 0.5 * self.zoom, egui::Stroke::new(1.0, egui::Color32::GRAY)); } }
                if matches!(self.tool, Tool::Brush | Tool::Eraser) {
                    self.paint(ctx, &resp, at);
                    return;
                }
                let Some(p) = resp.interact_pointer_pos().map(at) else { return };
                let inside = p[0] >= 0.0 && p[1] >= 0.0 && p[0] < w as f32 && p[1] < h as f32;
                match self.tool {
                    Tool::Fill if resp.clicked() && inside => { self.history.push(self.doc.clone()); let seen = self.doc.flatten(); flood(Arc::make_mut(&mut self.doc.layers[self.cur].img), &seen, p[0] as u32, p[1] as u32, self.color); self.dirty = true; }
                    Tool::Pick if resp.clicked() && inside => { let c = self.doc.flatten().get_pixel(p[0] as u32, p[1] as u32).0; self.color = [c[0], c[1], c[2], 255]; self.tool = Tool::Brush; }
                    _ => {}
                }
            });
        });
        if self.dirty || self.touched.is_some() { ctx.request_repaint(); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kala_core::serde_json::json;
    fn grey(v: u8, a: u8) -> Layer { Layer { name: "g".into(), on: true, alpha: 1.0, img: Arc::new(RgbaImage::from_pixel(4, 4, Rgba([v, v, v, a]))) } }
    #[test]
    fn contrast_does_not_depend_on_layer_count() {
        let one = Doc { layers: vec![grey(100, 255)], bright: 0.0, contrast: 1.5 };
        let two = Doc { layers: vec![grey(100, 255), grey(100, 128)], bright: 0.0, contrast: 1.5 };
        assert_eq!(one.flatten().get_pixel(0, 0), two.flatten().get_pixel(0, 0));
    }
    #[test]
    fn fast_strokes_have_no_gaps_and_fill_stops_at_lines() {
        let mut i = RgbaImage::new(200, 40);
        stroke(&mut i, [5.0, 20.0], [195.0, 20.0], 4.0, Some([255, 0, 0, 255]));
        assert!((5..195).all(|x| i.get_pixel(x, 20).0 == [255, 0, 0, 255]));
        let seen = i.clone();
        flood(&mut i, &seen, 100, 2, [0, 0, 255, 255]);
        assert_eq!(i.get_pixel(3, 3).0, [0, 0, 255, 255]);
        assert_eq!(i.get_pixel(100, 20).0, [255, 0, 0, 255]);
    }
    #[test]
    fn a_part_equals_the_same_part_of_the_whole() {
        let mut d = Doc::new(60, 40);
        stroke(Arc::make_mut(&mut d.layers[1].img), [5.0, 5.0], [50.0, 30.0], 5.0, Some([10, 200, 90, 180]));
        d.contrast = 1.3;
        let all = d.flatten();
        assert_eq!(d.flatten_part([10, 8, 41, 29]), image::imageops::crop_imm(&all, 10, 8, 31, 21).to_image());
    }
    #[test]
    fn undo_after_another_size_and_ai() {
        let mut a = App::new();
        a.keep();
        a.set(Doc::new(30, 20));
        let d = a.history.undo(a.doc.clone()).unwrap();
        a.set(d);
        assert_eq!((a.doc.size(), a.doc.flatten().dimensions()), ((960, 640), (960, 640)));
        let m = agent::apply(&mut a, &[json!({"do":"circle","x":50,"y":50,"r":10,"color":"#00ff00"}), json!({"do":"rect","x":-50,"y":600,"w":9999,"h":9999,"color":"#0000ff"}), json!({"do":"circle","x":1})]);
        assert!(m.starts_with("2 done, 1 skipped"), "{m}");
        assert_eq!((a.doc.flatten().get_pixel(50, 50).0, a.doc.flatten().get_pixel(959, 639).0), ([0, 255, 0, 255], [0, 0, 255, 255]));
    }
}
