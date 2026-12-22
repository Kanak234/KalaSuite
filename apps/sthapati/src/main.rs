#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! Sthapati CAD — simple 2D plans with grid snap, measurements and DXF export.
//! FLOW: drag on the grid -> an item is added to `items` -> project file or DXF.
//! UNITS: everything is in millimetres; `mm_per_px` only decides how large it looks.
use eframe::egui;
use kala_core::{agent, serde_json::Value, *};
use serde::{Deserialize, Serialize};
use std::fmt::Write as _;

fn main() -> eframe::Result<()> {
    eframe::run_native("Sthapati CAD", default_native_options("Sthapati CAD", 1220.0, 760.0), Box::new(|cc| {
        apply_kala_theme(&cc.egui_ctx);
        Ok(Box::new(App::new()))
    }))
}

#[derive(Clone, Copy, PartialEq)]
enum Tool { Line, Circle, Rect, Erase }

/// y grows upwards, as on paper plans and in DXF.
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Debug)]
enum Item { Line { x1: f32, y1: f32, x2: f32, y2: f32 }, Circle { x: f32, y: f32, r: f32 }, Rect { x: f32, y: f32, w: f32, h: f32 } }

fn edges(i: &Item) -> Vec<[f32; 4]> {
    match *i {
        Item::Line { x1, y1, x2, y2 } => vec![[x1, y1, x2, y2]],
        Item::Rect { x, y, w, h } => vec![[x, y, x + w, y], [x + w, y, x + w, y + h], [x + w, y + h, x, y + h], [x, y + h, x, y]],
        Item::Circle { .. } => vec![],
    }
}

fn to_dxf(items: &[Item]) -> String {
    // $INSUNITS 4 tells other CAD programs that the numbers are millimetres.
    let mut d = String::from("0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1009\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n");
    for i in items {
        if let Item::Circle { x, y, r } = i { let _ = write!(d, "0\nCIRCLE\n8\n0\n10\n{x}\n20\n{y}\n40\n{r}\n"); }
        for [a, b, c, e] in edges(i) { let _ = write!(d, "0\nLINE\n8\n0\n10\n{a}\n20\n{b}\n11\n{c}\n21\n{e}\n"); }
    }
    d + "0\nENDSEC\n0\nEOF\n"
}

fn measure(i: &Item) -> String {
    let m = |v: f32| if v >= 1000.0 { format!("{:.2} m", v / 1000.0) } else { format!("{v:.0} mm") };
    match *i {
        Item::Line { x1, y1, x2, y2 } => m((x2 - x1).hypot(y2 - y1)),
        Item::Circle { r, .. } => format!("dia {}", m(r * 2.0)),
        Item::Rect { w, h, .. } => format!("{} x {}", m(w), m(h)),
    }
}

/// Distance from a point to an item's outline: used by the eraser.
fn distance(i: &Item, px: f32, py: f32) -> f32 {
    if let Item::Circle { x, y, r } = *i { return ((px - x).hypot(py - y) - r).abs(); }
    edges(i).iter().map(|[a, b, c, d]| {
        let (vx, vy) = (c - a, d - b);
        let t = if vx == 0.0 && vy == 0.0 { 0.0 } else { (((px - a) * vx + (py - b) * vy) / (vx * vx + vy * vy)).clamp(0.0, 1.0) };
        (px - a - t * vx).hypot(py - b - t * vy)
    }).fold(f32::MAX, f32::min)
}

fn make(tool: Tool, a: [f32; 2], mut b: [f32; 2], ortho: bool) -> Option<Item> {
    if ortho && tool == Tool::Line { if (b[0] - a[0]).abs() > (b[1] - a[1]).abs() { b[1] = a[1] } else { b[0] = a[0] } }
    if a == b { return None; }
    Some(match tool {
        Tool::Line => Item::Line { x1: a[0], y1: a[1], x2: b[0], y2: b[1] },
        Tool::Circle => Item::Circle { x: a[0], y: a[1], r: (b[0] - a[0]).hypot(b[1] - a[1]) },
        Tool::Rect if a[0] != b[0] && a[1] != b[1] => Item::Rect { x: a[0].min(b[0]), y: a[1].min(b[1]), w: (b[0] - a[0]).abs(), h: (b[1] - a[1]).abs() },
        _ => return None,
    })
}

struct App { items: Vec<Item>, tool: Tool, snap: f32, ortho: bool, sizes: bool, mm_per_px: f32, start: Option<[f32; 2]>, cursor: [f32; 2], history: HistoryStack<Vec<Item>>, lang: Lang, status: String, ai: AiPanel }

impl App {
    fn new() -> Self {
        // A two-room sample plan, 8 m x 5 m
        let items = vec![Item::Rect { x: 1000.0, y: 1000.0, w: 8000.0, h: 5000.0 }, Item::Line { x1: 5000.0, y1: 1000.0, x2: 5000.0, y2: 6000.0 }, Item::Circle { x: 3000.0, y: 3500.0, r: 600.0 }];
        Self { items, tool: Tool::Line, snap: 250.0, ortho: false, sizes: true, mm_per_px: 12.0, start: None, cursor: [0.0; 2], history: HistoryStack::new(60), lang: Lang::English, status: String::new(), ai: AiPanel::default() }
    }
    fn keep(&mut self) { self.history.push(self.items.clone()); }
}

impl AgentApp for App {
    fn agent_spec(&self) -> &'static str {
        "Units are millimetres, (0,0) is bottom left, y goes up. A wall is a line. A room is a rect.\n{\"do\":\"line\",\"x1\":0,\"y1\":0,\"x2\":4000,\"y2\":0}\n{\"do\":\"rect\",\"x\":0,\"y\":0,\"w\":4000,\"h\":3000}\n{\"do\":\"circle\",\"x\":0,\"y\":0,\"r\":500}\n{\"do\":\"delete\",\"index\":0}\n{\"do\":\"clear\"}"
    }
    fn agent_state(&self) -> String { self.items.iter().enumerate().map(|(i, e)| format!("{i}: {e:?}")).collect::<Vec<_>>().join("\n") }
    fn agent_run(&mut self, c: &Value) -> Result<(), String> {
        let n = |k| agent::need(c, k);
        match c["do"].as_str() {
            Some("line") => self.items.push(Item::Line { x1: n("x1")?, y1: n("y1")?, x2: n("x2")?, y2: n("y2")? }),
            Some("rect") => self.items.push(Item::Rect { x: n("x")?, y: n("y")?, w: n("w")?.abs(), h: n("h")?.abs() }),
            Some("circle") => self.items.push(Item::Circle { x: n("x")?, y: n("y")?, r: n("r")?.abs() }),
            Some("delete") => { let i = n("index")? as usize; if i >= self.items.len() { return Err("there is no item with that index".into()); } self.items.remove(i); }
            Some("clear") => self.items.clear(),
            _ => return Err(agent::unknown(c)),
        }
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
                for (k, t) in [(Key::L, Tool::Line), (Key::C, Tool::Circle), (Key::R, Tool::Rect), (Key::E, Tool::Erase)] { if i.modifiers.is_none() && i.key_pressed(k) { self.tool = t; } }
                if i.key_pressed(Key::F8) { self.ortho = !self.ortho; }
                if i.key_pressed(Key::Escape) { self.start = None; }
            });
        }
        egui::TopBottomPanel::top("top").show(ctx, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                studio_header_badge(ui, "Sthapati CAD", tr(l, "2D plans", "2D naksha", ""), GOLD);
                ui.separator();
                if ui.button(tr(l, "New", "Naya", "")).clicked() { self.keep(); self.items.clear(); }
                if ui.button(tr(l, "Open", "Kholo", "")).clicked() { match open_project("sthapati") { Some(Ok(d)) => { self.keep(); self.items = d; } Some(Err(e)) => self.status = e, None => {} } }
                if ui.button(tr(l, "Save", "Save karo", "")).clicked() { if let Some(s) = save_project("plan", "sthapati", &self.items) { self.status = s; } }
                if ui.button("Export DXF").clicked() {
                    if let Some(p) = pick_save_file("Export DXF", "plan.dxf", "DXF", &["dxf"]) { self.status = match std::fs::write(&p, to_dxf(&self.items)) { Ok(()) => format!("Saved {}", p.display()), Err(e) => format!("Could not save: {e}") }; }
                }
                undo |= ui.add_enabled(self.history.can_undo(), egui::Button::new("Undo")).clicked();
                redo |= ui.add_enabled(self.history.can_redo(), egui::Button::new("Redo")).clicked();
                self.ai.button(ui);
                lang_selector(ui, &mut self.lang);
                status_line(ui, &self.status);
            });
            ui.add_space(4.0);
        });
        if undo { if let Some(d) = self.history.undo(self.items.clone()) { self.items = d; } }
        if redo { if let Some(d) = self.history.redo(self.items.clone()) { self.items = d; } }
        let mut ai = std::mem::take(&mut self.ai);
        ai.show(ctx, self);
        self.ai = ai;

        egui::SidePanel::left("tools").exact_width(220.0).resizable(false).show(ctx, |ui| {
            ui.add_space(6.0);
            ui.heading(tr(l, "Draw", "Banao", ""));
            for (t, n) in [(Tool::Line, "Line  (L)"), (Tool::Rect, "Rectangle  (R)"), (Tool::Circle, "Circle  (C)"), (Tool::Erase, "Erase  (E)")] { ui.selectable_value(&mut self.tool, t, n); }
            ui.separator();
            ui.checkbox(&mut self.ortho, tr(l, "Straight lines only  (F8)", "Sirf seedhi line  (F8)", ""));
            ui.checkbox(&mut self.sizes, tr(l, "Show sizes", "Naap dikhao", ""));
            ui.label(tr(l, "Snap (mm)", "Snap (mm)", ""));
            egui::ComboBox::from_id_salt("snap").selected_text(format!("{:.0}", self.snap)).show_ui(ui, |ui| { for v in [10.0, 50.0, 100.0, 250.0, 500.0, 1000.0] { ui.selectable_value(&mut self.snap, v, format!("{v:.0}")); } });
            ui.label("Zoom");
            let mut z = 12.0 / self.mm_per_px;
            if ui.add(egui::Slider::new(&mut z, 0.2..=12.0).logarithmic(true)).changed() { self.mm_per_px = 12.0 / z; }
            ui.separator();
            ui.label(format!("X {:.0}   Y {:.0} mm", self.cursor[0], self.cursor[1]));
            ui.label(format!("{}: {}", tr(l, "Items", "Cheezein", ""), self.items.len()));
        });

        egui::CentralPanel::default().show(ctx, |ui| {
            let (rect, resp) = ui.allocate_exact_size(ui.available_size(), egui::Sense::click_and_drag());
            let p = ui.painter_at(rect);
            p.rect_filled(rect, 0.0, egui::Color32::from_rgb(12, 20, 30));
            let k = self.mm_per_px;
            let to = |x: f32, y: f32| egui::pos2(rect.min.x + x / k, rect.max.y - y / k);
            let snap = self.snap;
            let from = |q: egui::Pos2| [(((q.x - rect.min.x) * k) / snap).round() * snap, (((rect.max.y - q.y) * k) / snap).round() * snap];
            let mut step = snap;
            while step / k < 12.0 { step *= 2.0; }
            let g = egui::Stroke::new(0.6, egui::Color32::from_rgb(28, 46, 66));
            for i in 0..=(rect.width() * k / step) as i32 { let x = to(i as f32 * step, 0.0).x; p.line_segment([egui::pos2(x, rect.min.y), egui::pos2(x, rect.max.y)], g); }
            for i in 0..=(rect.height() * k / step) as i32 { let y = to(0.0, i as f32 * step).y; p.line_segment([egui::pos2(rect.min.x, y), egui::pos2(rect.max.x, y)], g); }
            let draw = |i: &Item, c: egui::Color32| {
                let s = egui::Stroke::new(1.8, c);
                if let Item::Circle { x, y, r } = *i { p.circle_stroke(to(x, y), r / k, s); }
                for [a, b, c, d] in edges(i) { p.line_segment([to(a, b), to(c, d)], s); }
                if self.sizes {
                    let (x, y) = match *i { Item::Line { x1, y1, x2, y2 } => ((x1 + x2) / 2.0, (y1 + y2) / 2.0), Item::Circle { x, y, .. } => (x, y), Item::Rect { x, y, w, h } => (x + w / 2.0, y + h) };
                    p.text(to(x, y) - egui::vec2(0.0, 4.0), egui::Align2::CENTER_BOTTOM, measure(i), egui::FontId::proportional(12.0), GOLD);
                }
            };
            for i in &self.items { draw(i, egui::Color32::from_rgb(92, 235, 198)); }
            if let Some(q) = resp.hover_pos().or(resp.interact_pointer_pos()) { self.cursor = from(q); }
            if let Some(i) = self.start.and_then(|s| make(self.tool, s, self.cursor, self.ortho)) { draw(&i, SAFFRON); }
            if self.tool == Tool::Erase {
                if let Some(q) = resp.interact_pointer_pos().filter(|_| resp.clicked()) {
                    let (x, y) = ((q.x - rect.min.x) * k, (rect.max.y - q.y) * k);
                    if let Some(i) = self.items.iter().rposition(|i| distance(i, x, y) < 8.0 * k) { self.keep(); self.items.remove(i); }
                }
            } else {
                if resp.drag_started() { self.start = ctx.input(|i| i.pointer.press_origin()).map(from); }
                if resp.drag_stopped() {
                    let end = resp.interact_pointer_pos().map(from).unwrap_or(self.cursor);
                    if let Some(i) = self.start.take().and_then(|s| make(self.tool, s, end, self.ortho)) { self.keep(); self.items.push(i); }
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kala_core::serde_json::json;
    #[test]
    fn ai_plan_and_dxf() {
        let mut a = App::new();
        assert!(agent::apply(&mut a, &[json!({"do":"clear"}), json!({"do":"rect","x":0,"y":0,"w":4000,"h":"3000"}), json!({"do":"circle","x":1,"y":2,"r":5})]).starts_with("Done: 3"));
        assert!(agent::apply(&mut a, &[json!({"do":"line","x1":1})]).contains("needs a number"));
        let d = to_dxf(&a.items);
        assert_eq!((d.matches("\nLINE\n").count(), d.matches("\nCIRCLE\n").count()), (4, 1));
        assert!(d.ends_with("0\nEOF\n") && d.lines().count() % 2 == 0); // DXF is pairs of lines
        assert_eq!(measure(&a.items[0]), "4.00 m x 3.00 m");
        assert!(distance(&a.items[0], 2000.0, 10.0) < 11.0 && distance(&a.items[0], 2000.0, 1500.0) > 1000.0);
        assert_eq!(make(Tool::Line, [0.0, 0.0], [100.0, 20.0], true), Some(Item::Line { x1: 0.0, y1: 0.0, x2: 100.0, y2: 0.0 }));
    }
}
