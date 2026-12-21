use super::*;
use crate::{
    obs::Engine,
    platform::{self, Event, Target},
};
use eframe::egui::{self as eg, Color32 as Color, RichText as Text, ViewportCommand as View};
use std::{
    collections::HashMap,
    sync::mpsc::{self, Receiver, Sender},
    thread,
    time::Instant,
};
const RED: Color = Color::from_rgb(225, 37, 67);
const PANEL: Color = Color::from_rgb(23, 23, 27);
const DARK: Color = Color::from_rgb(13, 13, 16);
fn button(ui: &mut eg::Ui, label: &str, active: bool) -> bool {
    ui.add(
        eg::Button::new(Text::new(label).strong().color(Color::WHITE))
            .min_size(eg::vec2(0., 34.))
            .fill(if active { RED } else { Color::from_gray(46) })
            .corner_radius(7),
    )
    .clicked()
}
struct Thumb {
    path: PathBuf,
    seconds: f64,
    image: Option<eg::ColorImage>,
}
fn thumbnail(i: Item) -> Thumb {
    let seconds = if i.tab == 3 { 0. } else { duration(&i.path) };
    let img = if i.tab == 3 {
        image::open(&i.path).ok()
    } else {
        command("ffmpeg")
            .args(["-v", "error", "-ss", &(seconds / 2.).to_string(), "-i"])
            .arg(&i.path)
            .args([
                "-frames:v",
                "1",
                "-vf",
                "scale=384:-2",
                "-f",
                "image2pipe",
                "-c:v",
                "mjpeg",
                "-",
            ])
            .output()
            .ok()
            .and_then(|r| image::load_from_memory(&r.stdout).ok())
    };
    Thumb {
        path: i.path,
        seconds,
        image: img.map(|im| {
            let b = im.thumbnail(384, 216).to_rgba8();
            eg::ColorImage::from_rgba_unmultiplied([b.width() as usize, b.height() as usize], &b)
        }),
    }
}
struct App {
    updater: updates_ui::Updater,
    sharing: Option<Item>,
    destinations: Vec<share::Destination>,
    hook: [String; 3],
    cfg: Config,
    draft: Config,
    engine: Option<Engine>,
    targets: Vec<Target>,
    selected: u32,
    active: u32,
    missed: u8,
    paused: bool,
    tick: Instant,
    pending: Option<Instant>,
    keys: Receiver<Event>,
    status: String,
    warning: String,
    items: Vec<Item>,
    tab: usize,
    filter: String,
    sort: usize,
    settings: bool,
    jobs: Sender<Item>,
    thumbs: Receiver<Thumb>,
    cache: HashMap<PathBuf, (f64, Option<eg::TextureHandle>)>,
    editing: Option<Item>,
    range: [f64; 2],
    export: Option<Receiver<Res<String>>>,
    remove: Option<Item>,
    played: Option<std::process::Child>,
    tray: bool,
    quit: bool,
}
impl App {
    fn new(ctx: &eg::Context) -> Self {
        let mut v = eg::Visuals::dark();
        v.panel_fill = DARK;
        v.window_fill = PANEL;
        v.selection.bg_fill = RED;
        v.hyperlink_color = Color::LIGHT_RED;
        v.widgets.active.bg_fill = RED;
        v.widgets.hovered.bg_fill = Color::from_gray(65);
        ctx.set_visuals(v);
        ctx.style_mut(|s| {
            s.spacing.item_spacing = eg::vec2(10., 10.);
            s.spacing.button_padding = eg::vec2(13., 6.);
            s.text_styles
                .insert(eg::TextStyle::Body, eg::FontId::proportional(15.));
        });
        let (tx, keys) = mpsc::channel();
        platform::keys(tx, ctx.clone());
        let (jobs, work) = mpsc::channel();
        let (results, thumbs) = mpsc::channel();
        let wake = ctx.clone();
        thread::spawn(move || {
            for i in work {
                if results.send(thumbnail(i)).is_err() {
                    break;
                }
                wake.request_repaint()
            }
        });
        let cfg = config();
        let mut s = Self {
            draft: cfg.clone(),
            cfg,
            engine: None,
            targets: vec![],
            selected: 0,
            active: 0,
            missed: 0,
            paused: false,
            tick: Instant::now() - Duration::from_secs(3),
            pending: None,
            keys,
            status: "Ready".into(),
            warning: String::new(),
            items: vec![],
            tab: 0,
            filter: String::new(),
            sort: 0,
            settings: false,
            jobs,
            thumbs,
            cache: HashMap::new(),
            editing: None,
            range: [0., 0.],
            export: None,
            remove: None,
            played: None,
            tray: true,
            quit: false,
            updater: Default::default(),
            sharing: None,
            destinations: share::load(),
            hook: Default::default(),
        };
        s.refresh();
        s
    }
    fn refresh(&mut self) {
        self.items = scan(&self.cfg.root);
        self.cache
            .retain(|k, v| v.1.is_some() && self.items.iter().any(|i| i.path == *k));
    }
    fn live(&self) -> bool {
        self.engine.as_ref().is_some_and(Engine::running)
    }
    fn session(&self) -> bool {
        self.engine.as_ref().is_some_and(Engine::recording)
    }
    fn stop(&mut self) {
        if let Some(e) = self.engine.as_mut() {
            e.stop()
        }
        self.active = 0;
        self.missed = 0;
        self.pending = None;
        self.refresh()
    }
    fn start(&mut self, t: Target) -> Res<String> {
        if !self.cfg.display && t.key.is_empty() {
            return Err("Select a game window first".into());
        }
        if self.cfg.audio == "Game" && t.key.is_empty() {
            return Err("Select a game window or change audio in Settings".into());
        }
        if self.engine.is_none() {
            self.engine = Some(Engine::new(&self.cfg)?)
        }
        let name = t.game.unwrap_or_else(|| {
            if t.exe.is_empty() {
                "Desktop".into()
            } else {
                Path::new(&t.exe)
                    .file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned()
            }
        });
        self.engine
            .as_mut()
            .unwrap()
            .start(&self.cfg, name, &t.key)?;
        self.active = t.pid;
        self.missed = 0;
        self.paused = false;
        Ok("Replay buffer started".into())
    }
    fn poll(&mut self, ctx: &eg::Context) {
        while let Ok(e) = self.keys.try_recv() {
            match e {
                Event::Warning(w) => {
                    if w.contains("Tray") {
                        self.tray = false
                    }
                    self.warning = w
                }
                Event::Exit => {
                    self.quit = true;
                    ctx.send_viewport_cmd(View::Close)
                }
                Event::Show => {
                    ctx.send_viewport_cmd(View::Visible(true));
                    ctx.send_viewport_cmd(View::Minimized(false));
                    ctx.send_viewport_cmd(View::Focus)
                }
                _ => self.action(e),
            }
        }
        if self.engine.as_ref().is_some_and(Engine::saved) {
            self.pending = None;
            self.status = "Replay saved".into();
            platform::chime(false);
            self.refresh()
        }
        if self.pending.is_some_and(|t| t.elapsed().as_secs() > 25) {
            self.pending = None;
            self.status = "Replay save unconfirmed. Check the clips folder.".into();
            self.refresh()
        }
        while let Ok(t) = self.thumbs.try_recv() {
            let tex = t
                .image
                .map(|im| ctx.load_texture(t.path.to_string_lossy(), im, Default::default()));
            self.cache.insert(t.path, (t.seconds, tex));
        }
        if let Some(Ok(r)) = self.export.as_ref().map(|rx| rx.try_recv()) {
            self.export = None;
            self.status = r.unwrap_or_else(|e| e);
            self.refresh()
        }
        if self.tick.elapsed() < Duration::from_secs(2) {
            return;
        }
        self.tick = Instant::now();
        self.targets = platform::targets(&self.cfg.custom);
        if self
            .engine
            .as_ref()
            .is_some_and(|e| !e.name.is_empty() && !e.running())
        {
            self.stop();
            self.paused = true;
            self.status = "OBS stopped unexpectedly. Check disk and encoder.".into()
        }
        if self.live() {
            if self.active != 0 && !self.targets.iter().any(|t| t.pid == self.active) {
                self.missed += 1;
                if self.missed >= 3 {
                    self.stop();
                    self.status = "Game closed • capture stopped".into()
                }
            } else {
                self.missed = 0
            }
        } else if self.cfg.auto && !self.paused && !self.settings && !self.updater.open {
            if let Some(t) = self
                .targets
                .iter()
                .find(|t| t.game.is_some() && (self.selected == 0 || self.selected == t.pid))
                .cloned()
            {
                match self.start(t) {
                    Ok(m) => self.status = m,
                    Err(e) => {
                        self.status = e;
                        self.paused = true
                    }
                }
            }
        }
    }
    fn action(&mut self, event: Event) {
        let Some(e) = self.engine.as_mut().filter(|e| e.running()) else {
            self.status = "Start replay first".into();
            return;
        };
        let r = match event {
            Event::Save => {
                if self.pending.is_some() {
                    return;
                }
                let r = e.save();
                if r.is_ok() {
                    self.pending = Some(Instant::now())
                }
                r
            }
            Event::Shot => {
                let r = e.shot();
                if r.is_ok() {
                    platform::chime(true);
                    self.refresh()
                }
                r
            }
            _ => return,
        };
        self.status = r.unwrap_or_else(|e| e)
    }
    fn save_settings(&mut self) -> Res<String> {
        if self.live() {
            return Err("Stop capture before applying settings".into());
        }
        if !self.draft.root.is_absolute() {
            return Err("Use a full library path".into());
        }
        fs::create_dir_all(&self.draft.root).map_err(err)?;
        let canonical = self.draft.root.canonicalize().map_err(err)?;
        if let Some(base) = std::env::current_exe()
            .map_err(err)?
            .canonicalize()
            .map_err(err)?
            .ancestors()
            .nth(4)
        {
            if canonical.starts_with(base) {
                return Err("Choose a library outside the application folder".into());
            }
        }
        let p = config_path();
        fs::create_dir_all(p.parent().unwrap()).map_err(err)?;
        fs::write(p, serde_json::to_vec_pretty(&self.draft).map_err(err)?).map_err(err)?;
        self.engine = None;
        self.cfg = self.draft.clone();
        self.selected = 0;
        self.paused = false;
        self.settings = false;
        self.refresh();
        Ok("Settings saved".into())
    }
    fn preferences(&mut self, ui: &mut eg::Ui) {
        if button(ui, "GitHub updates", false) {
            self.updater.start()
        }
        ui.heading("Capture settings");
        let d = &mut self.draft;
        ui.label("Library folder");
        let mut root = d.root.to_string_lossy().into_owned();
        if ui
            .add(eg::TextEdit::singleline(&mut root).desired_width(650.))
            .changed()
        {
            d.root = root.into()
        }
        ui.checkbox(&mut d.auto, "Start replay when a recognised game opens");
        ui.label("Additional game executables, separated by commas");
        ui.add(
            eg::TextEdit::singleline(&mut d.custom)
                .desired_width(650.)
                .hint_text("MyGame.exe, AnotherGame.exe"),
        );
        ui.horizontal(|ui| {
            ui.label("Source");
            ui.selectable_value(&mut d.display, false, "Game capture");
            ui.selectable_value(&mut d.display, true, "Display capture");
            ui.checkbox(&mut d.cursor, "Cursor");
        });
        if d.display {
            ui.colored_label(Color::LIGHT_RED,"Display capture includes everything visible on the default monitor, even when tabbed out.");
        }
        ui.horizontal(|ui| {
            ui.label("Audio");
            for v in ["Game", "Desktop", "Muted"] {
                ui.selectable_value(&mut d.audio, v.into(), v);
            }
        });
        ui.horizontal(|ui| {
            ui.label("Encoder");
            for (id, title) in [
                ("obs_x264", "CPU • x264"),
                ("obs_nvenc_h264_tex", "NVIDIA • H.264"),
            ] {
                ui.selectable_value(&mut d.encoder, id.into(), title);
            }
        });
        for (tag, field) in [("Canvas", &mut d.canvas), ("Output", &mut d.size)] {
            ui.horizontal(|ui| {
                ui.label(tag);
                for (w, h) in [(1280, 720), (1920, 1080), (2560, 1440), (3840, 2160)] {
                    ui.selectable_value(field, [w, h], format!("{w} × {h}"));
                }
            });
        }
        ui.horizontal(|ui| {
            ui.label("Frame rate");
            for n in [30, 60, 120] {
                ui.selectable_value(&mut d.fps, n, format!("{n} fps"));
            }
        });
        ui.add(eg::Slider::new(&mut d.seconds, 10..=600).text("Replay seconds"));
        ui.add(
            eg::Slider::new(&mut d.bitrate, 2000..=80000)
                .step_by(500.)
                .text("Video bitrate (kbps)"),
        );
        ui.weak("Replay memory limit 2 GB. A high bitrate may shorten long replays.");
        if button(ui, "Apply settings", true) {
            self.status = self.save_settings().unwrap_or_else(|e| e)
        }
    }
    fn controls(&mut self, ui: &mut eg::Ui) {
        let live = self.live();
        let ready = self.engine.as_ref().is_some_and(Engine::ready);
        let state = if ready {
            "●  BUFFERING"
        } else if live {
            "●  WAITING FOR VIDEO"
        } else if self.cfg.auto && !self.paused {
            "○  AUTO DETECT"
        } else {
            "○  IDLE"
        };
        ui.horizontal_wrapped(|ui| {
            ui.label(Text::new(state).strong().color(if ready {
                Color::LIGHT_GREEN
            } else {
                Color::LIGHT_RED
            }));
            if live {
                ui.strong(&self.engine.as_ref().unwrap().name);
            } else {
                eg::ComboBox::from_id_salt("target")
                    .width(210.)
                    .selected_text(
                        self.targets
                            .iter()
                            .find(|t| t.pid == self.selected)
                            .map(|t| t.exe.as_str())
                            .unwrap_or("Automatic game"),
                    )
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.selected, 0, "Automatic game");
                        for t in &self.targets {
                            ui.selectable_value(
                                &mut self.selected,
                                t.pid,
                                format!("{}  •  {}", t.exe, t.title),
                            );
                        }
                    });
            }
            ui.weak(format!(
                "{}p   /   {} fps   /   {}s   /   {} audio",
                self.cfg.size[1], self.cfg.fps, self.cfg.seconds, self.cfg.audio
            ));
        });
        ui.horizontal_wrapped(|ui| {
            if button(ui, if live { "Stop replay" } else { "Start replay" }, !live) {
                if live {
                    self.stop();
                    self.paused = true;
                    self.status = "Replay paused".into()
                } else {
                    let t = self
                        .targets
                        .iter()
                        .find(|t| {
                            if self.selected == 0 {
                                t.game.is_some()
                            } else {
                                t.pid == self.selected
                            }
                        })
                        .cloned()
                        .unwrap_or_default();
                    self.status = self.start(t).unwrap_or_else(|e| e)
                }
            }
            if button(ui, "F11   Save clip", live) {
                self.action(Event::Save)
            }
            if button(ui, "F12   Screenshot", false) {
                self.action(Event::Shot)
            }
            if button(
                ui,
                if self.session() {
                    "Stop session"
                } else {
                    "Record session"
                },
                self.session(),
            ) {
                self.status = if let Some(e) = self.engine.as_mut().filter(|e| e.running()) {
                    e.session().unwrap_or_else(|e| e)
                } else {
                    "Start replay first".into()
                };
                self.refresh()
            }
            if self.paused && self.cfg.auto && button(ui, "Resume auto", false) {
                self.paused = false
            }
        });
    }
    fn play(&mut self, i: &Item, start: f64, end: f64) {
        self.close_player();
        let mut c = command("ffplay");
        c.args(["-autoexit", "-window_title", "Galaxy Clips", "-x", "960"]);
        if i.tab == 3 {
            c.args(["-loop", "1"]);
        } else if end > start {
            c.args(["-ss", &start.to_string(), "-t", &(end - start).to_string()]);
        }
        match c.arg(&i.path).spawn() {
            Ok(p) => self.played = Some(p),
            Err(e) => self.status = err(e),
        }
    }
    fn close_player(&mut self) {
        if let Some(mut p) = self.played.take() {
            let _ = p.kill();
            let _ = p.wait();
        }
    }
    fn gallery(&mut self, ui: &mut eg::Ui) {
        ui.horizontal_wrapped(|ui| {
            for (id, tab) in TABS.iter().enumerate() {
                if button(ui, tab, id == self.tab) {
                    self.tab = id
                }
            }
            if button(ui, "Refresh", false) {
                self.refresh()
            }
            if button(ui, "Open folder", false) {
                let _ = Command::new("explorer.exe").arg(&self.cfg.root).spawn();
            }
        });
        ui.horizontal(|ui| {
            ui.add(
                eg::TextEdit::singleline(&mut self.filter)
                    .hint_text("Filter by game or filename")
                    .desired_width(230.),
            );
            for (id, n) in ["Newest", "Largest", "Longest"].iter().enumerate() {
                ui.selectable_value(&mut self.sort, id, *n);
            }
        });
        let q = self.filter.to_lowercase();
        let mut list: Vec<_> = self
            .items
            .iter()
            .filter(|i| {
                i.tab == self.tab
                    && (i.game.to_lowercase().contains(&q)
                        || i.path
                            .file_name()
                            .unwrap()
                            .to_string_lossy()
                            .to_lowercase()
                            .contains(&q))
            })
            .cloned()
            .collect();
        if self.sort == 1 {
            list.sort_by_key(|i| std::cmp::Reverse(i.bytes))
        }
        if self.sort == 2 {
            list.sort_by_key(|i| {
                std::cmp::Reverse(self.cache.get(&i.path).map(|v| (v.0 * 1000.) as u64))
            })
        }
        if list.is_empty() {
            ui.add_space(50.);
            ui.vertical_centered(|ui| {
                ui.heading("No matching files");
                ui.weak("Start replay and press F11 to keep a moment. F12 saves a screenshot.");
            });
            return;
        }
        let cols = ((ui.available_width() / 286.) as usize).max(1);
        let width = (ui.available_width() + 10.) / cols as f32 - 10.;
        for i in &list {
            if !self.cache.contains_key(&i.path) {
                self.cache.insert(i.path.clone(), (0., None));
                let _ = self.jobs.send(i.clone());
            }
        }
        eg::ScrollArea::vertical().show(ui, |ui| {
            for row in list.chunks(cols) {
                ui.horizontal_top(|ui| {
                    for i in row {
                        eg::Frame::new()
                            .fill(PANEL)
                            .corner_radius(12)
                            .inner_margin(10)
                            .show(ui, |ui| {
                                ui.set_width(width - 20.);
                                let (seconds, tex) = self.cache.get(&i.path).unwrap();
                                let sec = *seconds;
                                let (rect, click) = ui.allocate_exact_size(
                                    eg::vec2(width - 20., (width - 20.) * 0.5625),
                                    eg::Sense::click(),
                                );
                                ui.painter().rect_filled(rect, 8, Color::BLACK);
                                if let Some(t) = tex {
                                    eg::Image::new(t).corner_radius(8).paint_at(ui, rect)
                                }
                                let caption = if i.tab == 3 {
                                    "View".into()
                                } else {
                                    format!("▶   {}:{:02}", sec as u64 / 60, sec as u64 % 60)
                                };
                                let badge = eg::Rect::from_min_size(
                                    rect.left_bottom() + eg::vec2(7., -30.),
                                    eg::vec2(83., 24.),
                                );
                                ui.painter()
                                    .rect_filled(badge, 6, Color::from_black_alpha(210));
                                ui.painter().text(
                                    badge.center(),
                                    eg::Align2::CENTER_CENTER,
                                    caption,
                                    eg::FontId::proportional(14.),
                                    Color::WHITE,
                                );
                                if click.on_hover_text(i.path.to_string_lossy()).clicked() {
                                    self.play(i, 0., 0.)
                                }
                                ui.horizontal(|ui| {
                                    if ui.link(&i.game).clicked() {
                                        self.filter = i.game.clone()
                                    }
                                    ui.weak(format!("{:.1} MB", i.bytes as f64 / 1e6));
                                });
                                ui.horizontal_wrapped(|ui| {
                                    if i.tab != 3 && ui.small_button("Trim").clicked() {
                                        self.range = [0., sec];
                                        self.editing = Some(i.clone())
                                    }
                                    if ui.small_button("Locate").clicked() {
                                        let _ = Command::new("explorer.exe")
                                            .arg("/select,")
                                            .arg(&i.path)
                                            .spawn();
                                    }
                                    if ui.small_button("Share").clicked() {
                                        self.sharing = Some(i.clone())
                                    }
                                    if ui.small_button("Remove").clicked() {
                                        self.remove = Some(i.clone())
                                    }
                                });
                            });
                    }
                });
            }
        });
    }
    fn dialogs(&mut self, ctx: &eg::Context) {
        if let Some(i) = self.sharing.clone() {
            eg::Window::new("Share").collapsible(false).show(ctx, |ui| {
                ui.label(i.path.file_name().unwrap().to_string_lossy());
                ui.strong("Discord");
                if i.bytes > 20 * 1024 * 1024 {
                    ui.label("Trim to 20 MB or less for Discord.");
                }
                let mut forget = None;
                for (id, dest) in self.destinations.iter().enumerate() {
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(
                                i.bytes <= 20 * 1024 * 1024 && self.export.is_none(),
                                eg::Button::new(format!("Send to {}", dest.name)),
                            )
                            .clicked()
                        {
                            let (tx, rx) = mpsc::channel();
                            self.export = Some(rx);
                            let d = dest.clone();
                            let file = i.clone();
                            thread::spawn(move || {
                                let _ = tx.send(share::send(d, file));
                            });
                            self.sharing = None;
                            self.status = "Uploading to Discord…".into()
                        }
                        if ui.small_button("Forget").clicked() {
                            forget = Some(id);
                        }
                    });
                }
                if let Some(id) = forget {
                    self.destinations.remove(id);
                    self.status = share::save(&self.destinations).unwrap_or_else(|e| e);
                    self.hook[0].clear();
                }
                ui.collapsing("Add or replace a destination", |ui| {
                    for (id, title) in [
                        "Destination name",
                        "Webhook URL",
                        "Discord user ID (optional)",
                    ]
                    .iter()
                    .enumerate()
                    {
                        ui.add(
                            eg::TextEdit::singleline(&mut self.hook[id])
                                .hint_text(*title)
                                .password(id == 1),
                        );
                    }
                    if button(ui, "Save destination", false) {
                        match share::add(
                            &mut self.destinations,
                            &self.hook[0],
                            self.hook[1].trim(),
                            self.hook[2].trim(),
                        ) {
                            Ok(m) => {
                                self.status = m;
                                self.hook = Default::default()
                            }
                            Err(e) => self.status = e,
                        }
                    }
                });
                ui.separator();
                ui.hyperlink_to(
                    "Open YouTube Studio for manual upload",
                    "https://studio.youtube.com/",
                );
                if button(ui, "Close", false) {
                    self.sharing = None;
                    self.hook = Default::default()
                }
            });
        }
        if let Some(i) = self.remove.clone() {
            eg::Window::new("Move to recovery?")
                .collapsible(false)
                .show(ctx, |ui| {
                    ui.label(i.path.to_string_lossy());
                    if button(ui, "Move to recovery", true) {
                        self.close_player();
                        self.status = archive(&self.cfg.root, &i)
                            .map(|_| "Moved to .Recovery".into())
                            .unwrap_or_else(|e| e);
                        self.remove = None;
                        self.refresh()
                    }
                    if button(ui, "Cancel", false) {
                        self.remove = None
                    }
                });
        }
        if let Some(i) = self.editing.clone() {
            eg::Window::new("Trim clip").collapsible(false).show(ctx,|ui|{
ui.label(i.path.file_name().unwrap().to_string_lossy());
let length=self.cache.get(&i.path).map(|x|x.0).unwrap_or_default();
ui.spacing_mut().slider_width=360.;
ui.add(eg::Slider::new(&mut self.range[0],0.0..=length).text("Start (s)").fixed_decimals(2));
ui.add(eg::Slider::new(&mut self.range[1],0.0..=length).text("End (s)").fixed_decimals(2));
ui.weak("Save moves the original to .Recovery after export. Save as copy keeps both.");
ui.horizontal(|ui|{
let [a,b]=self.range;
if button(ui,"Preview",false){self.play(&i,a,b)}
for (replace,label) in [(true,"Save"),(false,"Save as copy")]{if self.export.is_none()&&button(ui,label,replace){
self.close_player();let (tx,rx)=mpsc::channel();self.export=Some(rx);let root=self.cfg.root.clone();let src=i.clone();thread::spawn(move||{let _=tx.send(trim(&root,&src,a,b,replace));});self.editing=None;self.status="Exporting…".into()
}}
if button(ui,"Cancel",false){self.editing=None}
});});
        }
    }
}
impl Drop for App {
    fn drop(&mut self) {
        self.close_player()
    }
}
impl eframe::App for App {
    fn update(&mut self, ctx: &eg::Context, _: &mut eframe::Frame) {
        ctx.request_repaint_after(Duration::from_millis(500));
        if self.updater.poll() {
            self.quit = true;
            ctx.send_viewport_cmd(View::Close);
            return;
        }
        if self.updater.installing {
            if ctx.input(|i| i.viewport().close_requested()) {
                ctx.send_viewport_cmd(View::CancelClose)
            }
            self.updater.show(ctx, false);
            return;
        }
        self.poll(ctx);
        if ctx.input(|i| i.viewport().close_requested()) && !self.quit && self.tray {
            ctx.send_viewport_cmd(View::CancelClose);
            ctx.send_viewport_cmd(View::Visible(false))
        }
        eg::TopBottomPanel::top("brand")
            .frame(eg::Frame::new().fill(PANEL).inner_margin(17))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(Text::new("GALAXY").size(23.).strong().color(Color::WHITE));
                    ui.label(Text::new("CLIPS").size(23.).strong().color(RED));
                    ui.weak(format!("v{}", update::VERSION));
                    ui.with_layout(eg::Layout::right_to_left(eg::Align::Center), |ui| {
                        if button(ui, "Check for updates", false) {
                            self.updater.start()
                        }
                        if button(ui, "Exit", false) {
                            self.quit = true;
                            ctx.send_viewport_cmd(View::Close)
                        }
                        if button(
                            ui,
                            if self.settings { "Library" } else { "Settings" },
                            self.settings,
                        ) {
                            self.settings = !self.settings;
                            self.draft = self.cfg.clone()
                        }
                    });
                });
            });
        eg::TopBottomPanel::bottom("info")
            .frame(eg::Frame::new().fill(PANEL).inner_margin(12))
            .show(ctx, |ui| {
                ui.label(&self.status);
                if !self.warning.is_empty() {
                    ui.colored_label(Color::LIGHT_RED, &self.warning);
                }
            });
        eg::CentralPanel::default()
            .frame(eg::Frame::new().fill(DARK).inner_margin(20))
            .show(ctx, |ui| {
                if self.settings {
                    eg::ScrollArea::vertical().show(ui, |ui| self.preferences(ui));
                } else {
                    self.controls(ui);
                    ui.separator();
                    self.gallery(ui)
                }
            });
        self.dialogs(ctx);
        self.updater.show(
            ctx,
            self.live() || self.export.is_some() || self.pending.is_some(),
        )
    }
}
pub fn run() -> eframe::Result {
    let mut viewport = eg::ViewportBuilder::default()
        .with_inner_size([1140., 790.])
        .with_min_inner_size([810., 610.]);
    if let Ok(i) = eframe::icon_data::from_png_bytes(include_bytes!("../Assets/galaxy.ico")) {
        viewport = viewport.with_icon(i)
    }
    eframe::run_native(
        &format!("Galaxy Clips {} • Rust", update::VERSION),
        eframe::NativeOptions {
            viewport,
            ..Default::default()
        },
        Box::new(|cc| Ok(Box::new(App::new(&cc.egui_ctx)))),
    )
}
