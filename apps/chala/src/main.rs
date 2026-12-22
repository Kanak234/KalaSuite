#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! Chala Flipbook — draw frame by frame, play it, and save it as an animated GIF.
//! FLOW: strokes (points on an 800 x 500 page) -> screen; the GIF is drawn from the same strokes.
use eframe::egui;
use image::{Rgba, RgbaImage};
use kala_core::{agent, serde_json::Value, *};
use serde::{Deserialize, Serialize};

const W: f32 = 800.0;
const H: f32 = 500.0;

fn main() -> eframe::Result<()> {
    eframe::run_native("Chala Flipbook", default_native_options("Chala Flipbook", 1220.0, 760.0), Box::new(|cc| {
        apply_kala_theme(&cc.egui_ctx);
        Ok(Box::new(App::new()))
    }))
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Debug)]
struct Stroke { pts: Vec<[f32; 2]>, color: [u8; 4], size: f32 }
type Frame = Vec<Stroke>;
#[derive(Clone, Serialize, Deserialize, PartialEq)]
struct Film { frames: Vec<Frame>, fps: f32, bg: [u8; 4] }

fn dot_line(img: &mut RgbaImage, a: [f32; 2], b: [f32; 2], r: f32, c: [u8; 4]) {
    let (vx, vy) = (b[0] - a[0], b[1] - a[1]);
    let len2 = vx * vx + vy * vy;
    let lim = |v: f32, m: u32| v.clamp(0.0, m as f32) as u32;
    let (w, h) = img.dimensions();
    for y in lim(a[1].min(b[1]) - r - 1.0, h)..lim(a[1].max(b[1]) + r + 2.0, h) {
        for x in lim(a[0].min(b[0]) - r - 1.0, w)..lim(a[0].max(b[0]) + r + 2.0, w) {
            let (px, py) = (x as f32 + 0.5 - a[0], y as f32 + 0.5 - a[1]);
            let t = if len2 > 0.0 { ((px * vx + py * vy) / len2).clamp(0.0, 1.0) } else { 0.0 };
            let k = (r + 0.5 - (px - t * vx).hypot(py - t * vy)).clamp(0.0, 1.0);
            let p = img.get_pixel_mut(x, y);
            for i in 0..3 { p.0[i] = (p.0[i] as f32 + (c[i] as f32 - p.0[i] as f32) * k) as u8; }
        }
    }
}

fn picture(f: &Frame, bg: [u8; 4], w: u32) -> RgbaImage {
    let k = w as f32 / W;
    let mut img = RgbaImage::from_pixel(w, (H * k) as u32, Rgba([bg[0], bg[1], bg[2], 255]));
    for s in f {
        let q: Vec<[f32; 2]> = s.pts.iter().map(|p| [p[0] * k, p[1] * k]).collect();
        if let [p] = q[..] { dot_line(&mut img, p, p, s.size * k / 2.0, s.color); }
        for v in q.windows(2) { dot_line(&mut img, v[0], v[1], s.size * k / 2.0, s.color); }
    }
    img
}

fn to_gif(f: &Film) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    {
        let mut e = image::codecs::gif::GifEncoder::new_with_speed(&mut out, 10);
        e.set_repeat(image::codecs::gif::Repeat::Infinite).map_err(|e| e.to_string())?;
        for fr in &f.frames {
            let d = image::Delay::from_numer_denom_ms((1000.0 / f.fps.clamp(1.0, 24.0)) as u32, 1);
            e.encode_frame(image::Frame::from_parts(picture(fr, f.bg, 640), 0, 0, d)).map_err(|e| e.to_string())?;
        }
    }
    Ok(out)
}

struct App { film: Film, cur: usize, playing: bool, onion: bool, clock: f32, active: Option<Stroke>, color: [u8; 4], size: f32, history: HistoryStack<Film>, before: Option<Film>, lang: Lang, status: String, ai: AiPanel }

impl App {
    fn new() -> Self {
        // Sample: a ball that bounces over a line
        let frames = (0..12).map(|i| {
            let a = i as f32 / 12.0 * std::f32::consts::TAU;
            let (x, y) = (400.0 - 230.0 * a.cos(), 360.0 - 220.0 * (a * 1.0).sin().abs());
            vec![Stroke { pts: vec![[60.0, 410.0], [740.0, 410.0]], color: [90, 200, 160, 255], size: 6.0 }, Stroke { pts: vec![[x, y]], color: [255, 130, 40, 255], size: 80.0 }]
        }).collect();
        Self { film: Film { frames, fps: 12.0, bg: [250, 246, 236, 255] }, cur: 0, playing: false, onion: true, clock: 0.0, active: None, color: [40, 34, 60, 255], size: 6.0, history: HistoryStack::new(60), before: None, lang: Lang::English, status: String::new(), ai: AiPanel::default() }
    }
    fn keep(&mut self) { self.history.push(self.film.clone()); }
    fn set(&mut self, f: Film) { self.film = f; if self.film.frames.is_empty() { self.film.frames.push(vec![]); } self.cur = self.cur.min(self.film.frames.len() - 1); }
}

impl AgentApp for App {
    fn agent_spec(&self) -> &'static str {
        "A film is a list of frames. The page is 800 wide, 500 high, (0,0) top left. For movement, change positions a little in each frame.\n{\"do\":\"add_frame\",\"strokes\":[{\"points\":[[100,100],[200,150]],\"color\":\"#rrggbb\",\"size\":6}]} (one point with a big size makes a ball)\n{\"do\":\"draw\",\"frame\":0,\"strokes\":[...]} adds strokes to a frame\n{\"do\":\"fps\",\"value\":12}\n{\"do\":\"background\",\"color\":\"#rrggbb\"}\n{\"do\":\"clear\"} removes all frames"
    }
    fn agent_state(&self) -> String { format!("{} frames, {} fps. The last frame has {} strokes.", self.film.frames.len(), self.film.fps, self.film.frames.last().map_or(0, |f| f.len())) }
    fn agent_run(&mut self, c: &Value) -> Result<(), String> {
        let strokes = || -> Frame {
            c["strokes"].as_array().into_iter().flatten().take(300).filter_map(|s| {
                let pts: Vec<[f32; 2]> = s["points"].as_array()?.iter().take(2000).filter_map(|p| Some([(p[0].as_f64()? as f32).clamp(-W, 2.0 * W), (p[1].as_f64()? as f32).clamp(-H, 2.0 * H)])).collect();
                (!pts.is_empty()).then(|| Stroke { pts, color: agent::color(s, "color").unwrap_or([40, 34, 60, 255]), size: agent::num(s, "size").unwrap_or(6.0).clamp(1.0, 400.0) })
            }).collect()
        };
        match c["do"].as_str() {
            Some("add_frame") if self.film.frames.len() >= 300 => return Err("a film can have 300 frames".into()),
            Some("add_frame") => {
                // after "clear" one empty frame is left; the first new frame takes its place
                if self.film.frames.len() == 1 && self.film.frames[0].is_empty() { self.film.frames.clear(); }
                self.film.frames.push(strokes());
            }
            Some("draw") => { let i = agent::need(c, "frame")? as usize; self.film.frames.get_mut(i).ok_or("there is no such frame")?.extend(strokes()); }
            Some("fps") => self.film.fps = agent::need(c, "value")?.clamp(1.0, 24.0),
            Some("background") => self.film.bg = agent::color(c, "color").ok_or("\"background\" needs a color like #112233")?,
            Some("clear") => { self.film.frames = vec![vec![]]; self.cur = 0; }
            _ => return Err(agent::unknown(c)),
        }
        self.cur = self.cur.min(self.film.frames.len() - 1);
        Ok(())
    }
    fn agent_checkpoint(&mut self) { self.keep(); }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _f: &mut eframe::Frame) {
        use egui::Key;
        let l = self.lang;
        if self.playing {
            self.clock += ctx.input(|i| i.stable_dt).min(0.2);
            let step = 1.0 / self.film.fps.max(1.0);
            while self.clock >= step { self.clock -= step; self.cur = (self.cur + 1) % self.film.frames.len(); }
            ctx.request_repaint();
        }
        let (mut undo, mut redo) = (false, false);
        if ctx.memory(|m| m.focused().is_none()) {
            ctx.input_mut(|i| {
                undo = i.consume_key(egui::Modifiers::CTRL, Key::Z);
                redo = i.consume_key(egui::Modifiers::CTRL, Key::Y);
                if i.key_pressed(Key::Space) { self.playing = !self.playing; }
                if i.key_pressed(Key::ArrowRight) { self.cur = (self.cur + 1).min(self.film.frames.len() - 1); }
                if i.key_pressed(Key::ArrowLeft) { self.cur = self.cur.saturating_sub(1); }
            });
        }
        egui::TopBottomPanel::top("top").show(ctx, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                studio_header_badge(ui, "Chala Flipbook", tr(l, "Hand-drawn animation", "Haath se animation", ""), GOLD);
                ui.separator();
                if ui.button(tr(l, "New", "Naya", "")).clicked() { self.keep(); self.film.frames = vec![vec![]]; self.cur = 0; }
                if ui.button(tr(l, "Open", "Kholo", "")).clicked() { match open_project("chala") { Some(Ok(d)) => { self.keep(); self.set(d); } Some(Err(e)) => self.status = e, None => {} } }
                if ui.button(tr(l, "Save", "Save karo", "")).clicked() { if let Some(s) = save_project("flipbook", "chala", &self.film) { self.status = s; } }
                if ui.button("Export GIF").clicked() {
                    if let Some(p) = pick_save_file("Export GIF", "flipbook.gif", "GIF", &["gif"]) { self.status = match to_gif(&self.film).and_then(|b| std::fs::write(&p, b).map_err(|e| e.to_string())) { Ok(()) => format!("Saved {}", p.display()), Err(e) => format!("Could not save: {e}") }; }
                }
                undo |= ui.add_enabled(self.history.can_undo(), egui::Button::new("Undo")).clicked();
                redo |= ui.add_enabled(self.history.can_redo(), egui::Button::new("Redo")).clicked();
                self.ai.button(ui);
                lang_selector(ui, &mut self.lang);
                status_line(ui, &self.status);
            });
            ui.horizontal(|ui| {
                if ui.button(egui::RichText::new(if self.playing { tr(l, "Stop", "Roko", "") } else { tr(l, "Play", "Chalao", "") }).color(SAFFRON)).clicked() { self.playing = !self.playing; }
                ui.add(egui::Slider::new(&mut self.film.fps, 1.0..=24.0).fixed_decimals(0).text(tr(l, "frames a second", "frame har second", "")));
                ui.checkbox(&mut self.onion, tr(l, "Show the frame before", "Pichla frame dikhao", ""));
                ui.label(tr(l, "Pen", "Pen", ""));
                ui.color_edit_button_srgba_unmultiplied(&mut self.color);
                ui.add(egui::Slider::new(&mut self.size, 1.0..=100.0).logarithmic(true).fixed_decimals(0));
                ui.label(tr(l, "Paper", "Kaagaz", ""));
                ui.color_edit_button_srgba_unmultiplied(&mut self.film.bg);
            });
            ui.add_space(4.0);
        });
        if undo { if let Some(f) = self.history.undo(self.film.clone()) { self.set(f); } }
        if redo { if let Some(f) = self.history.redo(self.film.clone()) { self.set(f); } }
        let mut ai = std::mem::take(&mut self.ai);
        ai.show(ctx, self);
        self.ai = ai;

        egui::TopBottomPanel::bottom("frames").show(ctx, |ui| {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let full = self.film.frames.len() < 300;
                if ui.add_enabled(full, egui::Button::new(tr(l, "+ Empty frame", "+ Khaali frame", ""))).clicked() { self.keep(); self.cur += 1; self.film.frames.insert(self.cur, vec![]); }
                if ui.add_enabled(full, egui::Button::new(tr(l, "Copy to next frame", "Agle frame me copy", ""))).clicked() { self.keep(); let f = self.film.frames[self.cur].clone(); self.cur += 1; self.film.frames.insert(self.cur, f); }
                if ui.add_enabled(self.film.frames.len() > 1, egui::Button::new(tr(l, "Delete frame", "Frame hatao", ""))).clicked() { self.keep(); self.film.frames.remove(self.cur); self.cur = self.cur.min(self.film.frames.len() - 1); }
                if ui.button(tr(l, "Clear frame", "Frame saaf karo", "")).clicked() { self.keep(); self.film.frames[self.cur].clear(); }
                ui.label(format!("{} / {}", self.cur + 1, self.film.frames.len()));
            });
            egui::ScrollArea::horizontal().show(ui, |ui| {
                ui.horizontal(|ui| {
                    for i in 0..self.film.frames.len() {
                        let (r, resp) = ui.allocate_exact_size(egui::vec2(88.0, 55.0), egui::Sense::click());
                        paint(&ui.painter_at(r), r, &self.film.frames[i], 1.0, Some(self.film.bg));
                        if i == self.cur { ui.painter().rect_stroke(r, 0.0, egui::Stroke::new(2.5, SAFFRON)); }
                        if resp.clicked() { self.cur = i; self.playing = false; }
                    }
                });
            });
            ui.add_space(6.0);
        });

        egui::CentralPanel::default().show(ctx, |ui| {
            let a = ui.available_rect_before_wrap();
            let k = (a.width() / W).min(a.height() / H).max(0.1);
            let r = egui::Rect::from_center_size(a.center(), egui::vec2(W, H) * k);
            let resp = ui.allocate_rect(r, egui::Sense::click_and_drag());
            let p = ui.painter_at(r);
            paint(&p, r, &vec![], 1.0, Some(self.film.bg));
            if self.onion && !self.playing && self.cur > 0 { paint(&p, r, &self.film.frames[self.cur - 1], 0.22, None); }
            paint(&p, r, &self.film.frames[self.cur], 1.0, None);
            if let Some(s) = &self.active { paint(&p, r, &vec![s.clone()], 1.0, None); }
            if self.playing { return; }
            // Every mouse report is used, not one per screen frame: quick curves stay round and strokes stay apart.
            use egui::{Event, PointerButton};
            for e in ctx.input(|i| i.events.clone()) {
                match e {
                    Event::PointerButton { pos, button: PointerButton::Primary, pressed: true, .. } if resp.contains_pointer() && r.contains(pos) => {
                        let q = (pos - r.min) / k;
                        self.active = Some(Stroke { pts: vec![[q.x, q.y]], color: self.color, size: self.size });
                    }
                    Event::PointerMoved(pos) => {
                        if let Some(s) = &mut self.active { let q = (pos - r.min) / k; s.pts.push([q.x, q.y]); }
                    }
                    Event::PointerButton { button: PointerButton::Primary, pressed: false, .. } => {
                        if let Some(s) = self.active.take() { self.keep(); self.film.frames[self.cur].push(s); }
                    }
                    _ => {}
                }
            }
        });
    }
}

fn paint(p: &egui::Painter, r: egui::Rect, f: &Frame, alpha: f32, bg: Option<[u8; 4]>) {
    let k = r.width() / W;
    if let Some(b) = bg { p.rect_filled(r, 0.0, egui::Color32::from_rgb(b[0], b[1], b[2])); }
    for s in f {
        let c = egui::Color32::from_rgba_unmultiplied(s.color[0], s.color[1], s.color[2], (255.0 * alpha) as u8);
        let q: Vec<_> = s.pts.iter().map(|v| r.min + egui::vec2(v[0], v[1]) * k).collect();
        // round ends, so a single click is a dot; skipped for see-through lines, where overlaps would show
        if q.len() == 1 || alpha >= 1.0 { for e in [q.first(), q.last()].into_iter().flatten() { p.circle_filled(*e, s.size * k / 2.0, c); } }
        if q.len() > 1 { p.add(egui::Shape::line(q, egui::Stroke::new(s.size * k, c))); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::AnimationDecoder;
    use kala_core::serde_json::json;
    #[test]
    fn gif_really_moves() {
        let a = App::new();
        let g = to_gif(&a.film).unwrap();
        let fr = image::codecs::gif::GifDecoder::new(std::io::Cursor::new(&g)).unwrap().into_frames().collect_frames().unwrap();
        assert_eq!((fr.len(), fr[0].buffer().dimensions()), (12, (640, 400)));
        assert_ne!(fr[0].buffer(), fr[4].buffer());
    }
    #[test]
    fn ai_makes_a_film() {
        let mut a = App::new();
        a.cur = 9;
        let m = agent::apply(&mut a, &[json!({"do":"clear"}), json!({"do":"add_frame","strokes":[{"points":[[100,100]],"size":50,"color":"#ff0000"}]}), json!({"do":"add_frame","strokes":[{"points":"bad"}]}), json!({"do":"draw","frame":99})]);
        assert!(m.starts_with("3 done, 1 skipped"), "{m}");
        assert_eq!((a.film.frames.len(), a.cur), (2, 0));
        assert_eq!(picture(&a.film.frames[0], a.film.bg, 800).get_pixel(100, 100).0, [255, 0, 0, 255]);
    }
}
