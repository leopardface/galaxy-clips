use super::*;
use egui::{self as eg, Color32 as Color};
use std::{
    io::Read,
    process::{Child, Stdio},
    sync::mpsc::{self, Receiver},
    thread,
    time::Instant,
};
fn preview_size(path: &Path, max: usize) -> Option<[usize; 2]> {
    let out = command("ffprobe")
        .args(["-v", "error", "-select_streams", "v:0", "-show_entries", "stream=width,height:stream_side_data=rotation", "-of", "json"])
        .arg(path).output().ok()?;
    if !out.status.success() { return None; }
    let data: serde_json::Value = serde_json::from_slice(&out.stdout).ok()?;
    let stream = &data["streams"][0];
    let mut w = stream["width"].as_u64()? as usize;
    let mut h = stream["height"].as_u64()? as usize;
    if w == 0 || h == 0 || max == 0 { return None; }
    if stream["side_data_list"].as_array().is_some_and(|items| items.iter().any(|v| v["rotation"].as_i64().is_some_and(|r| r.rem_euclid(180) == 90))) {
        std::mem::swap(&mut w, &mut h);
    }
    let ratio = (max as f64 / w.max(h) as f64).min(1.);
    Some([((w as f64 * ratio).round() as usize).max(1), ((h as f64 * ratio).round() as usize).max(1)])
}
const RATE: f64 = 30.;
const ACCENT: Color = Color::from_rgb(222, 37, 66);
const SAMPLES: usize = 12;
fn stamp_time(seconds: f64) -> String {
    let centis = (seconds.max(0.) * 100.).round() as u64;
    format!(
        "{:02}:{:02}.{:02}",
        centis / 6000,
        centis / 100 % 60,
        centis % 100
    )
}
fn sample(path: &Path, time: f64) -> Option<eg::ColorImage> {
    let result = command("ffmpeg")
        .args([
            "-v",
            "error",
            "-nostdin",
            "-threads",
            "2",
            "-ss",
            &time.to_string(),
            "-i",
        ])
        .arg(path)
        .args([
            "-an",
            "-frames:v",
            "1",
            "-vf",
            "scale=256:144:force_original_aspect_ratio=decrease,pad=256:144:(ow-iw)/2:(oh-ih)/2",
            "-pix_fmt",
            "rgba",
            "-f",
            "rawvideo",
            "pipe:1",
        ])
        .output()
        .ok()?;
    if !result.status.success() || result.stdout.len() != 256 * 144 * 4 {
        return None;
    }
    Some(eg::ColorImage::from_rgba_unmultiplied(
        [256, 144],
        &result.stdout,
    ))
}
#[derive(Default)]
pub struct Player {
    pub item: Option<Item>,
    pub range: [f64; 2],
    pub edit: editor::Edit,
    length: f64,
    position: f64,
    base: f64,
    clock: Option<Instant>,
    playing: bool,
    texture: Option<eg::TextureHandle>,
    frames: Option<Receiver<Vec<u8>>>,
    number: u64,
    frame_size: [usize; 2],
    video: Option<Child>,
    audio: Option<Child>,
    volume: u32,
    zoom: f32,
    pan: eg::Vec2,
    handle: Option<usize>,
    pub fullscreen: bool,
    issue: String,
    editing: bool,
    options: bool,
    looping: bool,
    muted: bool,
    resume: bool,
    last_input: f64,
    samples: Option<Receiver<(usize, Option<eg::ColorImage>)>>,
    strip: Vec<Option<eg::TextureHandle>>,
}
impl Drop for Player {
    fn drop(&mut self) {
        self.stop()
    }
}
pub enum Action {
    Close,
    Save(bool),
    None,
}
impl Player {
    pub fn open(&mut self, ctx: &eg::Context, item: Item, secs: f64, play: bool) {
        *self = Self::default();
        self.volume = 80;
        self.zoom = 1.;
        let photo = item.tab == 3;
        if photo {
            match image::open(&item.path) {
                Ok(img) => {
                    let max = ctx.input(|i| i.max_texture_side) as u32;
                    let img = if img.width() > max || img.height() > max {
                        img.thumbnail(max, max)
                    } else {
                        img
                    };
                    let buf = img.to_rgba8();
                    self.texture = Some(ctx.load_texture(
                        "photo",
                        eg::ColorImage::from_rgba_unmultiplied(
                            [buf.width() as usize, buf.height() as usize],
                            &buf,
                        ),
                        Default::default(),
                    ));
                }
                Err(e) => self.issue = err(e),
            }
        } else {
            self.length = if secs > 0. {
                secs
            } else {
                duration(&item.path)
            };
            self.range = [0., self.length];
            self.frame_size = preview_size(&item.path, ctx.input(|i| i.max_texture_side) as usize).unwrap_or([1280, 720]);
        }
        self.item = Some(item);
        if !photo {
            self.editing = !play;
            self.seek(0., play)
        }
    }
    fn stop(&mut self) {
        self.frames = None;
        self.clock = None;
        self.playing = false;
        for child in [&mut self.audio, &mut self.video] {
            if let Some(mut p) = child.take() {
                let _ = p.kill();
                let _ = p.wait();
            }
        }
    }
    fn seek(&mut self, pos: f64, play: bool) {
        self.stop();
        self.issue.clear();
        if self.length <= 0. {
            self.issue = "Could not read this clip. Refresh after recording stops.".into();
            return;
        }
        self.base = pos.clamp(0., (self.length - 0.035).max(0.));
        self.position = self.base;
        self.number = 0;
        let [w, h] = self.frame_size;
        let filter = format!("fps=30,scale={w}:{h},setsar=1");
        let mut cmd = command("ffmpeg");
        cmd.args(["-v","error","-nostdin","-ss",&self.base.to_string(),"-i"]).arg(&self.item.as_ref().unwrap().path)
 .args(["-an","-vf",&filter,"-pix_fmt","rgba","-f","rawvideo"]);
        if !play {
            cmd.args(["-frames:v", "1"]);
        }
        let result = cmd.arg("pipe:1").stdout(Stdio::piped()).spawn();
        match result {
            Ok(mut child) => {
                let mut out = child.stdout.take().unwrap();
                let (tx, rx) = mpsc::sync_channel(2);
                thread::spawn(move || loop {
                    let mut bytes = vec![0; w * h * 4];
                    if out.read_exact(&mut bytes).is_err() || tx.send(bytes).is_err() {
                        break;
                    }
                });
                self.video = Some(child);
                self.frames = Some(rx);
                self.playing = play
            }
            Err(e) => self.issue = err(e),
        }
    }
    fn tick(&mut self, ctx: &eg::Context) {
        if self.frames.is_none() {
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(12));
        let mut last = None;
        let want = self
            .clock
            .map(|s| (s.elapsed().as_secs_f64() * RATE) as u64)
            .unwrap_or(0);
        while self.number <= want {
            match self.frames.as_ref().unwrap().try_recv() {
                Ok(buf) => {
                    last = Some(buf);
                    self.number += 1
                }
                Err(mpsc::TryRecvError::Empty) => break,
                Err(_) => {
                    if self.number == 0 {
                        self.issue = "No preview frame. Try seeking earlier.".into()
                    }
                    let repeat = self.looping && self.playing && self.number > 0;
                    self.stop();
                    if repeat {
                        self.seek(self.range[0], true);
                        return;
                    }
                    break;
                }
            }
        }
        if let Some(bytes) = last {
            let im = eg::ColorImage::from_rgba_unmultiplied(self.frame_size, &bytes);
            if let Some(t) = self.texture.as_mut() {
                t.set(im, Default::default())
            } else {
                self.texture = Some(ctx.load_texture("preview", im, Default::default()))
            }
            if !self.playing {
                self.stop();
                return;
            }
            if self.clock.is_none() {
                self.clock = Some(Instant::now());
                self.audio_start();
            }
        }
        if let Some(t) = self.clock {
            self.position = self.base + t.elapsed().as_secs_f64();
            if self.position >= self.range[1] {
                self.stop();
                self.seek(self.range[0], self.looping);
            }
        }
    }
    fn audio_start(&mut self) {
        if let Some(mut p) = self.audio.take() {
            let _ = p.kill();
            let _ = p.wait();
        }
        if self.playing && self.clock.is_some() && !self.muted && self.volume > 0 {
            self.audio = command("ffplay")
                .args([
                    "-nodisp",
                    "-autoexit",
                    "-loglevel",
                    "error",
                    "-ss",
                    &self.position.to_string(),
                    "-t",
                    &(self.range[1] - self.position).max(0.02).to_string(),
                    "-volume",
                    &self.volume.to_string(),
                ])
                .arg(&self.item.as_ref().unwrap().path)
                .spawn()
                .ok();
        }
    }
    fn start_strip(&mut self, ctx: &eg::Context) {
        if !self.strip.is_empty() || self.length <= 0. {
            return;
        }
        let path = self.item.as_ref().unwrap().path.clone();
        let len = self.length;
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        self.samples = Some(rx);
        self.strip = (0..SAMPLES).map(|_| None).collect();
        // Seeking separately bounds decoder work even on a multi-hour session.
        thread::spawn(move || {
            for n in 0..SAMPLES {
                let time = (n as f64 + 0.5) * len / SAMPLES as f64;
                let img = sample(&path, time);
                if tx.send((n, img)).is_err() {
                    break;
                }
                ctx.request_repaint();
            }
        });
    }
    fn load_samples(&mut self, ctx: &eg::Context) {
        if let Some(rx) = &self.samples {
            while let Ok((n, maybe_frame)) = rx.try_recv() {
                if let Some(img) = maybe_frame {
                    self.strip[n] =
                        Some(ctx.load_texture(format!("filmstrip-{n}"), img, Default::default()));
                }
            }
        }
    }
    fn nearest(&self, t: f64) -> Option<&eg::TextureHandle> {
        let idx = (t / self.length.max(0.01) * SAMPLES as f64) as usize;
        self.strip
            .iter()
            .enumerate()
            .filter_map(|(n, x)| x.as_ref().map(|tex| (n.abs_diff(idx), tex)))
            .min_by_key(|(d, _)| *d)
            .map(|(_, t)| t)
    }
    fn timeline(&mut self, ui: &mut eg::Ui, edit: bool) {
        let h = if edit { 66. } else { 18. };
        let (outer, res) = ui.allocate_exact_size(
            eg::vec2(ui.available_width(), h),
            eg::Sense::click_and_drag(),
        );
        let area = outer.shrink2(eg::vec2(
            if edit { 10. } else { 6. },
            if edit { 5. } else { 6. },
        ));
        let len = self.length.max(0.01);
        let x = |t: f64| area.left() + area.width() * (t / len).clamp(0., 1.) as f32;
        let (a, b) = (x(self.range[0]), x(self.range[1]));
        let p = ui.painter();
        let slice = |l: f32, r: f32| {
            eg::Rect::from_min_max(eg::pos2(l, area.top()), eg::pos2(r, area.bottom()))
        };
        p.rect_filled(area, 4, Color::from_gray(54));
        if edit {
            for (n, tex) in self.strip.iter().enumerate() {
                let left = area.left() + area.width() * n as f32 / SAMPLES as f32;
                let cell = slice(left, left + area.width() / SAMPLES as f32);
                if let Some(tex) = tex {
                    // Uniform centre crop avoids stretching individual samples.
                    let ratio = cell.aspect_ratio() / (16. / 9.);
                    let uv = eg::Rect::from_center_size(
                        eg::pos2(0.5, 0.5),
                        eg::vec2(ratio.min(1.), (1. / ratio).min(1.)),
                    );
                    p.image(tex.id(), cell, uv, Color::WHITE);
                } else {
                    p.rect_filled(cell.shrink(1.), 3, Color::from_gray(38));
                }
            }
            for r in [slice(area.left(), a), slice(b, area.right())] {
                p.rect_filled(r, 0, Color::from_black_alpha(188));
            }
            p.rect_stroke(
                slice(a, b),
                2,
                eg::Stroke::new(2., ACCENT),
                eg::StrokeKind::Inside,
            );
            for (edge, sign) in [(a, -1.), (b, 1.)] {
                let c = eg::pos2(edge + sign * 4., area.center().y);
                p.rect_filled(
                    eg::Rect::from_center_size(c, eg::vec2(12., area.height())),
                    4,
                    ACCENT,
                );
                p.vline(c.x, c.y - 7.0..=c.y + 7., eg::Stroke::new(2., Color::WHITE));
            }
        } else {
            p.rect_filled(slice(a, b), 3, Color::from_gray(88));
            p.rect_filled(slice(a, x(self.position).clamp(a, b)), 3, ACCENT);
        }
        let head = x(self.position);
        if edit {
            p.vline(head, outer.y_range(), eg::Stroke::new(2., Color::WHITE));
            p.circle_filled(eg::pos2(head, outer.top() + 3.), 4., Color::WHITE);
        } else {
            p.circle_filled(eg::pos2(head, area.center().y), 5., Color::WHITE);
        }
        let time = |px: f32| ((px - area.left()) / area.width()).clamp(0., 1.) as f64 * len;
        if let Some(pos) = res.hover_pos() {
            let edge = edit && (pos.x - a).abs().min((pos.x - b).abs()) < 15.;
            ui.ctx().set_cursor_icon(if edge {
                eg::CursorIcon::ResizeHorizontal
            } else {
                eg::CursorIcon::PointingHand
            });
            let t = time(pos.x);
            res.clone().on_hover_ui_at_pointer(|ui| {
                if let Some(tex) = self.nearest(t) {
                    ui.image((tex.id(), eg::vec2(176., 99.)));
                }
                ui.monospace(stamp_time(t));
            });
        }
        if res.drag_started() {
            let start = ui
                .input(|i| i.pointer.press_origin())
                .unwrap_or(outer.center())
                .x;
            let (da, db) = ((start - a).abs(), (start - b).abs());
            self.handle = Some(if edit && da.min(db) < 15. {
                usize::from(db < da)
            } else {
                2
            });
            self.resume = self.playing && self.handle == Some(2);
            self.stop();
        }
        if res.dragged() || res.drag_stopped() || res.clicked() {
            if let Some(pos) = res
                .interact_pointer_pos()
                .or_else(|| ui.input(|i| i.pointer.latest_pos()))
            {
                let t = time(pos.x);
                match self.handle {
                    Some(0) => {
                        self.range[0] = t.min((self.range[1] - 0.1).max(0.));
                        self.position = self.range[0]
                    }
                    Some(1) => {
                        self.range[1] = t.max(self.range[0] + 0.1).min(self.length);
                        self.position = (self.range[1] - 1. / RATE).max(self.range[0])
                    }
                    _ => self.position = t.clamp(self.range[0], self.range[1]),
                }
            }
            if res.clicked() || res.drag_stopped() {
                self.handle = None;
                let play = if res.clicked() {
                    self.playing
                } else {
                    self.resume
                };
                self.seek(self.position, play)
            }
        }
    }
    fn toggle(&mut self) {
        if self.playing {
            self.stop()
        } else {
            let position = if self.position >= self.range[1] - 0.035 {
                self.range[0]
            } else {
                self.position
            };
            self.seek(position, true);
        }
    }
    fn toggle_fullscreen(&mut self, ctx: &eg::Context) {
        self.fullscreen = !self.fullscreen;
        self.last_input = ctx.input(|i| i.time);
        ctx.send_viewport_cmd(eg::ViewportCommand::Fullscreen(self.fullscreen))
    }
    fn jump(&mut self, delta: f64) {
        self.seek(
            (self.position + delta).clamp(self.range[0], self.range[1]),
            self.playing,
        )
    }
    fn mark(&mut self, first: bool) {
        if first {
            self.range[0] = self.position.min((self.range[1] - 0.1).max(0.))
        } else {
            self.range[1] = self.position.max(self.range[0] + 0.1).min(self.length)
        }
    }
    pub fn show(&mut self, ui: &mut eg::Ui, busy: bool) -> Action {
        let ctx = ui.ctx().clone();
        self.tick(&ctx);
        let photo = self.item.as_ref().unwrap().tab == 3;
        let mut action = Action::None;
        let key = |k| {
            !ctx.wants_keyboard_input()
                && !ctx.input(|i| i.modifiers.command || i.modifiers.alt)
                && ctx.input(|i| i.key_pressed(k))
        };
        use eg::Key;
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            if self.options {
                self.options = false
            } else if self.fullscreen {
                self.toggle_fullscreen(&ctx)
            } else {
                return Action::Close;
            }
        }
        if key(Key::F) {
            self.toggle_fullscreen(&ctx)
        }
        if !photo {
            if key(Key::Space) {
                self.toggle()
            }
            if key(Key::ArrowLeft) {
                self.jump(-5.)
            }
            if key(Key::ArrowRight) {
                self.jump(5.)
            }
            if key(Key::M) {
                self.muted = !self.muted;
                self.audio_start()
            }
            if self.editing {
                if key(Key::I) {
                    self.mark(true)
                }
                if key(Key::O) {
                    self.mark(false)
                }
            }
            if self.editing {
                self.start_strip(&ctx)
            }
            self.load_samples(&ctx);
        }
        let now = ctx.input(|i| i.time);
        if ctx.input(|i| !i.events.is_empty() || i.pointer.any_down()) {
            self.last_input = now
        }
        let hidden = self.fullscreen && self.playing && now - self.last_input > 2.5;
        if hidden {
            ctx.set_cursor_icon(eg::CursorIcon::None)
        }
        let edit = self.editing && !self.fullscreen;
        ui.spacing_mut().item_spacing = eg::vec2(8., 7.);
        if !self.fullscreen {
            ui.horizontal(|ui| {
                if ui.button("‹  Library").clicked() {
                    action = Action::Close
                }
                let name = &self.item.as_ref().unwrap().game;
                ui.add_sized(
                    [ui.available_width().min(300.), 30.],
                    eg::Label::new(eg::RichText::new(name).strong().size(17.)).truncate(),
                );
                ui.with_layout(eg::Layout::right_to_left(eg::Align::Center), |ui| {
                    if photo {
                        if ui.button("Fullscreen").clicked() {
                            self.toggle_fullscreen(&ctx)
                        }
                        ui.label(format!(
                            "Scroll to zoom   •   drag to pan   •   {:.0}%",
                            self.zoom * 100.
                        ));
                    } else {
                        if edit {
                            if ui.button("Export settings").clicked() {
                                self.options = !self.options
                            }
                        }
                        if ui
                            .button(if edit { "Watch" } else { "Edit clip" })
                            .clicked()
                        {
                            self.editing = !self.editing;
                            self.options = false
                        }
                    }
                });
            });
        }
        if !self.issue.is_empty() {
            ui.colored_label(Color::LIGHT_RED, &self.issue);
        }
        let controls_height = if photo || self.fullscreen {
            0.
        } else if edit {
            234.
        } else {
            94.
        };
        let (rect, res) = ui.allocate_exact_size(
            eg::vec2(
                ui.available_width(),
                (ui.available_height() - controls_height).max(96.),
            ),
            eg::Sense::click_and_drag(),
        );
        let p = ui.painter_at(rect);
        p.rect_filled(rect, 8, Color::BLACK);
        if photo {
            if res.hovered() {
                self.zoom = (self.zoom * ctx.input(|i| i.smooth_scroll_delta.y * 0.003).exp())
                    .clamp(1., 12.);
            }
            if res.dragged() {
                self.pan += res.drag_delta()
            }
            if res.double_clicked() {
                self.zoom = 1.;
                self.pan = eg::Vec2::ZERO
            }
        }
        let tex = if self.handle.is_some() {
            self.nearest(self.position).or(self.texture.as_ref())
        } else {
            self.texture.as_ref()
        };
        if let Some(t) = tex.cloned() {
            let sz = t.size_vec2();
            let size = sz * (rect.width() / sz.x).min(rect.height() / sz.y) * self.zoom;
            let margin = ((size - rect.size()) * 0.5).max(eg::Vec2::ZERO);
            self.pan = self.pan.clamp(-margin, margin);
            p.image(
                t.id(),
                eg::Rect::from_center_size(rect.center() + self.pan, size),
                eg::Rect::from_min_max(eg::Pos2::ZERO, eg::pos2(1., 1.)),
                Color::WHITE,
            );
        } else if self.issue.is_empty() {
            p.text(
                rect.center(),
                eg::Align2::CENTER_CENTER,
                "Loading preview…",
                eg::FontId::proportional(16.),
                Color::LIGHT_GRAY,
            );
        }
        if photo {
            return action;
        }
        if res.clicked()
            && (!self.fullscreen
                || res
                    .interact_pointer_pos()
                    .is_some_and(|pos| pos.y < rect.bottom() - 105.))
        {
            self.toggle()
        }
        if hidden {
            return action;
        }
        let dock = if self.fullscreen {
            eg::Rect::from_min_max(
                eg::pos2(rect.left() + 16., rect.bottom() - 100.),
                rect.right_bottom() - eg::vec2(16., 12.),
            )
        } else {
            ui.available_rect_before_wrap()
        };
        let mut child = ui.new_child(
            eg::UiBuilder::new()
                .max_rect(dock)
                .layout(eg::Layout::top_down(eg::Align::Min)),
        );
        eg::Frame::new()
            .fill(Color::from_rgba_unmultiplied(23, 23, 28, 244))
            .corner_radius(12)
            .inner_margin(11)
            .show(&mut child, |ui| {
                ui.spacing_mut().button_padding = eg::vec2(9., 6.);
                ui.spacing_mut().item_spacing = eg::vec2(7., 7.);
                ui.horizontal(|ui| {
                    let play = if self.playing { "Pause" } else { "▶  Play" };
                    if ui
                        .add_sized(
                            [80., 31.],
                            eg::Button::new(eg::RichText::new(play).color(Color::WHITE))
                                .fill(ACCENT)
                                .corner_radius(8),
                        )
                        .on_hover_text("Space")
                        .clicked()
                    {
                        self.toggle()
                    }
                    for (name, d) in [("−5s", -5.), ("+5s", 5.)] {
                        if ui.button(name).clicked() {
                            self.jump(d)
                        }
                    }
                    ui.monospace(format!(
                        "{}  /  {}",
                        stamp_time(self.position),
                        stamp_time(self.length)
                    ));
                    ui.with_layout(eg::Layout::right_to_left(eg::Align::Center), |ui| {
                        if ui
                            .button(if self.fullscreen {
                                "Exit fullscreen"
                            } else {
                                "Fullscreen"
                            })
                            .on_hover_text("F")
                            .clicked()
                        {
                            self.toggle_fullscreen(&ctx)
                        }
                        ui.spacing_mut().slider_width = 100.;
                        let vol =
                            ui.add(eg::Slider::new(&mut self.volume, 0..=100).show_value(false));
                        if vol.drag_stopped() || vol.changed() && !vol.dragged() {
                            self.muted = false;
                            self.audio_start()
                        }
                        if ui
                            .button(if self.muted { "Unmute" } else { "Mute" })
                            .on_hover_text("M")
                            .clicked()
                        {
                            self.muted = !self.muted;
                            self.audio_start()
                        }
                        ui.toggle_value(&mut self.looping, "Loop")
                            .on_hover_text("Repeat the selected range");
                    });
                });
                self.timeline(ui, edit);
                if edit {
                    ui.horizontal(|ui| {
                        if ui.button("Set in  [I]").clicked() {
                            self.mark(true)
                        }
                        ui.monospace(stamp_time(self.range[0]));
                        if ui.button("Set out  [O]").clicked() {
                            self.mark(false)
                        }
                        ui.monospace(stamp_time(self.range[1]));
                        if ui.button("Reset trim").clicked() {
                            self.range = [0., self.length]
                        }
                        ui.with_layout(eg::Layout::right_to_left(eg::Align::Center), |ui| {
                            ui.colored_label(
                                Color::from_rgb(255, 135, 150),
                                format!(
                                    "{}  •  {}",
                                    ["H.264", "HEVC", "AV1", "GIF"][self.edit.codec],
                                    stamp_time((self.range[1] - self.range[0]) / self.edit.speed)
                                ),
                            );
                            if ui.button("Play selection").clicked() {
                                self.seek(self.range[0], true)
                            }
                        });
                    });
                    ui.separator();
                    ui.with_layout(eg::Layout::right_to_left(eg::Align::Center), |ui| {
                            if ui
                                .add_enabled(
                                    !busy && self.length >= 0.1,
                                    eg::Button::new(
                                        eg::RichText::new("Save as copy").color(Color::WHITE),
                                    )
                                    .fill(Color::from_gray(55))
                                    .corner_radius(7),
                                )
                                .clicked()
                            {
                                action = Action::Save(false)
                            }
                            if ui
                                .add_enabled(!busy && self.length >= 0.1, eg::Button::new("Save").fill(ACCENT))
                                .on_hover_text(
                                    "Move the original to .Recovery after verifying the export",
                                )
                                .clicked()
                            {
                                action = Action::Save(true)
                            }
                    });
                }
            });
        if self.options && edit {
            self.export_options(&ctx)
        }
        action
    }
    fn export_options(&mut self, ctx: &eg::Context) {
        let e = &mut self.edit;
        eg::Window::new("Export settings")
            .open(&mut self.options)
            .collapsible(false)
            .resizable(false)
            .default_width(305.)
            .show(ctx, |ui| {
                ui.label("Changes apply to the saved file.");
                ui.separator();
                for (name, v, values) in [
                    ("Format", &mut e.codec, &["H.264", "HEVC", "AV1", "GIF"][..]),
                    (
                        "Crop",
                        &mut e.crop,
                        &["Original", "16:9", "9:16", "1:1", "4:3"][..],
                    ),
                    (
                        "Rotate",
                        &mut e.rotation,
                        &["0°", "90°", "180°", "270°"][..],
                    ),
                ] {
                    eg::ComboBox::from_label(name)
                        .width(145.)
                        .selected_text(values[*v])
                        .show_ui(ui, |ui| {
                            for (idx, val) in values.iter().enumerate() {
                                ui.selectable_value(v, idx, *val);
                            }
                        });
                }
                ui.separator();
                ui.add(
                    eg::Slider::new(&mut e.speed, 0.5..=2.)
                        .step_by(0.25)
                        .text("Speed"),
                );
                ui.add_enabled(
                    e.codec != 3,
                    eg::Slider::new(&mut e.volume, 0..=200).text("Audio %"),
                );
                ui.add(eg::TextEdit::singleline(&mut e.caption).hint_text("Add a caption"));
                ui.horizontal(|ui| {
                    for (idx, title) in ["Top", "Bottom", "Centre"].iter().enumerate() {
                        ui.selectable_value(&mut e.position, idx, *title);
                    }
                });
                if ui.button("Reset effects").clicked() {
                    *e = editor::Edit::default()
                }
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fake() -> Item {
        Item {
            path: "test.mkv".into(),
            game: "FiveM".into(),
            tab: 0,
            date: UNIX_EPOCH,
            bytes: 100,
        }
    }
    #[test]
    fn time_and_trim_boundaries() {
        assert_eq!(stamp_time(59.999), "01:00.00");
        let mut player = Player::default();
        player.range = [0., 100.];
        player.length = 100.;
        player.position = 28.25;
        player.mark(true);
        player.position = 65.;
        player.mark(false);
        assert_eq!(player.range, [28.25, 65.]);
        player.position = 20.;
        player.mark(false);
        assert_eq!(player.range[1], 28.35);
        player.position = 94.;
        player.mark(true);
        assert!((player.range[0] - 28.25).abs() < 1e-6);
    }
    #[test]
    fn player_dock_fits() {
        for (w, h) in [(940., 610.), (1340., 810.), (1880., 1040.)] {
            for (editing, fullscreen) in [(false, false), (true, false), (false, true)] {
                let ctx = eg::Context::default();
                let mut player = Player::default();
                player.item = Some(fake());
                player.length = 1234.;
                player.range = [2., 1111.];
                player.editing = editing;
                player.fullscreen = fullscreen;
                player.strip = vec![None; SAMPLES];
                for _ in 0..2 {
                    let screen = eg::Rect::from_min_size(eg::Pos2::ZERO, eg::vec2(w, h));
                    let out = ctx.run(
                        eg::RawInput {
                            screen_rect: Some(screen),
                            ..Default::default()
                        },
                        |ctx| {
                            eg::CentralPanel::default()
                                .frame(eg::Frame::new().inner_margin(15))
                                .show(ctx, |ui| {
                                    player.show(ui, false);
                                });
                        },
                    );
                    let mut found = false;
                    for s in out.shapes {
                        if let eg::Shape::Text(t) = s.shape {
                            let label = t.galley.job.text.as_str();
                            if label == if editing { "Play selection" } else { "Mute" } {
                                found = true
                            }
                            let bounds = t.visual_bounding_rect();
                            assert!(
                                screen.contains_rect(bounds),
                                "offscreen {label}: {bounds:?}, w={w}, edit={editing}"
                            );
                            assert_eq!(t.galley.rows.len(), 1, "wrapped {label}");
                        }
                    }
                    assert!(found);
                }
            }
        }
    }
    #[test]
    fn extract_strip_and_seek() {
        let path = std::env::temp_dir().join(format!("gc-strip-{}.mp4", stamp()));
        assert!(command("ffmpeg")
            .args([
                "-v",
                "error",
                "-nostdin",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=size=320x180:rate=30:duration=2",
                "-c:v",
                "libx264"
            ])
            .arg(&path)
            .status()
            .unwrap()
            .success());
        let first = sample(&path, 0.15).unwrap();
        let last = sample(&path, 1.75).unwrap();
        assert_eq!(first.size, [256, 144]);
        assert_ne!(first.pixels, last.pixels);
        let ctx = eg::Context::default();
        let mut p = Player::default();
        let mut item = fake();
        item.path = path.clone();
        p.open(&ctx, item, 2., false);
        p.seek(0.8, false);
        let pixels = p
            .frames
            .as_ref()
            .unwrap()
            .recv_timeout(Duration::from_secs(8))
            .unwrap();
        assert_eq!(p.frame_size, [320, 180]);
        assert_eq!(pixels.len(), 320 * 180 * 4);
        assert_eq!(p.position, 0.8);
        drop(p);
        fs::remove_file(path).unwrap();
    }
}
