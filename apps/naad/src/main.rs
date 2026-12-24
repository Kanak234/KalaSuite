#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! Naad Beats — a 16-step loop maker with synthesised Indian-style sounds.
//! FLOW: steps + sliders -> `render` makes the samples -> Play (Windows sound) or a WAV file.
use eframe::egui;
use kala_core::{agent, serde_json::Value, *};
use serde::{Deserialize, Serialize};
use std::f32::consts::TAU;

const STEPS: usize = 16;
const RATE: usize = 44100;

fn main() -> eframe::Result<()> {
    eframe::run_native("Naad Beats", default_native_options("Naad Beats", 1220.0, 740.0), Box::new(|cc| {
        apply_kala_theme(&cc.egui_ctx);
        Ok(Box::new(App::new()))
    }))
}

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize, Debug)]
enum Sound { Pluck, Drone, Drum, Click }
const SOUNDS: [(Sound, &str); 4] = [(Sound::Pluck, "Pluck"), (Sound::Drone, "Drone"), (Sound::Drum, "Drum"), (Sound::Click, "Click")];

#[derive(Clone, Serialize, Deserialize, PartialEq, Debug)]
struct Track { name: String, sound: Sound, hz: f32, gain: f32, steps: [bool; STEPS] }
#[derive(Clone, Serialize, Deserialize, PartialEq)]
struct Song { bpm: f32, echo: f32, tracks: Vec<Track> }

fn steps(s: &str) -> [bool; STEPS] {
    let mut o = [false; STEPS];
    for (i, c) in s.chars().filter(|c| !c.is_whitespace() && *c != '|').take(STEPS).enumerate() { o[i] = matches!(c, 'x' | 'X' | '1'); }
    o
}

/// One loop as samples. Notes and echo that pass the end wrap to the start, so the loop has no gap.
fn render(s: &Song) -> Vec<f32> {
    let step = (RATE as f32 * 60.0 / s.bpm.clamp(40.0, 240.0) / 4.0) as usize;
    let total = step * STEPS;
    let mut mix = vec![0.0f32; total];
    for t in &s.tracks {
        let hz = t.hz.clamp(20.0, 4000.0);
        let secs = match t.sound { Sound::Drone => 1.2, Sound::Pluck => 0.7, Sound::Drum => 0.35, Sound::Click => 0.06 };
        let n = (RATE as f32 * secs) as usize;
        // the note is made once, then added at every active step
        let note: Vec<f32> = (0..n).map(|i| {
            let x = i as f32 / RATE as f32;
            let end = ((n - i) as f32 / 400.0).min(1.0); // short fade, so a note never ends with a click
            end * (x * 400.0).min(1.0) * match t.sound {
                Sound::Drone => (-x * 1.8).exp() * (1..=6).map(|k| (TAU * hz * k as f32 * x * (1.0 + k as f32 * 0.0004)).sin() / k as f32).sum::<f32>() * 0.5,
                Sound::Pluck => (1..=5).map(|k| (-x * (3.0 + 2.5 * k as f32)).exp() * (TAU * hz * k as f32 * x).sin() / k as f32).sum::<f32>() * 0.8,
                Sound::Drum => { let f = hz * x + hz * 0.05 * (1.0 - (-x * 30.0).exp()); (-x * 11.0).exp() * (TAU * f).sin() * 1.2 }
                Sound::Click => (-x * 90.0).exp() * ((i as u32).wrapping_mul(1103515245).wrapping_add(12345) >> 16 & 0x7fff) as f32 / 16384.0 - (-x * 90.0).exp(),
            }
        }).collect();
        for (i, _) in t.steps.iter().enumerate().filter(|(_, on)| **on) {
            for (j, v) in note.iter().enumerate() { mix[(i * step + j) % total] += v * t.gain * 0.45; }
        }
    }
    let delay = step * 3;
    if s.echo > 0.01 {
        let dry = mix.clone();
        for k in 1..=4usize { let g = s.echo.min(0.7).powi(k as i32); for i in 0..total { mix[(i + delay * k) % total] += dry[i] * g; } }
    }
    // soft limit: loud parts are rounded, not cut
    mix.iter().map(|v| v.tanh() * 0.95).collect()
}

fn wav(samples: &[f32], times: usize) -> Result<Vec<u8>, String> {
    let spec = hound::WavSpec { channels: 1, sample_rate: RATE as u32, bits_per_sample: 16, sample_format: hound::SampleFormat::Int };
    let mut buf = std::io::Cursor::new(Vec::new());
    let mut w = hound::WavWriter::new(&mut buf, spec).map_err(|e| e.to_string())?;
    for _ in 0..times { for s in samples { w.write_sample((s * 32767.0) as i16).map_err(|e| e.to_string())?; } }
    w.finalize().map_err(|e| e.to_string())?;
    Ok(buf.into_inner())
}

/// Sound output without shipping an audio library: Windows plays through winmm.dll,
/// macOS and Linux hand the WAV to the system player (afplay; paplay, pw-play or aplay).
#[cfg(windows)]
struct Player { data: Vec<u8> }
#[cfg(windows)]
impl Player {
    fn call(p: *const u8, flags: u32) -> bool {
        #[link(name = "winmm")]
        extern "system" { fn PlaySoundW(name: *const u16, module: *const core::ffi::c_void, flags: u32) -> i32; }
        // SAFETY: `p` is null (stop) or points to a whole WAV owned by self.data; play() stops the old sound before it replaces that data.
        unsafe { PlaySoundW(p as *const u16, core::ptr::null(), flags) != 0 }
    }
    fn new() -> Self { Self { data: vec![] } }
    fn stop(&mut self) { Self::call(core::ptr::null(), 0); self.data.clear(); }
    fn play(&mut self, data: Vec<u8>) -> bool {
        self.stop();
        self.data = data;
        // ASYNC 1 | NODEFAULT 2 | MEMORY 4 | LOOP 8
        Self::call(self.data.as_ptr(), 1 | 2 | 4 | 8)
    }
}

/// WHY: PlaySoundW exists only on Windows, so elsewhere the loop used to be silent.
/// FLOW: play() writes a private temp WAV -> a child player process plays it -> stop() ends the child
/// and removes the file. The WAV holds the loop many times over, so it repeats without a gap.
#[cfg(not(windows))]
struct Player { child: Option<std::process::Child>, file: std::path::PathBuf }
#[cfg(not(windows))]
impl Player {
    fn new() -> Self { Self { child: None, file: std::env::temp_dir().join(format!("naad-beats-{}.wav", std::process::id())) } }
    fn stop(&mut self) {
        if let Some(mut c) = self.child.take() { let _ = c.kill(); let _ = c.wait(); }
        let _ = std::fs::remove_file(&self.file);
    }
    fn play(&mut self, data: Vec<u8>) -> bool {
        self.stop();
        if std::fs::write(&self.file, data).is_err() { return false; }
        for tool in ["afplay", "paplay", "pw-play", "aplay"] {
            let run = std::process::Command::new(tool).arg(&self.file)
                .stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn();
            if let Ok(c) = run { self.child = Some(c); return true; }
        }
        false
    }
}
impl Drop for Player { fn drop(&mut self) { self.stop(); } }

struct App { song: Song, samples: Vec<f32>, playing: Option<std::time::Instant>, dirty: bool, player: Player, loops: usize, history: HistoryStack<Song>, before: Option<Song>, lang: Lang, status: String, ai: AiPanel }

impl App {
    fn new() -> Self {
        let t = |n: &str, sound, hz, gain, s: &str| Track { name: n.into(), sound, hz, gain, steps: steps(s) };
        let song = Song { bpm: 96.0, echo: 0.2, tracks: vec![t("Tanpura Sa", Sound::Drone, 130.8, 0.5, "x.......x......."), t("Sitar Sa", Sound::Pluck, 261.6, 0.5, "x..x..x...x....."), t("Sitar Ga", Sound::Pluck, 327.0, 0.45, "..x.....x....x.."), t("Sitar Pa", Sound::Pluck, 392.4, 0.45, ".....x......x..x"), t("Tabla low", Sound::Drum, 82.0, 0.9, "x..x..x.x..x..x."), t("Tabla high", Sound::Drum, 310.0, 0.45, ".x..x..x.x..x.xx"), t("Manjira", Sound::Click, 1000.0, 0.35, "x...x...x...x...")] };
        let samples = render(&song);
        Self { song, samples, playing: None, dirty: false, player: Player::new(), loops: 4, history: HistoryStack::new(60), before: None, lang: Lang::English, status: String::new(), ai: AiPanel::default() }
    }
    fn start(&mut self) {
        // Windows repeats one loop by itself; other players stop at the end of the file, so they get a long one.
        match wav(&self.samples, if cfg!(windows) { 1 } else { 200 }) {
            Ok(w) => {
                let on = self.player.play(w);
                self.playing = on.then(std::time::Instant::now);
                if !on { self.status = "This PC has no sound output ready.".into(); }
            }
            Err(e) => self.status = e,
        }
    }
}

impl AgentApp for App {
    fn agent_spec(&self) -> &'static str {
        "A loop has 16 steps. In \"steps\", x plays and . is silent, for example \"x...x...x...x...\".\n{\"do\":\"set_bpm\",\"value\":100} (60-180)\n{\"do\":\"set_echo\",\"value\":0.2} (0-0.6)\n{\"do\":\"add_track\",\"name\":\"Sitar Sa\",\"sound\":\"pluck|drone|drum|click\",\"hz\":261.6,\"gain\":0.5,\"steps\":\"x.......x.......\"}\n{\"do\":\"edit_track\",\"index\":0, plus any of name,sound,hz,gain,steps}\n{\"do\":\"delete_track\",\"index\":0}\n{\"do\":\"clear\"} removes all tracks"
    }
    fn agent_state(&self) -> String {
        let mut o = format!("bpm {} echo {}", self.song.bpm, self.song.echo);
        for (i, t) in self.song.tracks.iter().enumerate() { o += &format!("\n{i}: {} {:?} {}Hz gain {} steps {}", t.name, t.sound, t.hz, t.gain, t.steps.iter().map(|b| if *b { 'x' } else { '.' }).collect::<String>()); }
        o
    }
    fn agent_run(&mut self, c: &Value) -> Result<(), String> {
        let set = |t: &mut Track| {
            if let Some(v) = agent::text(c, "name") { t.name = v; }
            if let Some(v) = agent::num(c, "hz") { t.hz = v.clamp(20.0, 4000.0); }
            if let Some(v) = agent::num(c, "gain") { t.gain = v.clamp(0.0, 1.0); }
            if let Some(v) = agent::text(c, "steps") { t.steps = steps(&v); }
            if let Some((s, _)) = c["sound"].as_str().and_then(|v| SOUNDS.iter().find(|s| s.1.eq_ignore_ascii_case(v))) { t.sound = *s; }
        };
        let i = agent::num(c, "index").unwrap_or(-1.0);
        let there = i >= 0.0 && (i as usize) < self.song.tracks.len();
        match c["do"].as_str() {
            Some("set_bpm") => self.song.bpm = agent::need(c, "value")?.clamp(60.0, 180.0),
            Some("set_echo") => self.song.echo = agent::need(c, "value")?.clamp(0.0, 0.6),
            Some("add_track") if self.song.tracks.len() >= 24 => return Err("a song can have 24 tracks".into()),
            Some("add_track") => { let mut t = Track { name: "Track".into(), sound: Sound::Pluck, hz: 261.6, gain: 0.5, steps: [false; STEPS] }; set(&mut t); self.song.tracks.push(t); }
            Some("edit_track") if there => set(&mut self.song.tracks[i as usize]),
            Some("delete_track") if there => { self.song.tracks.remove(i as usize); }
            Some("edit_track" | "delete_track") => return Err("there is no track with that index".into()),
            Some("clear") => self.song.tracks.clear(),
            _ => return Err(agent::unknown(c)),
        }
        self.dirty = true;
        Ok(())
    }
    fn agent_checkpoint(&mut self) { self.history.push(self.song.clone()); }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _f: &mut eframe::Frame) {
        let l = self.lang;
        let free = ctx.memory(|m| m.focused().is_none());
        let mut toggle = free && ctx.input(|i| i.key_pressed(egui::Key::Space));
        let old = self.song.clone();
        let (mut undo, mut redo, mut loaded) = (false, false, false);
        egui::TopBottomPanel::top("top").show(ctx, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                studio_header_badge(ui, "Naad Beats", tr(l, "Loop maker", "Loop banao", ""), GOLD);
                ui.separator();
                toggle |= ui.button(egui::RichText::new(if self.playing.is_some() { tr(l, "Stop", "Roko", "") } else { tr(l, "Play", "Bajao", "") }).color(SAFFRON)).clicked();
                if ui.button(tr(l, "Open", "Kholo", "")).clicked() { match open_project("naad") { Some(Ok(s)) => { self.history.push(self.song.clone()); self.song = s; loaded = true; } Some(Err(e)) => self.status = e, None => {} } }
                if ui.button(tr(l, "Save", "Save karo", "")).clicked() { if let Some(s) = save_project("loop", "naad", &self.song) { self.status = s; } }
                if ui.button("Export WAV").clicked() {
                    if let Some(p) = pick_save_file("Export WAV", "loop.wav", "WAV", &["wav"]) {
                        self.status = match wav(&render(&self.song), self.loops).and_then(|w| std::fs::write(&p, w).map_err(|e| e.to_string())) { Ok(()) => format!("Saved {}", p.display()), Err(e) => format!("Could not save: {e}") };
                    }
                }
                ui.add(egui::DragValue::new(&mut self.loops).range(1..=64).prefix("x "));
                undo = ui.add_enabled(self.history.can_undo(), egui::Button::new("Undo")).clicked();
                redo = ui.add_enabled(self.history.can_redo(), egui::Button::new("Redo")).clicked();
                self.ai.button(ui);
                lang_selector(ui, &mut self.lang);
                status_line(ui, &self.status);
            });
            ui.horizontal(|ui| {
                ui.label(tr(l, "Speed", "Speed", ""));
                ui.add(egui::Slider::new(&mut self.song.bpm, 60.0..=180.0).suffix(" bpm").fixed_decimals(0));
                ui.label("Echo");
                ui.add(egui::Slider::new(&mut self.song.echo, 0.0..=0.6).fixed_decimals(2));
            });
            ui.add_space(4.0);
        });
        let mut ai = std::mem::take(&mut self.ai);
        ai.show(ctx, self);
        self.ai = ai;

        let loop_len = self.samples.len() as f32 / RATE as f32;
        let pos = self.playing.map(|t| (t.elapsed().as_secs_f32() % loop_len) / loop_len);
        egui::TopBottomPanel::bottom("wave").exact_height(120.0).show(ctx, |ui| {
            let (r, _) = ui.allocate_exact_size(ui.available_size(), egui::Sense::hover());
            let p = ui.painter_at(r);
            let n = r.width().max(1.0) as usize;
            let step = (self.samples.len() / n).max(1);
            for x in 0..n {
                let a = self.samples[(x * step).min(self.samples.len())..((x + 1) * step).min(self.samples.len())].iter().fold(0.0f32, |m, v| m.max(v.abs())) * r.height() * 0.48;
                let q = r.min.x + x as f32;
                p.line_segment([egui::pos2(q, r.center().y - a), egui::pos2(q, r.center().y + a)], egui::Stroke::new(1.0, SAFFRON));
            }
            if let Some(f) = pos { let x = r.min.x + r.width() * f; p.line_segment([egui::pos2(x, r.min.y), egui::pos2(x, r.max.y)], egui::Stroke::new(2.0, GOLD)); }
        });
        egui::CentralPanel::default().show(ctx, |ui| {
            let now = pos.map(|f| (f * STEPS as f32) as usize);
            let mut gone = None;
            egui::ScrollArea::both().show(ui, |ui| {
                for (ti, t) in self.song.tracks.iter_mut().enumerate() {
                    ui.horizontal(|ui| {
                        ui.add_sized([110.0, 24.0], egui::TextEdit::singleline(&mut t.name));
                        egui::ComboBox::from_id_salt(("sound", ti)).width(70.0).selected_text(SOUNDS.iter().find(|s| s.0 == t.sound).map(|s| s.1).unwrap_or("")).show_ui(ui, |ui| { for (s, n) in SOUNDS { ui.selectable_value(&mut t.sound, s, n); } });
                        ui.add_sized([68.0, 24.0], egui::DragValue::new(&mut t.hz).range(20.0..=4000.0).suffix(" Hz").max_decimals(1));
                        ui.spacing_mut().slider_width = 60.0;
                        ui.add(egui::Slider::new(&mut t.gain, 0.0..=1.0).show_value(false)).on_hover_text("Volume");
                        ui.spacing_mut().item_spacing.x = 4.0;
                        for (i, on) in t.steps.iter_mut().enumerate() {
                            let (r, resp) = ui.allocate_exact_size(egui::vec2(27.0, 30.0), egui::Sense::click());
                            let c = if *on { SAFFRON } else if (i / 4) % 2 == 0 { egui::Color32::from_rgb(52, 46, 66) } else { egui::Color32::from_rgb(38, 34, 48) };
                            ui.painter().rect(r, 4.0, c, if now == Some(i) { egui::Stroke::new(2.0, GOLD) } else { egui::Stroke::NONE });
                            if resp.clicked() { *on = !*on; }
                        }
                        if ui.small_button("x").on_hover_text("Delete track").clicked() { gone = Some(ti); }
                    });
                }
                if self.song.tracks.len() < 24 && ui.button(tr(l, "+ Track", "+ Track", "")).clicked() { self.song.tracks.push(Track { name: "Track".into(), sound: Sound::Pluck, hz: 261.6, gain: 0.5, steps: [false; STEPS] }); }
            });
            if let Some(i) = gone { self.song.tracks.remove(i); }
        });
        if old != self.song && !loaded && !self.dirty && self.before.is_none() { self.before = Some(old.clone()); }
        if undo { if let Some(s) = self.history.undo(self.song.clone()) { self.song = s; } }
        if redo { if let Some(s) = self.history.redo(self.song.clone()) { self.song = s; } }
        self.dirty |= old != self.song;
        // The sound is made again when the mouse is released: during a drag it would stutter.
        if self.dirty && !ctx.input(|i| i.pointer.any_down()) {
            if let Some(b) = self.before.take() { self.history.push(b); }
            self.samples = render(&self.song);
            self.dirty = false;
            if self.playing.is_some() { self.start(); }
        }
        if toggle { if self.playing.take().is_some() { self.player.stop(); } else { self.start(); } }
        if self.playing.is_some() { ctx.request_repaint(); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kala_core::serde_json::json;
    #[test]
    fn loop_is_clean_and_ai_can_edit() {
        let mut a = App::new();
        let step = (RATE as f32 * 60.0 / 96.0 / 4.0) as usize;
        assert_eq!(a.samples.len(), step * 16);
        assert!(a.samples.iter().all(|s| s.is_finite() && s.abs() <= 0.95));
        assert!(a.samples.iter().fold(0.0f32, |m, v| m.max(v.abs())) > 0.2);
        let w = wav(&a.samples, 2).unwrap();
        assert_eq!((&w[0..4], w.len()), (&b"RIFF"[..], 44 + a.samples.len() * 4));
        let m = agent::apply(&mut a, &[json!({"do":"clear"}), json!({"do":"set_bpm","value":999}), json!({"do":"add_track","sound":"drum","steps":"x..x"}), json!({"do":"edit_track","index":-1})]);
        assert!(m.starts_with("3 done, 1 skipped") && a.song.bpm == 180.0 && a.song.tracks[0].steps[3] && a.song.tracks[0].sound == Sound::Drum, "{m}");
        a.song.tracks.clear();
        assert!(render(&a.song).iter().all(|s| *s == 0.0));
    }
}
