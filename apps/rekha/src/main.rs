#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! Rekha Vector — draw with shapes, save as SVG.
//! FLOW: `nodes` is the drawing. The canvas, the SVG file and the AI all read and change that one list.
use eframe::egui;
use kala_core::{agent, serde_json::Value, *};
use serde::{Deserialize, Serialize};
use std::fmt::Write as _;

const W: f32 = 800.0;
const H: f32 = 540.0;

fn main() -> eframe::Result<()> {
    eframe::run_native("Rekha Vector", default_native_options("Rekha Vector", 1220.0, 760.0), Box::new(|cc| {
        apply_kala_theme(&cc.egui_ctx);
        Ok(Box::new(App::new()))
    }))
}

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize, Debug)]
enum Kind { Rect, Circle, Star, Line, Text }
const KINDS: [(Kind, &str); 5] = [(Kind::Rect, "Rectangle"), (Kind::Circle, "Ellipse"), (Kind::Star, "Star"), (Kind::Line, "Line"), (Kind::Text, "Text")];

#[derive(Clone, Serialize, Deserialize, PartialEq, Debug)]
struct Node { name: String, kind: Kind, x: f32, y: f32, w: f32, h: f32, fill: [u8; 4], stroke: [u8; 4], stroke_w: f32 }

/// Ten points, far and near in turn: a real five-pointed star that fills the shape's box.
fn star(n: &Node) -> Vec<(f32, f32)> {
    (0..10).map(|i| {
        let a = -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::PI / 5.0;
        let k = if i % 2 == 0 { 0.5 } else { 0.2 };
        (n.x + n.w * (0.5 + k * a.cos()), n.y + n.h * (0.5 + k * a.sin()))
    }).collect()
}

fn to_svg(nodes: &[Node], bg: [u8; 4]) -> String {
    let c = |p: [u8; 4]| format!("rgb({},{},{})", p[0], p[1], p[2]);
    let o = |p: [u8; 4]| p[3] as f32 / 255.0;
    let mut s = format!("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {W} {H}\" width=\"{W}\" height=\"{H}\">\n<rect width=\"{W}\" height=\"{H}\" fill=\"{}\"/>\n", c(bg));
    for n in nodes {
        let style = format!("fill=\"{}\" fill-opacity=\"{:.3}\" stroke=\"{}\" stroke-opacity=\"{:.3}\" stroke-width=\"{}\"", c(n.fill), o(n.fill), c(n.stroke), o(n.stroke), n.stroke_w);
        let _ = match n.kind {
            Kind::Rect => writeln!(s, "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" {style}/>", n.x, n.y, n.w, n.h),
            Kind::Circle => writeln!(s, "<ellipse cx=\"{}\" cy=\"{}\" rx=\"{}\" ry=\"{}\" {style}/>", n.x + n.w / 2.0, n.y + n.h / 2.0, n.w / 2.0, n.h / 2.0),
            Kind::Star => writeln!(s, "<polygon points=\"{}\" {style}/>", star(n).iter().map(|p| format!("{:.2},{:.2}", p.0, p.1)).collect::<Vec<_>>().join(" ")),
            Kind::Line => writeln!(s, "<line x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\" {style}/>", n.x, n.y, n.x + n.w, n.y + n.h),
            Kind::Text => writeln!(s, "<text x=\"{}\" y=\"{}\" font-family=\"sans-serif\" font-size=\"{}\" fill=\"{}\" fill-opacity=\"{:.3}\">{}</text>", n.x, n.y + n.h * 0.8, n.h, c(n.fill), o(n.fill), esc(&n.name)),
        };
    }
    s + "</svg>\n"
}

#[derive(Clone, Serialize, Deserialize, PartialEq)]
struct Doc { nodes: Vec<Node>, bg: [u8; 4] }

struct App { doc: Doc, sel: Option<usize>, tool: Kind, history: HistoryStack<Doc>, before: Option<Doc>, lang: Lang, status: String, ai: AiPanel }

fn node(kind: Kind, name: &str, b: [f32; 4], fill: [u8; 4]) -> Node {
    Node { name: name.into(), kind, x: b[0], y: b[1], w: b[2], h: b[3], fill, stroke: [255, 224, 128, 255], stroke_w: 2.0 }
}

impl App {
    fn new() -> Self {
        let nodes = vec![node(Kind::Circle, "Sun", [300.0, 70.0, 200.0, 200.0], [255, 138, 41, 255]), node(Kind::Rect, "Ground", [0.0, 330.0, 800.0, 210.0], [38, 92, 74, 255]), node(Kind::Star, "Star", [90.0, 60.0, 90.0, 90.0], [255, 224, 118, 255]), node(Kind::Text, "Namaste", [285.0, 390.0, 230.0, 60.0], [255, 255, 255, 255])];
        Self { doc: Doc { nodes, bg: [24, 28, 52, 255] }, sel: None, tool: Kind::Rect, history: HistoryStack::new(60), before: None, lang: Lang::English, status: String::new(), ai: AiPanel::default() }
    }
    fn keep(&mut self) {
        self.history.push(self.doc.clone());
    }
}

impl AgentApp for App {
    fn agent_spec(&self) -> &'static str {
        "Canvas is 800 wide, 540 high, (0,0) is top left. Later shapes are on top.\n{\"do\":\"add\",\"shape\":\"rect|circle|star|line|text\",\"name\":\"label, or the words of a text\",\"x\":0,\"y\":0,\"w\":100,\"h\":100,\"fill\":\"#rrggbb\",\"stroke\":\"#rrggbb\",\"stroke_width\":2} (line goes from x,y to x+w,y+h; for text h is the letter size)\n{\"do\":\"edit\",\"index\":0, plus any of name,x,y,w,h,fill,stroke,stroke_width}\n{\"do\":\"delete\",\"index\":0}\n{\"do\":\"background\",\"color\":\"#rrggbb\"}\n{\"do\":\"clear\"}"
    }
    fn agent_state(&self) -> String {
        self.doc.nodes.iter().enumerate().map(|(i, n)| format!("{i}: {:?} \"{}\" x={:.0} y={:.0} w={:.0} h={:.0} fill=#{:02x}{:02x}{:02x}", n.kind, n.name, n.x, n.y, n.w, n.h, n.fill[0], n.fill[1], n.fill[2])).collect::<Vec<_>>().join("\n")
    }
    fn agent_run(&mut self, c: &Value) -> Result<(), String> {
        let pick = |len: usize| agent::num(c, "index").map(|i| i as usize).filter(|i| *i < len).ok_or("there is no shape with that index".to_string());
        let set = |n: &mut Node| {
            for (k, v) in [("x", &mut n.x), ("y", &mut n.y), ("w", &mut n.w), ("h", &mut n.h), ("stroke_width", &mut n.stroke_w)] {
                if let Some(q) = agent::num(c, k) { *v = q; }
            }
            if let Some(q) = agent::color(c, "fill") { n.fill = q; }
            if let Some(q) = agent::color(c, "stroke") { n.stroke = q; }
            if let Some(q) = agent::text(c, "name") { n.name = q; }
            n.stroke_w = n.stroke_w.clamp(0.0, 60.0);
            // only a line may run left or up; other shapes need a real size
            if n.kind != Kind::Line { n.w = n.w.max(1.0); n.h = n.h.max(1.0); }
        };
        match c["do"].as_str() {
            Some("add") => {
                let kind = match c["shape"].as_str() { Some("rect") => Kind::Rect, Some("circle") | Some("ellipse") => Kind::Circle, Some("star") => Kind::Star, Some("line") => Kind::Line, Some("text") => Kind::Text, _ => return Err("\"add\" needs shape rect, circle, star, line or text".into()) };
                let mut n = node(kind, "Shape", [100.0, 100.0, 100.0, 100.0], [244, 196, 101, 255]);
                set(&mut n);
                self.doc.nodes.push(n);
            }
            Some("edit") => { let i = pick(self.doc.nodes.len())?; set(&mut self.doc.nodes[i]); }
            Some("delete") => { let i = pick(self.doc.nodes.len())?; self.doc.nodes.remove(i); self.sel = None; }
            Some("background") => self.doc.bg = agent::color(c, "color").ok_or("\"background\" needs a color like #112233")?,
            Some("clear") => { self.doc.nodes.clear(); self.sel = None; }
            _ => return Err(agent::unknown(c)),
        }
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
                studio_header_badge(ui, "Rekha Vector", tr(l, "Vector drawing", "Vector drawing", ""), GOLD);
                ui.separator();
                if ui.button(tr(l, "New", "Naya", "")).clicked() { self.keep(); self.doc.nodes.clear(); self.sel = None; }
                if ui.button(tr(l, "Open", "Kholo", "")).clicked() {
                    match open_project::<Doc>("rekha") { Some(Ok(d)) => { self.keep(); self.doc = d; self.sel = None; } Some(Err(e)) => self.status = e, None => {} }
                }
                if ui.button(tr(l, "Save", "Save karo", "")).clicked() { if let Some(s) = save_project("drawing", "rekha", &self.doc) { self.status = s; } }
                if ui.button("Export SVG").clicked() {
                    if let Some(p) = pick_save_file("Export SVG", "drawing.svg", "SVG", &["svg"]) {
                        self.status = match std::fs::write(&p, to_svg(&self.doc.nodes, self.doc.bg)) { Ok(()) => format!("Saved {}", p.display()), Err(e) => format!("Could not save: {e}") };
                    }
                }
                undo |= ui.add_enabled(self.history.can_undo(), egui::Button::new("Undo")).clicked();
                redo |= ui.add_enabled(self.history.can_redo(), egui::Button::new("Redo")).clicked();
                self.ai.button(ui);
                lang_selector(ui, &mut self.lang);
                status_line(ui, &self.status);
            });
            ui.add_space(4.0);
        });
        if undo { if let Some(d) = self.history.undo(self.doc.clone()) { self.doc = d; } }
        if redo { if let Some(d) = self.history.redo(self.doc.clone()) { self.doc = d; } }
        self.sel = self.sel.filter(|i| *i < self.doc.nodes.len());

        let mut ai = std::mem::take(&mut self.ai);
        ai.show(ctx, self);
        self.ai = ai;

        egui::SidePanel::left("left").exact_width(230.0).resizable(false).show(ctx, |ui| {
            ui.add_space(6.0);
            ui.heading(tr(l, "Shapes", "Shapes", ""));
            for (k, name) in KINDS { ui.selectable_value(&mut self.tool, k, name); }
            if ui.button(tr(l, "Add shape", "Shape jodo", "")).clicked() {
                self.keep();
                let k = self.doc.nodes.len() as f32 * 17.0 % 200.0;
                let name = if self.tool == Kind::Text { "Text" } else { KINDS.iter().find(|q| q.0 == self.tool).map(|q| q.1).unwrap_or("Shape") };
                self.doc.nodes.push(node(self.tool, name, [140.0 + k, 120.0 + k, 130.0, if self.tool == Kind::Text { 48.0 } else { 110.0 }], [244, 196, 101, 255]));
                self.sel = Some(self.doc.nodes.len() - 1);
            }
            ui.horizontal(|ui| { ui.label(tr(l, "Background", "Background", "")); ui.color_edit_button_srgba_unmultiplied(&mut self.doc.bg); });
            ui.separator();
            egui::ScrollArea::vertical().id_salt("list").max_height(170.0).show(ui, |ui| {
                for i in (0..self.doc.nodes.len()).rev() {
                    if ui.selectable_label(Some(i) == self.sel, format!("{} {}", i + 1, self.doc.nodes[i].name)).clicked() { self.sel = Some(i); }
                }
            });
            ui.separator();
            if let Some(i) = self.sel {
                let snapshot = self.doc.clone();
                let n = &mut self.doc.nodes[i];
                ui.text_edit_singleline(&mut n.name);
                egui::Grid::new("props").num_columns(2).show(ui, |ui| {
                    for (t, v) in [("X", &mut n.x), ("Y", &mut n.y), (tr(l, "Width", "Chaudai", ""), &mut n.w), (tr(l, "Height", "Unchai", ""), &mut n.h)] { ui.label(t); ui.add(egui::DragValue::new(v).speed(1.0)); ui.end_row(); }
                    ui.label(tr(l, "Outline", "Outline", "")); ui.add(egui::DragValue::new(&mut n.stroke_w).range(0.0..=60.0).speed(0.2)); ui.end_row();
                    ui.label(tr(l, "Fill colour", "Andar ka rang", "")); ui.color_edit_button_srgba_unmultiplied(&mut n.fill); ui.end_row();
                    ui.label(tr(l, "Line colour", "Line ka rang", "")); ui.color_edit_button_srgba_unmultiplied(&mut n.stroke); ui.end_row();
                });
                // one Undo step per finished change, not one per frame of dragging a value
                if self.doc != snapshot && self.before.is_none() { self.before = Some(snapshot); }
                ui.horizontal(|ui| {
                    if ui.add_enabled(i + 1 < self.doc.nodes.len(), egui::Button::new(tr(l, "Forward", "Upar", ""))).clicked() { self.keep(); self.doc.nodes.swap(i, i + 1); self.sel = Some(i + 1); }
                    if ui.add_enabled(i > 0, egui::Button::new(tr(l, "Back", "Neeche", ""))).clicked() { self.keep(); self.doc.nodes.swap(i, i - 1); self.sel = Some(i - 1); }
                    del |= ui.button(tr(l, "Delete", "Hatao", "")).clicked();
                });
            } else { ui.label(egui::RichText::new(tr(l, "Click a shape to change it.", "Shape par click karke badlo.", "")).color(TEXT_MUTED)); }
        });
        if del { if let Some(i) = self.sel.take() { self.keep(); self.doc.nodes.remove(i); } }

        egui::CentralPanel::default().show(ctx, |ui| {
            let space = ui.available_size();
            let k = (space.x / W).min(space.y / H).max(0.1); // the whole page always fits, and matches the SVG
            let (rect, resp) = ui.allocate_exact_size(egui::vec2(W, H) * k, egui::Sense::click_and_drag());
            let p = ui.painter_at(rect);
            let col = |c: [u8; 4]| egui::Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3]);
            let at = |x: f32, y: f32| rect.min + egui::vec2(x, y) * k;
            p.rect_filled(rect, 0.0, col(self.doc.bg));
            for n in &self.doc.nodes {
                let (f, s) = (col(n.fill), egui::Stroke::new(n.stroke_w * k, col(n.stroke)));
                let b = egui::Rect::from_two_pos(at(n.x, n.y), at(n.x + n.w, n.y + n.h));
                match n.kind {
                    Kind::Rect => { p.rect(b, 0.0, f, s); }
                    Kind::Circle => { let (c, r) = (b.center(), b.size() / 2.0); p.add(egui::Shape::convex_polygon((0..128).map(|i| { let a = i as f32 / 128.0 * std::f32::consts::TAU; c + egui::vec2(r.x * a.cos(), r.y * a.sin()) }).collect(), f, s)); }
                    Kind::Star => {
                        let q: Vec<_> = star(n).iter().map(|a| at(a.0, a.1)).collect();
                        // a star is not convex, so it is filled as triangles around its middle (one mesh = no seams)
                        let mut m = egui::Mesh::default();
                        m.colored_vertex(b.center(), f);
                        for v in &q { m.colored_vertex(*v, f); }
                        for i in 0..10u32 { m.add_triangle(0, 1 + i, 1 + (i + 1) % 10); }
                        p.add(egui::Shape::mesh(m));
                        p.add(egui::Shape::closed_line(q, s));
                    }
                    Kind::Line => { p.line_segment([at(n.x, n.y), at(n.x + n.w, n.y + n.h)], s); }
                    Kind::Text => { p.text(b.left_top(), egui::Align2::LEFT_TOP, &n.name, egui::FontId::proportional((n.h * k).clamp(1.0, 400.0)), f); }
                }
            }
            if let Some(n) = self.sel.map(|i| &self.doc.nodes[i]) { p.rect_stroke(egui::Rect::from_two_pos(at(n.x, n.y), at(n.x + n.w, n.y + n.h)).expand(3.0), 0.0, egui::Stroke::new(1.5, GOLD)); }
            if resp.clicked() || resp.drag_started() {
                if let Some(q) = ctx.input(|i| i.pointer.press_origin()).or(resp.interact_pointer_pos()) {
                    let q = (q - rect.min) / k;
                    self.sel = self.doc.nodes.iter().rposition(|n| egui::Rect::from_two_pos(egui::pos2(n.x, n.y), egui::pos2(n.x + n.w, n.y + n.h)).expand(5.0).contains(q.to_pos2()));
                    if resp.drag_started() && self.sel.is_some() { self.keep(); }
                }
            }
            if resp.dragged() { if let Some(i) = self.sel { let d = resp.drag_delta() / k; self.doc.nodes[i].x += d.x; self.doc.nodes[i].y += d.y; } }
        });
        if self.before.is_some() && !ctx.input(|i| i.pointer.any_down()) && !typing { if let Some(b) = self.before.take() { self.history.push(b); } }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kala_core::serde_json::json;
    #[test]
    fn ai_draws_and_svg_is_right() {
        let mut a = App::new();
        let m = agent::apply(&mut a, &[json!({"do":"clear"}), json!({"do":"add","shape":"star","x":0,"y":0,"w":100,"h":100,"fill":"#ff0000"}), json!({"do":"add","shape":"text","name":"<b>&","h":40}), json!({"do":"edit","index":9})]);
        assert!(m.starts_with("3 done, 1 skipped"), "{m}");
        a.doc.nodes[0].fill[3] = 128;
        let s = to_svg(&a.doc.nodes, a.doc.bg);
        assert!(s.contains("50.00,0.00") && s.contains("fill-opacity=\"0.502\"") && s.contains("&lt;b&gt;&amp;"), "{s}");
        assert_eq!(star(&a.doc.nodes[0]).len(), 10);
    }
}
