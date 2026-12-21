use super::*;
use eframe::egui::{self as eg, Color32 as Color};
use std::{
    io::Read,
    process::{Child, Stdio},
    sync::mpsc::{self, Receiver},
    thread,
    time::Instant,
};
const W: usize = 960;
const H: usize = 540;
const RATE: f64 = 30.;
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
    video: Option<Child>,
    audio: Option<Child>,
    volume: u32,
    zoom: f32,
    pan: eg::Vec2,
    handle: Option<usize>,
    pub fullscreen: bool,
    issue: String,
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
        }
        self.item = Some(item);
        if !photo {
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
        let mut cmd = command("ffmpeg");
        cmd.args(["-v","error","-nostdin","-ss",&self.base.to_string(),"-i"]).arg(&self.item.as_ref().unwrap().path)
 .args(["-an","-vf","fps=30,scale=960:540:force_original_aspect_ratio=decrease,pad=960:540:(ow-iw)/2:(oh-ih)/2,setsar=1","-pix_fmt","rgba","-f","rawvideo"]);
        if !play {
            cmd.args(["-frames:v", "1"]);
        }
        let result = cmd.arg("pipe:1").stdout(Stdio::piped()).spawn();
        match result {
            Ok(mut child) => {
                let mut out = child.stdout.take().unwrap();
                let (tx, rx) = mpsc::sync_channel(3);
                thread::spawn(move || loop {
                    let mut bytes = vec![0; W * H * 4];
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
                    self.stop();
                    break;
                }
            }
        }
        if let Some(bytes) = last {
            let im = eg::ColorImage::from_rgba_unmultiplied([W, H], &bytes);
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
                if self.volume > 0 {
                    self.audio = command("ffplay")
                        .args([
                            "-nodisp",
                            "-autoexit",
                            "-loglevel",
                            "error",
                            "-ss",
                            &self.base.to_string(),
                            "-t",
                            &(self.range[1] - self.base).max(0.02).to_string(),
                            "-volume",
                            &self.volume.to_string(),
                        ])
                        .arg(&self.item.as_ref().unwrap().path)
                        .spawn()
                        .ok();
                }
            }
        }
        if let Some(t) = self.clock {
            self.position = self.base + t.elapsed().as_secs_f64();
            if self.position >= self.range[1] {
                self.stop();
                self.position = self.range[0]
            }
        }
    }
    fn timeline(&mut self, ui: &mut eg::Ui) {
        let (area, res) = ui.allocate_exact_size(
            eg::vec2(ui.available_width(), 42.),
            eg::Sense::click_and_drag(),
        );
        let len = self.length.max(0.1);
        let x = |s: f64| area.left() + area.width() * (s / len) as f32;
        let p = ui.painter();
        p.rect_filled(area, 6, Color::from_gray(37));
        let [a, b] = self.range;
        p.rect_filled(
            eg::Rect::from_min_max(eg::pos2(x(a), area.top()), eg::pos2(x(b), area.bottom())),
            4,
            Color::from_rgb(134, 27, 48),
        );
        for v in [a, b] {
            p.rect_filled(
                eg::Rect::from_center_size(eg::pos2(x(v), area.center().y), eg::vec2(9., 42.)),
                3,
                Color::WHITE,
            );
        }
        p.vline(
            x(self.position),
            area.y_range(),
            eg::Stroke::new(3., Color::LIGHT_RED),
        );
        if let Some(pos) = res.interact_pointer_pos() {
            let t = ((pos.x - area.left()) / area.width()).clamp(0., 1.) as f64 * len;
            if res.drag_started() {
                self.stop();
                let start = ui.input(|i| i.pointer.press_origin()).unwrap_or(pos).x;
                self.handle = Some(if (start - x(a)).abs() < 15. {
                    0
                } else if (start - x(b)).abs() < 15. {
                    1
                } else {
                    2
                });
            }
            if res.dragged() || res.drag_stopped() || res.clicked() {
                match self.handle {
                    Some(0) => {
                        self.range[0] = t.min((b - 0.1).max(0.));
                        self.position = self.range[0]
                    }
                    Some(1) => {
                        self.range[1] = t.max(a + 0.1).min(len);
                        self.position = (self.range[1] - 0.04).max(a)
                    }
                    _ => self.position = t.clamp(a, b),
                }
                if res.clicked() || res.drag_stopped() {
                    self.handle = None;
                    self.seek(self.position, false)
                }
            }
        }
    }
    pub fn show(&mut self, ui: &mut eg::Ui, busy: bool) -> Action {
        let ctx = ui.ctx().clone();
        self.tick(&ctx);
        let photo = self.item.as_ref().unwrap().tab == 3;
        let mut action = Action::None;
        ui.horizontal(|ui| {
            ui.heading(&self.item.as_ref().unwrap().game);
            if ui
                .button(if self.fullscreen {
                    "Exit fullscreen"
                } else {
                    "Fullscreen"
                })
                .clicked()
                || ctx.input(|i| i.key_pressed(eg::Key::Escape)) && self.fullscreen
            {
                self.fullscreen = !self.fullscreen;
                ctx.send_viewport_cmd(eg::ViewportCommand::Fullscreen(self.fullscreen))
            }
            if ui.button("Close").clicked() {
                action = Action::Close
            }
            if photo {
                ui.label(format!(
                    "Wheel to zoom   •   drag to pan   •   double-click to reset    {:.0}%",
                    self.zoom * 100.
                ));
            }
        });
        if !self.issue.is_empty() {
            ui.colored_label(Color::LIGHT_RED, &self.issue);
        }
        let height = (ui.available_height()
            - if photo {
                4.
            } else if self.fullscreen {
                110.
            } else {
                235.
            })
        .max(128.);
        let (rect, res) = ui.allocate_exact_size(
            eg::vec2(ui.available_width(), height),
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
        if let Some(t) = &self.texture {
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
        }
        if photo {
            return action;
        }
        ui.horizontal_wrapped(|ui| {
            if ui
                .button(if self.playing { "Pause" } else { "Play" })
                .clicked()
                || res.clicked()
                || (!ctx.wants_keyboard_input() && ctx.input(|i| i.key_pressed(eg::Key::Space)))
            {
                if self.playing {
                    self.stop()
                } else {
                    self.seek(
                        if self.position >= self.range[1] - 0.04 {
                            self.range[0]
                        } else {
                            self.position
                        },
                        true,
                    )
                }
            }
            for (name, delta) in [("−5 s", -5.), ("+5 s", 5.)] {
                if ui.button(name).clicked() {
                    self.seek(
                        (self.position + delta).clamp(self.range[0], self.range[1]),
                        self.playing,
                    )
                }
            }
            let volume = ui.add(eg::Slider::new(&mut self.volume, 0..=100).text("Volume"));
            if self.playing && (volume.drag_stopped() || volume.changed() && !volume.dragged()) {
                self.seek(self.position, true)
            }
            ui.label(format!("{:.2} / {:.2} s", self.position, self.length));
        });
        self.timeline(ui);
        if self.fullscreen {
            return action;
        }
        ui.horizontal_wrapped(|ui| {
            ui.label(format!(
                "IN {:.2}    OUT {:.2}    •    {:.2} s",
                self.range[0],
                self.range[1],
                (self.range[1] - self.range[0]) / self.edit.speed
            ));
            if ui.button("Reset range").clicked() {
                self.range = [0., self.length]
            }
            for (label, replace) in [("Save as copy", false), ("Save", true)] {
                if ui
                    .add_enabled(
                        !busy && self.length > 0.,
                        eg::Button::new(label).fill(if replace {
                            Color::from_rgb(200, 30, 60)
                        } else {
                            Color::from_gray(55)
                        }),
                    )
                    .clicked()
                {
                    action = Action::Save(replace)
                }
            }
        });
        ui.weak("Drag the white handles to trim. Save moves the original to .Recovery after verification.");
        eg::ScrollArea::vertical().show(ui, |ui| {
            ui.collapsing("Export options • applied when saving", |ui| {
                let e = &mut self.edit;
                ui.horizontal_wrapped(|ui| {
                    for (name, v, values) in [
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
                        ("Format", &mut e.codec, &["H.264", "HEVC", "AV1", "GIF"][..]),
                    ] {
                        eg::ComboBox::from_label(name)
                            .selected_text(values[*v])
                            .show_ui(ui, |ui| {
                                for (idx, val) in values.iter().enumerate() {
                                    ui.selectable_value(v, idx, *val);
                                }
                            });
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    ui.add(
                        eg::Slider::new(&mut e.speed, 0.5..=2.)
                            .step_by(0.25)
                            .text("Speed"),
                    );
                    ui.add(eg::Slider::new(&mut e.volume, 0..=200).text("Audio %"));
                });
                ui.horizontal_wrapped(|ui| {
                    ui.add(eg::TextEdit::singleline(&mut e.caption).hint_text("Caption"));
                    for (n, title) in ["Top", "Bottom", "Centre"].iter().enumerate() {
                        ui.selectable_value(&mut e.position, n, *title);
                    }
                });
            });
        });
        action
    }
}
