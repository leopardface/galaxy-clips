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
const THEMES: [(&str,[u8;3],[u8;3],[u8;3]);8] = [
("Galaxy Red",[16,16,18],[32,32,36],[237,35,69]),("Midnight Blue",[12,18,32],[25,36,58],[64,138,255]),("Amethyst",[21,14,32],[41,28,56],[163,106,255]),("Emerald",[12,23,19],[23,44,35],[36,201,139]),("Arctic",[16,27,34],[28,48,58],[64,213,238]),("Carbon",[16,16,16],[36,36,36],[161,161,170]),("Sunset",[28,18,16],[50,34,29],[255,136,62]),("Windows Light",[242,243,245],[255,255,255],[0,120,212])];
fn palette(id:usize)->eg::Visuals {
    let (_,b,p,a)=THEMES[id.min(7)];
    let rgb=|c:[u8;3]| Color::from_rgb(c[0],c[1],c[2]);
    let mut v=if id==7 {eg::Visuals::light()} else {eg::Visuals::dark()};
    v.panel_fill=rgb(b); v.window_fill=rgb(p); v.selection.bg_fill=rgb(a); v.widgets.active.bg_fill=rgb(a); v.hyperlink_color=rgb(a); v
}
const RED: Color = Color::from_rgb(225, 37, 67);
const PANEL: Color = Color::from_rgb(23, 23, 27);
const MUTED: Color = Color::from_rgb(174, 174, 186);
const DARK: Color = Color::from_rgb(13, 13, 16);
fn button(ui: &mut eg::Ui, label: &str, active: bool) -> bool {
    ui.add(
        eg::Button::new(Text::new(label).strong().color(Color::WHITE))
            .min_size(eg::vec2(0., 34.))
            .fill(if active { ui.visuals().selection.bg_fill } else { ui.visuals().widgets.inactive.bg_fill })
            .corner_radius(7),
    )
    .clicked()
}
fn clip_timestamp(date: std::time::SystemTime) -> String {
    let secs = date.duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs();
    unsafe {
        use windows_sys::Win32::{Foundation::{FILETIME,SYSTEMTIME},System::Time::{FileTimeToSystemTime,SystemTimeToTzSpecificLocalTime}};
        let ticks = (secs + 11644473600) * 10000000;
        let ft = FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 };
        let mut utc: SYSTEMTIME = std::mem::zeroed();
        let mut local: SYSTEMTIME = std::mem::zeroed();
        if FileTimeToSystemTime(&ft,&mut utc)!=0 && SystemTimeToTzSpecificLocalTime(std::ptr::null(),&utc,&mut local)!=0 {
            return format!("{:02}/{:02}/{:04} {:02}:{:02}",local.wDay,local.wMonth,local.wYear,local.wHour,local.wMinute);
        }
    }
    let days = (secs / 86400) as i64;
    let z = days + 719468;
    let era = z / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = mp + if mp < 10 { 3 } else { -9 };
    let year = yoe + era * 400 + if month <= 2 { 1 } else { 0 };
    format!("{day:02}/{month:02}/{year} {:02}:{:02} UTC", secs / 3600 % 24, secs / 60 % 60)
}
fn library_icon(ui: &eg::Ui, rect: eg::Rect, id: usize, color: Color) {
    let p = ui.painter();
    let c = eg::pos2(rect.left() + 13., rect.center().y);
    let stroke = eg::Stroke::new(1.5_f32, color);
    let at = |x: f32, y: f32| c + eg::vec2(x, y);
    let line = |a, b| p.line_segment([a, b], stroke);
    match id {
        1 => {
            p.circle_stroke(at(-4., 4.), 3., stroke);
            p.circle_stroke(at(4., 4.), 3., stroke);
            line(at(-2., 2.), at(6., -7.));
            line(at(2., 2.), at(-6., -7.));
        }
        2 => {
            p.rect_stroke(eg::Rect::from_center_size(at(-2., 0.), eg::vec2(11., 10.)), 2., stroke, eg::StrokeKind::Inside);
            line(at(4., -2.), at(8., -5.));
            line(at(8., -5.), at(8., 5.));
            line(at(8., 5.), at(4., 2.));
        }
        _ => {
            p.rect_stroke(eg::Rect::from_center_size(c, eg::vec2(16., 14.)), 2., stroke, eg::StrokeKind::Inside);
            if id == 3 {
                p.circle_filled(at(4., -3.), 1.5, color);
                line(at(-6., 4.), at(-2., -1.));
                line(at(-2., -1.), at(2., 4.));
                line(at(2., 4.), at(5., 1.));
            } else {
                for x in [-5., 5.] {
                    for y in [-4., 0., 4.] { p.circle_filled(at(x, y), 1., color); }
                }
                line(at(-2., -3.), at(3., 0.));
                line(at(3., 0.), at(-2., 3.));
                line(at(-2., 3.), at(-2., -3.));
            }
        }
    }
}
fn game_icon(name:&str, exe:&str) -> Option<eg::ColorImage> {
    use std::os::windows::process::CommandExt;
    let key:String=name.chars().map(|c|if c.is_ascii_alphanumeric(){c.to_ascii_lowercase()}else{'_'}).collect();
    let dir=config_path().with_file_name("GameCache").join(key);
    let file=dir.join("icon-v2.png");
    if !file.exists() {
        fs::create_dir_all(&dir).ok()?;
        let script=r#"
Add-Type -AssemblyName System.Drawing
$exe=$env:GALAXY_ICON_EXE
$source=$exe
$index=0
$w=New-Object -ComObject WScript.Shell
foreach($folder in @([Environment]::GetFolderPath('DesktopDirectory'),[Environment]::GetFolderPath('CommonDesktopDirectory'))) {
  foreach($link in (Get-ChildItem -LiteralPath $folder -Filter '*.lnk' -ErrorAction SilentlyContinue)) {
    $s=$w.CreateShortcut($link.FullName)
    if($s.TargetPath -eq $exe) {
      if($s.IconLocation) { $candidate=($s.IconLocation -split ',')[0].Trim('"'); if($candidate -notmatch 'anti.?cheat|battleye|launcher|start_protected') {$source=$candidate} }
      elseif($s.TargetPath) {$source=$s.TargetPath}
      break
    }
  }
}
try {$icon=[System.Drawing.Icon]::ExtractAssociatedIcon($source)} catch {$icon=[System.Drawing.Icon]::ExtractAssociatedIcon($exe)}
if($icon){$bitmap=$icon.ToBitmap();$bitmap.Save($env:GALAXY_ICON_OUT,[System.Drawing.Imaging.ImageFormat]::Png);$bitmap.Dispose();$icon.Dispose()}
"#;
        let _=Command::new("powershell.exe").creation_flags(0x08000000).args(["-NoProfile","-NonInteractive","-Command",script]).env("GALAXY_ICON_EXE",exe).env("GALAXY_ICON_GAME",name).env("GALAXY_ICON_OUT",&file).output().ok()?;
    }
    let b=image::open(file).ok()?.thumbnail(96,96).to_rgba8();
    Some(eg::ColorImage::from_rgba_unmultiplied([b.width() as usize,b.height() as usize],&b))
}
fn game_artwork(name: &str) -> Option<eg::ColorImage> {
    let cover = name.starts_with("cover:");
    let name = name.strip_prefix("cover:").unwrap_or(name);
    use std::io::Read;
    let cache = config_path().with_file_name("GameCache");
    let key: String = name.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '_' }).collect();
    let cache = cache.join(key);
    let file = cache.join(if cover {"cover.jpg"} else {"artwork.jpg"});
    let decode = |bytes: &[u8]| {
        let b = image::load_from_memory(bytes).ok()?.thumbnail(1200, 600).to_rgba8();
        Some(eg::ColorImage::from_rgba_unmultiplied([b.width() as usize,b.height() as usize], &b))
    };
    if let Ok(bytes) = fs::read(&file) { if let Some(im) = decode(&bytes) { return Some(im); } }
    let agent = ureq::AgentBuilder::new().timeout(Duration::from_secs(8)).build();
    let data: serde_json::Value = agent.get("https://store.steampowered.com/api/storesearch/").query("term",name).query("l","english").query("cc","US").call().ok()?.into_json().ok()?;
    let items = data["items"].as_array()?;
    let norm = |s:&str| s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>();
    let entry = items.iter().find(|v| v["name"].as_str().is_some_and(|n| norm(n)==norm(name))).or_else(|| items.iter().find(|v| v["name"].as_str().is_some_and(|n| norm(n).starts_with(&norm(name)))))?;
    let id = entry["id"].as_u64()?;
    let asset = if cover {"library_600x900.jpg"} else {"library_hero.jpg"};
    let url = format!("https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/{id}/{asset}");
    let mut bytes = Vec::new();
    agent.get(&url).call().or_else(|_|agent.get(&format!("https://cdn.cloudflare.steamstatic.com/steam/apps/{id}/{asset}")).call()).or_else(|_|agent.get(&format!("https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/{id}/header.jpg")).call()).ok()?.into_reader().take(8*1024*1024).read_to_end(&mut bytes).ok()?;
    let im = decode(&bytes)?;
    let _ = fs::create_dir_all(cache);
    let _ = fs::write(file,bytes);
    Some(im)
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
    yt: youtube::Login,
    yt_title: String,
    privacy: String,
    connecting: bool,
    key_thread: u32,
    updater: updates_ui::Updater,
    sharing: Option<Item>,
    destinations: Vec<share::Destination>,
    hook: [String; 3],
    hook_form: bool,
    hook_edit: Option<usize>,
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
    settings_page: usize,
    jobs: Sender<Item>,
    thumbs: Receiver<Thumb>,
    cache: HashMap<PathBuf, (f64, Option<eg::TextureHandle>)>,
    player: player::Player,
    marked: Vec<Item>,
    batch: Vec<Item>,
    export: Option<Receiver<Res<String>>>,
    remove: Option<Item>,
    properties: Option<(Item, String)>,
    share_after_export: bool,
    recording_key: Option<usize>,
    held_clip: Option<std::path::PathBuf>,
    game_edit: Option<usize>,
    games_view: bool,
    game_detail: String,
    game_search: String,
    game_sort: usize,
    icons: HashMap<String, Option<eg::TextureHandle>>,
    icon_tx: Sender<(String,Option<eg::ColorImage>)>,
    icon_rx: Receiver<(String,Option<eg::ColorImage>)>,
    artwork: HashMap<String, Option<eg::TextureHandle>>,
    artwork_tx: Sender<(String, Option<eg::ColorImage>)>,
    artwork_rx: Receiver<(String, Option<eg::ColorImage>)>,

    tray: bool,
    quit: bool,
}
impl App {
    fn new(ctx: &eg::Context) -> Self {
        let mut v = eg::Visuals::dark();
        v.panel_fill = DARK;
        v.widgets.noninteractive.fg_stroke.color = Color::from_gray(218);
        v.widgets.inactive.fg_stroke.color = Color::from_gray(226);
        v.window_fill = PANEL;
        v.selection.bg_fill = RED;
        v.hyperlink_color = Color::LIGHT_RED;
        v.widgets.active.bg_fill = RED;
        v.widgets.hovered.bg_fill = Color::from_gray(65);
        ctx.set_visuals(v);
        if let Some(root) = std::env::var_os("SystemRoot") {
            if let Ok(bytes) = fs::read(PathBuf::from(root).join("Fonts/segoeui.ttf")) {
                let mut fonts = eg::FontDefinitions::default();
                fonts.font_data.insert("Segoe UI".into(), eg::FontData::from_owned(bytes).into());
                fonts.families.entry(eg::FontFamily::Proportional).or_default().insert(0, "Segoe UI".into());
                ctx.set_fonts(fonts);
            }
        }
        ctx.style_mut(|s| {
            s.spacing.item_spacing = eg::vec2(10., 10.);
            s.spacing.button_padding = eg::vec2(13., 6.);
            s.text_styles
                .insert(eg::TextStyle::Body, eg::FontId::proportional(15.));
        });
        let (tx, keys) = mpsc::channel();
        let cfg = config();
        let (tab, sort) = fs::read(config_path().with_file_name("rust-view.json"))
            .ok()
            .and_then(|v| serde_json::from_slice::<(usize, usize)>(&v).ok())
            .filter(|(t, s)| *t < 4 && *s < 3)
            .unwrap_or_default();
        let key_thread = platform::keys(tx, ctx.clone(), cfg.shortcuts);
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

        let (artwork_tx, artwork_rx) = mpsc::channel();
        let (icon_tx,icon_rx)=mpsc::channel();
        let mut s = Self {
            yt: youtube::load(),
            yt_title: String::new(),
            privacy: "private".into(),
            connecting: false,
            key_thread,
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
            tab,
            filter: String::new(),
            sort,
            settings: false,
            settings_page: 0,
            jobs,
            thumbs,
            cache: HashMap::new(),
            player: Default::default(),
            marked: vec![],
            batch: vec![],
            export: None,
            remove: None,
            properties: None,
            share_after_export: false,
            recording_key: None,
            held_clip: None,
            game_edit: None,
            games_view: false, game_detail: String::new(), game_search: String::new(), game_sort: 0,
            artwork: HashMap::new(), artwork_tx, artwork_rx,
            icons:HashMap::new(),icon_tx,icon_rx,

            tray: true,
            quit: false,
            updater: Default::default(),
            sharing: None,
            destinations: share::load(),
            hook: Default::default(),
            hook_form: false,
            hook_edit: None,
        };
        if s.cfg.minimized {
            ctx.send_viewport_cmd(View::Minimized(true));
        }
        if s.updater.auto_check { s.updater.start(); }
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
            if self.cfg.notifications {
                platform::notify(self.key_thread, false);
                platform::chime(false);
            }
            self.refresh()
        }
        if self.pending.is_some_and(|t| t.elapsed().as_secs() > 25) {
            self.pending = None;
            self.status = "Replay save unconfirmed. Check the clips folder.".into();
            if self.cfg.notifications { platform::notify_state(self.key_thread, 3); }
            self.refresh()
        }
        while let Ok((name,im))=self.icon_rx.try_recv() { self.icons.insert(name.clone(),im.map(|im|ctx.load_texture(format!("icon-{name}"),im,Default::default()))); }
        while let Ok((name, im)) = self.artwork_rx.try_recv() {
            let tex = im.map(|im| ctx.load_texture(format!("art-{name}"), im, Default::default()));
            self.artwork.insert(name, tex);
        }
        while let Ok(t) = self.thumbs.try_recv() {
            let tex = t
                .image
                .map(|im| ctx.load_texture(t.path.to_string_lossy(), im, Default::default()));
            self.cache.insert(t.path, (t.seconds, tex));
        }
        if let Some(Ok(r)) = self.export.as_ref().map(|rx| rx.try_recv()) {
            if self.connecting {
                self.connecting = false;
                self.yt = youtube::load()
            }
            self.export = None;
            let saved = if self.share_after_export { r.as_ref().ok().and_then(|s| s.strip_prefix("Saved ")).map(PathBuf::from) } else { None };
            self.share_after_export = false;
            self.status = r.unwrap_or_else(|e| e);
            self.refresh();
            if let Some(path) = saved { if let Some(item) = self.items.iter().find(|i| i.path == path).cloned() { self.batch = vec![item.clone()]; self.sharing = Some(item); } }
        }
        if self.tick.elapsed() < Duration::from_secs(2) {
            return;
        }
        self.tick = Instant::now();
        self.targets = platform::targets(&self.cfg.custom);
        if self.selected != 0 && !self.targets.iter().any(|t| t.pid == self.selected) {
            self.selected = 0;
        }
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
        } else if self.cfg.auto && !self.paused && !self.settings && !self.updater.installing {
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
            if self.cfg.notifications { platform::notify_state(self.key_thread, 3); }
            return;
        };
        let r = match event {
            Event::Save => {
                if self.pending.is_some() {
                    return;
                }
                if self.cfg.notifications { platform::notify_state(self.key_thread, 2); }
                let r = e.save();
                if r.is_ok() {
                    self.pending = Some(Instant::now())
                }
                r
            }
            Event::Shot => {
                let r = e.shot();
                if r.is_ok() {
                    if self.cfg.notifications {
                        platform::notify(self.key_thread, true);
                        platform::chime(true);
                    }
                    self.refresh()
                }
                r
            }
            _ => return,
        };
        if r.is_err() && self.cfg.notifications { platform::notify_state(self.key_thread, 3); }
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
        if self.draft.shortcuts[0] == self.draft.shortcuts[1] {
            return Err("Pick different shortcuts for clips and screenshots".into());
        }
        if self.cfg.startup != self.draft.startup {
            platform::startup(self.draft.startup)?
        }
        let p = config_path();
        fs::create_dir_all(p.parent().unwrap()).map_err(err)?;
        fs::write(p, serde_json::to_vec_pretty(&self.draft).map_err(err)?).map_err(err)?;
        self.engine = None;
        if self.cfg.shortcuts != self.draft.shortcuts {
            platform::rebind(self.key_thread, self.draft.shortcuts)?
        }
        self.cfg = self.draft.clone();
        self.selected = 0;
        self.paused = false;
        self.settings = false;
        self.refresh();
        Ok("Settings saved".into())
    }
    fn preferences(&mut self, ui: &mut eg::Ui) {
        ui.heading(Text::new("Settings").size(26.).strong());
        ui.colored_label(MUTED, "Personalise Galaxy Clips");
        ui.add_space(12.);
        ui.horizontal_wrapped(|ui| {
            for (id, title) in ["General", "Capture", "Export", "Sharing", "Updates", "Custom Games"].iter().enumerate() {
                if button(ui, title, self.settings_page == id) { self.settings_page = id; }
            }
        });
        ui.separator();
        eg::TopBottomPanel::bottom("settings-actions").show_inside(ui, |ui| {
            ui.horizontal(|ui| {
                if button(ui, "Apply settings", true) {
                    self.status = self.save_settings().unwrap_or_else(|e| e);
                }
                if button(ui, "Cancel", false) { self.draft = self.cfg.clone(); self.settings = false; }
            });
        });
        eg::ScrollArea::vertical().id_salt("settings-pages").show(ui, |ui| {
            eg::Frame::new().fill(ui.visuals().window_fill).corner_radius(10).inner_margin(18).show(ui, |ui| {
                ui.set_min_width((ui.available_width() - 2.).max(0.));
                ui.spacing_mut().item_spacing = eg::vec2(10., 12.);
                match self.settings_page {
                    0 => {
        ui.heading("General");
        if button(ui, "Import v2.13 settings", false) {
            if let Some(old) = legacy_config() {
                let startup = self.draft.startup;
                self.draft = old;
                self.draft.startup = startup;
                self.status = "Previous settings loaded. Review and apply to save.".into()
            } else {
                self.status = "Could not read GalaxyClips/settings.json".into()
            }
        }
        ui.vertical(|ui| {
            ui.checkbox(&mut self.draft.show_game_artwork, "Show game artwork");
            ui.checkbox(&mut self.draft.startup, "Start with Windows");
            ui.checkbox(&mut self.draft.minimized, "Start minimized");
            ui.checkbox(
                &mut self.draft.notifications,
                "Save notifications and sounds",
            );
        });

        ui.separator();
        ui.heading("Themes");
        ui.horizontal_wrapped(|ui| {
            for (id,(name,_,_,a)) in THEMES.iter().enumerate() {
                if ui.selectable_label(self.draft.theme==id,*name).clicked() { self.draft.theme=id; }
                let (r,_) = ui.allocate_exact_size(eg::vec2(12.,12.),eg::Sense::hover());
                ui.painter().rect_filled(r,3.,Color::from_rgb(a[0],a[1],a[2]));
            }
        });
        ui.separator();
        ui.heading("Keyboard shortcuts");
        for id in 0..2 {
            ui.horizontal(|ui| {
                ui.label(if id == 0 { "Save replay" } else { "Screenshot" });
                if ui.button(if self.recording_key == Some(id) { "Press a key..." .into() } else { platform::shortcut(self.draft.shortcuts[id]) }).clicked() {
                    self.recording_key = Some(id);
                }
            });
        }
        if let Some(id) = self.recording_key {
            if ui.input(|i| i.key_pressed(eg::Key::Escape)) { self.recording_key = None; }
            else if let Some((key, mods)) = ui.input(|i| i.events.iter().find_map(|event| {
                if let eg::Event::Key { key, pressed: true, modifiers, .. } = event {
                    let name = format!("{key:?}");
                    let vk = if name.len() == 1 && name.as_bytes()[0].is_ascii_alphanumeric() { Some(name.as_bytes()[0] as u32) }
                    else if let Some(n) = name.strip_prefix('F').and_then(|n| n.parse::<u32>().ok()).filter(|n| (1..=24).contains(n)) { Some(111+n) }
                    else { name.strip_prefix("Num").and_then(|n| n.parse::<u32>().ok()).filter(|n| *n <= 9).map(|n| 48+n) };
                    vk.map(|v| (v, (modifiers.alt as u32) | ((modifiers.ctrl as u32)<<1) | ((modifiers.shift as u32)<<2)))
                } else { None }
            })) { self.draft.shortcuts[id] = [key, mods]; self.recording_key = None; }
        }

                    }
                    1 => {
        ui.heading("Capture settings");
        ui.label("Capture target");
        ui.add_enabled_ui(!self.live(), |ui| {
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
        });
        ui.add_space(8.);
        let d = &mut self.draft;
        ui.label("Recording format");
        eg::ComboBox::from_id_salt("recording-format").selected_text(d.recording_format.to_uppercase()).show_ui(ui, |ui| {
            for (ext, label) in [("mp4", "MP4"), ("mkv", "MKV"), ("mov", "MOV")] { ui.selectable_value(&mut d.recording_format, ext.to_owned(), label); }
        });
        ui.weak("MP4 is required for Discord video sharing. MKV is safer if recording is interrupted.");
        ui.label("Library folder");
        let mut root = d.root.to_string_lossy().into_owned();
        if ui
            .add(eg::TextEdit::singleline(&mut root).desired_width(ui.available_width().min(650.)))
            .changed()
        {
            d.root = root.into()
        }
        ui.checkbox(&mut d.auto, "Start replay when a recognised game opens");
        ui.separator();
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
        ui.horizontal_wrapped(|ui| {
            ui.label("Encoder");
            for (id, title) in [
                ("obs_x264", "CPU • x264"),
                ("obs_nvenc_h264_tex", "NVIDIA • H.264"),
                ("obs_nvenc_hevc_tex", "NVENC HEVC"),
                ("obs_nvenc_av1_tex", "NVENC AV1"),
            ] {
                ui.selectable_value(&mut d.encoder, id.into(), title);
            }
        });
        for (tag, field) in [("Canvas", &mut d.canvas), ("Output", &mut d.size)] {
            ui.horizontal_wrapped(|ui| {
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
        ui.colored_label(
            MUTED,
            "Replay memory limit 2 GB. A high bitrate may shorten long replays.",
        );

                    }
                    5 => {
        ui.heading("Custom Games");
        let mut games: Vec<(String,String)> = self.draft.custom.split([',',';','\n']).filter(|s| !s.is_empty()).map(|s| { let (p,n)=s.split_once('=').unwrap_or((s,s)); (p.trim().into(),n.trim().into()) }).collect();
        let mut remove = None;
        for (id,(process,name)) in games.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                ui.strong(if name.is_empty() {"New game"} else {name.as_str()});
                if ui.button("Edit").clicked() { self.game_edit = Some(id); }
            });
            if self.game_edit == Some(id) {
                ui.label("Executable"); ui.text_edit_singleline(process);
                ui.label("Display name"); ui.text_edit_singleline(name);
                ui.horizontal(|ui| {
                    if ui.button("Save").clicked() && !process.trim().is_empty() && !name.trim().is_empty() { self.game_edit = None; }
                    if ui.button("Remove").clicked() { remove = Some(id); }
                });
            }
            ui.separator();
        }
        if let Some(id)=remove { games.remove(id); self.game_edit=None; }
        if ui.button("+ Add game").clicked() { self.game_edit=Some(games.len()); games.push((String::new(),String::new())); }
        self.draft.custom=games.iter().map(|(p,n)|format!("{p}={n}")).collect::<Vec<_>>().join(",");
                    }
                    2 => {
        ui.heading("Export");
        player::Player::export_options(ui, &mut self.draft.export_edit);

                    }
                    3 => {
        eg::Frame::new().fill(Color::from_rgb(29,29,34)).corner_radius(10).inner_margin(16).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.heading(Text::new("Discord").color(Color::from_rgb(145,150,255)));
                    ui.weak("Share clips directly to your Discord servers.");
                });
                ui.with_layout(eg::Layout::right_to_left(eg::Align::Center), |ui| {
                    if button(ui, "+ Add destination", false) { self.hook = Default::default(); self.hook_edit = None; self.hook_form = true; }
                });
            });
            ui.separator();
            ui.label("Saved destinations");
            if self.destinations.is_empty() { ui.weak("No destinations yet"); }
            for (id,dest) in self.destinations.iter().enumerate() {
                eg::Frame::new().fill(Color::from_rgb(38,38,44)).corner_radius(8).inner_margin(10).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| { ui.strong(&dest.name); ui.weak("Discord webhook"); });
                        ui.with_layout(eg::Layout::right_to_left(eg::Align::Center), |ui| {
                            if ui.button("Edit").clicked() {
                                match share::edit_fields(dest) {
                                    Ok(fields) => { self.hook = fields; self.hook_edit = Some(id); self.hook_form = true; }
                                    Err(e) => self.status = e,
                                }
                            }
                        });
                    });
                });
            }
            if self.hook_form {
                ui.separator();
                ui.heading(if self.hook_edit.is_some() {"Edit destination"} else {"New destination"});
                for (id,title) in ["Destination name","Webhook URL","Discord user ID (optional)"].iter().enumerate() {
                    ui.label(*title);
                    ui.add(eg::TextEdit::singleline(&mut self.hook[id]).desired_width(ui.available_width().min(650.)).password(id == 1));
                }
                ui.horizontal(|ui| {
                    if let Some(id) = self.hook_edit {
                        if ui.button(Text::new("Remove").color(Color::LIGHT_RED)).clicked() {
                            let mut next = self.destinations.clone();
                            if id < next.len() { next.remove(id); match share::save(&next) {
                                Ok(m) => { self.destinations = next; self.status = m; self.hook_form = false; self.hook = Default::default(); self.hook_edit = None; }
                                Err(e) => self.status = e,
                            } }
                        }
                    }
                    if button(ui,"Cancel",false) { self.hook_form = false; self.hook = Default::default(); self.hook_edit = None; }
                    if self.hook_form && button(ui,"Save destination",true) {
                        match share::change(&mut self.destinations,self.hook_edit,&self.hook) {
                            Ok(m) => { self.status = m; self.hook_form = false; self.hook = Default::default(); self.hook_edit = None; }
                            Err(e) => self.status = e,
                        }
                    }
                });
            }
        });
        ui.add_space(12.);
        eg::Frame::new().fill(Color::from_rgb(29,29,34)).corner_radius(10).inner_margin(16).show(ui, |ui| {
            ui.heading(Text::new("YouTube").color(Color::LIGHT_RED));
            ui.weak("Upload clips directly to your YouTube channel.");
            ui.separator();
            if self.yt.refresh_token.is_empty() {
                ui.label("Google Desktop OAuth profile with YouTube Data API v3 enabled");
                ui.add(
                    eg::TextEdit::singleline(&mut self.yt.client_id)
                        .desired_width(ui.available_width().min(510.))
                        .hint_text("Desktop client ID"),
                );
                ui.add(
                    eg::TextEdit::singleline(&mut self.yt.client_secret)
                        .desired_width(ui.available_width().min(510.))
                        .password(true)
                        .hint_text("Desktop client secret"),
                );
                if ui
                    .add_enabled(
                        self.export.is_none(),
                        eg::Button::new("Sign in with Google"),
                    )
                    .clicked()
                {
                    self.connecting = true;
                    let (tx, rx) = mpsc::channel();
                    self.export = Some(rx);
                    let login = self.yt.clone();
                    thread::spawn(move || {
                        let _ = tx.send(login.connect());
                    });
                    self.status = "Complete sign-in in your browser".into();
                }
            } else {
                ui.colored_label(Color::LIGHT_GREEN, "Account connected");
                ui.weak("Signed in for YouTube uploads");
                if ui
                    .add_enabled(self.export.is_none(), eg::Button::new("Disconnect"))
                    .clicked()
                {
                    self.status = youtube::Login::forget().unwrap_or_else(|e| e);
                    self.yt = youtube::load()
                }
            }
        });

                    }
                    _ => {
        ui.heading("Updates");
        let busy = self.session() || self.export.is_some() || self.pending.is_some();
        if self.updater.show(ui, busy) {
            self.paused = true;
            self.stop();
            self.engine = None;
            self.updater.download();
        }

                    }
                }
            });
        });
    }
    fn controls(&mut self, ui: &mut eg::Ui) {
        let live = self.live();
        let ready = self.engine.as_ref().is_some_and(Engine::ready);
        let state = if ready {
            "CAPTURING"
        } else if live {
            "●  WAITING FOR VIDEO"
        } else if self.cfg.auto && !self.paused {
            "○  AUTO DETECT"
        } else {
            "○  IDLE"
        };
        let name = if live { self.engine.as_ref().unwrap().name.clone() } else { "Galaxy Clips".into() };
        if live && self.cfg.show_game_artwork && !self.artwork.contains_key(&name) {
            self.artwork.insert(name.clone(), None);
            let tx = self.artwork_tx.clone();
            let wake = ui.ctx().clone();
            let game = name.clone();
            thread::spawn(move || { let im = game_artwork(&game); let _ = tx.send((game, im)); wake.request_repaint(); });
        }
        if live && !self.icons.contains_key(&name) {
            if let Some(t)=self.targets.iter().find(|t|t.pid==self.active) {
                let exe=t.path.clone(); let game=name.clone(); let tx=self.icon_tx.clone(); let wake=ui.ctx().clone(); self.icons.insert(name.clone(),None);
                thread::spawn(move|| { let im=game_icon(&game,&exe); let _=tx.send((game,im)); wake.request_repaint(); });
            }
        }
        let bg = ui.visuals().panel_fill;
        let rect = eg::Rect::from_min_size(ui.next_widget_position(), eg::vec2(ui.available_width(), 130.));
        ui.painter().rect_filled(rect, 8., bg);
        if live && self.cfg.show_game_artwork {
            if let Some(Some(tex)) = self.artwork.get(&name) {
                let art = eg::Rect::from_min_max(eg::pos2(rect.left()+rect.width()*0.35,rect.top()),rect.max);
                let ratio = (art.width()/art.height()) / (tex.size()[0] as f32/tex.size()[1] as f32);
                let uv = if ratio > 1. { eg::Rect::from_min_max(eg::pos2(0.,0.5-0.5/ratio),eg::pos2(1.,0.5+0.5/ratio)) } else { eg::Rect::from_min_max(eg::pos2(0.5-0.5*ratio,0.),eg::pos2(0.5+0.5*ratio,1.)) };
                ui.painter().image(tex.id(),art,uv,Color::WHITE);
                let mut mesh = eg::Mesh::default();
                let fade = Color::from_rgba_unmultiplied(bg.r(),bg.g(),bg.b(),45);
                mesh.colored_vertex(art.left_top(),bg); mesh.colored_vertex(art.right_top(),fade);
                mesh.colored_vertex(art.right_bottom(),fade); mesh.colored_vertex(art.left_bottom(),bg);
                mesh.add_triangle(0,1,2); mesh.add_triangle(0,2,3);
                ui.painter().add(eg::Shape::mesh(mesh));
            }
        }
        ui.add_space(8.);
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(eg::vec2(42.,42.),eg::Sense::hover());
            ui.painter().rect_filled(r,7.,Color::from_gray(45));
            if let Some(Some(tex))=self.icons.get(&name) { ui.painter().image(tex.id(),r,eg::Rect::from_min_max(eg::pos2(0.,0.),eg::pos2(1.,1.)),Color::WHITE); } else { ui.painter().text(r.center(),eg::Align2::CENTER_CENTER,name.chars().take(2).collect::<String>().to_uppercase(),eg::FontId::proportional(17.),Color::WHITE); }
            ui.vertical(|ui| {
                ui.label(Text::new(&name).size(23.).strong());
                ui.horizontal(|ui| {
                    if ready { let (r,_) = ui.allocate_exact_size(eg::vec2(10.,10.),eg::Sense::hover()); ui.painter().circle_filled(r.center(),4.,RED); }
                    ui.label(Text::new(state).strong().color(Color::LIGHT_RED));
                    if ready { ui.label("• Replay active"); }
                });
            });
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
            if button(
                ui,
                &format!("{}   Save clip", platform::shortcut(self.cfg.shortcuts[0])),
                live,
            ) {
                self.action(Event::Save)
            }
            if button(
                ui,
                &format!("{}   Screenshot", platform::shortcut(self.cfg.shortcuts[1])),
                false,
            ) {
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
        ui.add_space((rect.bottom() - ui.next_widget_position().y).max(0.));
    }
    fn close_player(&mut self) {
        self.player = Default::default()
    }
    fn view_media(&mut self, ui: &mut eg::Ui) {
        let choice = self.player.show(ui, self.export.is_some());
        if matches!(choice, player::Action::None) {
            return;
        }
        if self.player.fullscreen {
            ui.ctx().send_viewport_cmd(View::Fullscreen(false))
        }
        if matches!(choice, player::Action::Save(_) | player::Action::SaveShare) {
            let replace = true;
            self.share_after_export = matches!(choice, player::Action::SaveShare);
            let file = self.player.item.clone().unwrap();
            let [a, b] = self.player.range;
            let edit = self.player.edit.clone();
            self.close_player();
            let (tx, rx) = mpsc::channel();
            self.export = Some(rx);
            let root = self.cfg.root.clone();
            thread::spawn(move || {
                let _ = tx.send(editor::export(&root, &file, a, b, replace, &edit));
            });
            self.status = "Exporting…".into();
            self.tab = 1;
        } else {
            self.close_player()
        }
    }
    fn request_game_art(&mut self, ui: &eg::Ui, key: String) {
        if self.artwork.contains_key(&key) { return; }
        self.artwork.insert(key.clone(),None);
        let tx=self.artwork_tx.clone(); let wake=ui.ctx().clone();
        thread::spawn(move || { let im=game_artwork(&key); let _=tx.send((key,im)); wake.request_repaint(); });
    }
    fn games_library(&mut self, ui: &mut eg::Ui) {
        if !self.game_detail.is_empty() {
            if ui.button("← All games").clicked() { self.game_detail.clear(); self.filter.clear(); self.marked.clear(); return; }
            let name=self.game_detail.clone();
            self.request_game_art(ui,name.clone());
            let (rect,_) = ui.allocate_exact_size(eg::vec2(ui.available_width(),170.),eg::Sense::hover());
            let bg=ui.visuals().window_fill;
            ui.painter().rect_filled(rect,10.,bg);
            if let Some(Some(tex))=self.artwork.get(&name) {
                let art=eg::Rect::from_min_max(eg::pos2(rect.left()+rect.width()*0.25,rect.top()),rect.max);
                let ratio=(art.width()/art.height())/(tex.size()[0] as f32/tex.size()[1] as f32);
                let uv=if ratio>1. {eg::Rect::from_min_max(eg::pos2(0.,0.5-0.5/ratio),eg::pos2(1.,0.5+0.5/ratio))}else{eg::Rect::from_min_max(eg::pos2(0.5-0.5*ratio,0.),eg::pos2(0.5+0.5*ratio,1.))};
                ui.painter().image(tex.id(),art,uv,Color::WHITE);
                let mut mesh=eg::Mesh::default();
                mesh.colored_vertex(art.left_top(),bg); mesh.colored_vertex(art.right_top(),Color::TRANSPARENT);
                mesh.colored_vertex(art.right_bottom(),Color::TRANSPARENT); mesh.colored_vertex(art.left_bottom(),bg);
                mesh.add_triangle(0,1,2); mesh.add_triangle(0,2,3); ui.painter().add(eg::Shape::mesh(mesh));
            }
            let count=self.items.iter().filter(|i|i.game==name).count();
            let bytes:u64=self.items.iter().filter(|i|i.game==name).map(|i|i.bytes).sum();
            ui.painter().text(rect.left_top()+eg::vec2(18.,40.),eg::Align2::LEFT_TOP,&name,eg::FontId::proportional(28.),ui.visuals().text_color());
            ui.painter().text(rect.left_top()+eg::vec2(18.,82.),eg::Align2::LEFT_TOP,format!("{count} files • {:.2} GB",bytes as f64/1e9),eg::FontId::proportional(15.),ui.visuals().text_color());
            ui.horizontal_wrapped(|ui| { for (id,title) in TABS.iter().enumerate() { if button(ui,title,self.tab==id) {self.tab=id; self.marked.clear();} } });
            self.filter=name;
            self.gallery(ui);
            return;
        }
        let mut games:Vec<String>=self.items.iter().map(|i|i.game.clone()).chain(self.targets.iter().filter_map(|t|t.game.clone())).collect();
        games.sort_by_key(|s|s.to_lowercase()); games.dedup_by(|a,b|a.eq_ignore_ascii_case(b));
        ui.heading("Games");
        ui.horizontal_wrapped(|ui| {
            ui.label(format!("All games ({})",games.len()));
            ui.add(eg::TextEdit::singleline(&mut self.game_search).hint_text("Search games").desired_width(180.));
            let sorts=["Alphabetical","Recently recorded","Most files","Storage used"];
            eg::ComboBox::from_id_salt("games-sort").selected_text(sorts[self.game_sort]).show_ui(ui,|ui|{for (id,s) in sorts.iter().enumerate(){ui.selectable_value(&mut self.game_sort,id,*s);}});
        });
        games.retain(|n|n.to_lowercase().contains(&self.game_search.to_lowercase()));
        match self.game_sort {
            1=>games.sort_by_key(|n|std::cmp::Reverse(self.items.iter().filter(|i|i.game==*n).map(|i|i.date).max())),
            2=>games.sort_by_key(|n|std::cmp::Reverse(self.items.iter().filter(|i|i.game==*n).count())),
            3=>games.sort_by_key(|n|std::cmp::Reverse(self.items.iter().filter(|i|i.game==*n).map(|i|i.bytes).sum::<u64>())),
            _=>{}
        }
        eg::ScrollArea::vertical().id_salt("games-library").show(ui,|ui|{
            let cols=((ui.available_width()/160.).floor() as usize).max(1);
            for row in games.chunks(cols) {
                ui.columns(cols,|columns|{
                    for (col,name) in columns.iter_mut().zip(row) {
                        let key=format!("cover:{name}");
                        if col.is_rect_visible(eg::Rect::from_min_size(col.next_widget_position(),eg::vec2(col.available_width(),250.))) {self.request_game_art(col,key.clone());}
                        let w=col.available_width();
                        let (r,response)=col.allocate_exact_size(eg::vec2(w,w*1.5),eg::Sense::click());
                        col.painter().rect_filled(r,8.,col.visuals().window_fill);
                        if let Some(Some(tex))=self.artwork.get(&key) {eg::Image::new(tex).corner_radius(8).paint_at(col,r);}
                        else {col.painter().text(r.center(),eg::Align2::CENTER_CENTER,name,eg::FontId::proportional(14.),col.visuals().text_color());}
                        if response.clicked(){self.game_detail=name.clone();self.tab=0;self.marked.clear();}
                        response.context_menu(|ui|{if ui.button("Retry artwork").clicked(){self.artwork.remove(&key);self.artwork.remove(name);ui.close_menu();}});
                        col.label(name);
                    }
                });
            }
        });
    }
    fn gallery(&mut self, ui: &mut eg::Ui) {
        if !ui.input(|s| s.pointer.primary_down() || s.pointer.any_released()) { self.held_clip = None; }
        let mut select_all = false;
        ui.horizontal_wrapped(|ui| {
            ui.heading(TABS[self.tab]);
            let games: std::collections::BTreeSet<String> = self.items.iter().filter(|i| i.tab == self.tab).map(|i| i.game.clone()).collect();
            if !self.games_view { eg::ComboBox::from_id_salt("game-filter").width(165.).selected_text(if self.filter.is_empty() { "All games" } else { &self.filter }).show_ui(ui, |ui| {
                ui.selectable_value(&mut self.filter, String::new(), "All games");
                for game in games { ui.selectable_value(&mut self.filter, game.clone(), game); }
            });
            }
            let sorts = ["Newest", "Largest", "Longest"];
            eg::ComboBox::from_id_salt("sort")
                .width(90.)
                .selected_text(sorts[self.sort])
                .show_ui(ui, |ui| {
                    for (id, n) in sorts.iter().enumerate() {
                        ui.selectable_value(&mut self.sort, id, *n);
                    }
                });
            select_all = ui
                .button("Select all")
                .on_hover_text("Ctrl-click or hold a thumbnail to select individual clips")
                .clicked();
            if ui.button("Open folder").clicked() {
                let _ = Command::new("explorer.exe").arg(&self.cfg.root).spawn();
            }
        });
        let q = self.filter.to_lowercase();
        let mut list: Vec<_> = self
            .items
            .iter()
            .filter(|i| {
                i.tab == self.tab && (q.is_empty() || i.game.to_lowercase() == q)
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
        self.marked
            .retain(|m| list.iter().any(|x| m.path == x.path && m.date == x.date));
        if select_all {
            self.marked = list.clone()
        }
        if !self.marked.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.label(format!("{} selected", self.marked.len()));
                if ui.button("Clear").clicked() {
                    self.marked.clear()
                } else if ui.button("Remove selected").clicked() {
                    self.batch = self.marked.clone();
                    self.remove = self.batch.first().cloned()
                } else if ui.button("Share selected").clicked() {
                    self.batch = self.marked.clone();
                    self.sharing = self.batch.first().cloned()
                }
            });
        }
        if list.is_empty() {
            ui.add_space(50.);
            ui.vertical_centered(|ui| {
                ui.heading("No matching files");
                ui.colored_label(
                    MUTED,
                    format!(
                        "Start replay and press {} for clips or {} for screenshots.",
                        platform::shortcut(self.cfg.shortcuts[0]),
                        platform::shortcut(self.cfg.shortcuts[1])
                    ),
                );
            });
            return;
        }
        for i in &list {
            if !self.cache.contains_key(&i.path) {
                self.cache.insert(i.path.clone(), (0., None));
                let _ = self.jobs.send(i.clone());
            }
        }
        gallery::grid(ui, &list, |ui, i| {
            let (seconds, tex) = self.cache.get(&i.path).unwrap();
            let sec = *seconds;
            let (rect, click) = gallery::preview(ui);
            ui.painter().rect_filled(rect, 8, Color::BLACK);
            if let Some(t) = tex {
                eg::Image::new(t).corner_radius(8).paint_at(ui, rect)
            }
            let caption = if i.tab == 3 {
                "View".into()
            } else {
                format!("{}:{:02}", sec as u64 / 60, sec as u64 % 60)
            };
            let badge = eg::Rect::from_min_size(
                rect.right_bottom() + eg::vec2(-77., -31.),
                eg::vec2(69., 23.),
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
            if click.hovered() && i.tab != 3 {
                let p = ui.painter();
                let c = rect.center();
                p.circle_filled(c, 19., Color::from_black_alpha(175));
                p.add(eg::Shape::convex_polygon(
                    vec![
                        c + eg::vec2(-5., -8.),
                        c + eg::vec2(8., 0.),
                        c + eg::vec2(-5., 8.),
                    ],
                    Color::WHITE,
                    eg::Stroke::NONE,
                ));
            }
            let marked = self.marked.iter().position(|x| x.path == i.path);
            if marked.is_some() {
                ui.painter()
                    .rect_stroke(rect, 8, eg::Stroke::new(3.0_f32, RED), eg::StrokeKind::Inside);
            }
            let held = click.is_pointer_button_down_on()
                && ui.input(|s| {
                    s.pointer.button_down(eg::PointerButton::Primary)
                        && s.pointer
                            .press_start_time()
                            .is_some_and(|t| s.time - t > 0.45)
                });
            if held && self.held_clip.is_none() {
                self.held_clip = Some(i.path.clone());
                if marked.is_none() { self.marked.push(i.clone()); }
            }
            if click.on_hover_text(i.path.to_string_lossy()).clicked() {
                if self.held_clip.as_ref() == Some(&i.path) {
                    self.held_clip = None;
                } else if !self.marked.is_empty() || ui.input(|s| s.modifiers.ctrl) {
                    if let Some(pos) = marked {
                        self.marked.remove(pos);
                    } else {
                        self.marked.push(i.clone())
                    }
                } else {
                    self.player.open(ui.ctx(), i.clone(), sec, i.tab == 3); self.player.edit = self.cfg.export_edit.clone()
                }
            }
            use gallery::Action;
            match gallery::footer(ui, &i.game, &format!("{}\n{:.2} MB",clip_timestamp(i.date),i.bytes as f64 / 1e6), i.tab == 3) {
                Some(Action::Filter) => self.filter = i.game.clone(),
                Some(Action::Trim) => { self.player.open(ui.ctx(), i.clone(), sec, false); self.player.edit = self.cfg.export_edit.clone(); },
                Some(Action::Locate) => {
                    let _ = Command::new("explorer.exe")
                        .arg("/select,")
                        .arg(&i.path)
                        .spawn();
                }
                Some(Action::Share) => {
                    self.batch = vec![i.clone()];
                    self.sharing = Some(i.clone())
                }
                Some(Action::Properties) => {
                    let details = command("ffprobe").args(["-v", "error", "-show_entries", "format=duration,format_name,bit_rate:stream=codec_type,codec_name,width,height,avg_frame_rate,sample_rate,channels", "-of", "default"]).arg(&i.path).output().ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_else(|| "Media metadata unavailable".into());
                    self.properties = Some((i.clone(), details));
                }
                Some(Action::Remove) => {
                    self.batch = vec![i.clone()];
                    self.remove = Some(i.clone())
                }
                None => {}
            }
        });
    }
    fn dialogs(&mut self, ctx: &eg::Context) {
        if let Some(i) = self.sharing.clone() {
            eg::SidePanel::right("share-media").default_width(360.).resizable(true).show(ctx, |ui| {
                ui.spacing_mut().item_spacing = eg::vec2(10., 9.);
                ui.heading("Share your highlights");
                ui.colored_label(MUTED, "Choose a destination or share the original file.");
                ui.separator();
                if self.batch.len() > 1 {
                    ui.label(format!("{} selected files", self.batch.len()));
                } else {
                    ui.label(i.path.file_name().unwrap().to_string_lossy());
                }
                ui.colored_label(MUTED, format!("{:.1} MB total", self.batch.iter().map(|x| x.bytes as f64).sum::<f64>() / 1048576.));
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Copy file path").clicked() {
                        ui.ctx().copy_text(self.batch.iter().map(|x| x.path.to_string_lossy().into_owned()).collect::<Vec<_>>().join("\n"));
                        self.status = "File path copied".into();
                    }
                    if ui.button("Open file location").clicked() {
                        let _ = command("explorer").arg(format!("/select,{}", i.path.display())).spawn();
                    }
                });
                ui.separator();
                ui.label(Text::new("Discord").size(19.).strong().color(Color::from_rgb(139, 151, 255)));
                ui.colored_label(MUTED, "Send to your saved channels • 20 MB per file");
                if self.destinations.is_empty() { ui.weak("No destinations yet. Add a webhook in Settings → Sharing."); }
                if self.batch.iter().any(|x| x.bytes > 20 * 1024 * 1024) {
                    ui.label("Trim to 20 MB or less for Discord.");
                }
                if self.batch.iter().any(|x| !share::discord_format(x)) { ui.colored_label(Color::LIGHT_RED, "Discord video uploads require MP4."); }
                let mut forget = None;
                for (id, dest) in self.destinations.iter().enumerate() {
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(
                                self.batch.iter().all(|x| x.bytes <= 20 * 1024 * 1024 && share::discord_format(x))
                                    && self.export.is_none(),
                                eg::Button::new(format!("Send to {}", dest.name)).fill(Color::from_rgb(70, 80, 165)).min_size(eg::vec2(280., 36.)),
                            )
                            .clicked()
                        {
                            let (tx, rx) = mpsc::channel();
                            self.export = Some(rx);
                            let d = dest.clone();
                            let files = self.batch.clone();
                            thread::spawn(move || {
                                let n = files.len();
                                for (index, file) in files.into_iter().enumerate() {
                                    if let Err(e) = share::send(d.clone(), file) {
                                        let _ = tx.send(Err(format!("Sent {index}/{n}. {e}")));
                                        return;
                                    }
                                    if index + 1 < n {
                                        thread::sleep(Duration::from_millis(1500));
                                    }
                                }
                                let _ = tx.send(Ok(format!("Sent {n} files to {}", d.name)));
                            });
                            self.sharing = None;
                            self.status = "Uploading to Discord…".into()
                        }
                        if ui.small_button("Remove").clicked() {
                            forget = Some(id);
                        }
                    });
                }
                if let Some(id) = forget {
                    self.destinations.remove(id);
                    self.status = share::save(&self.destinations).unwrap_or_else(|e| e);
                    self.hook[0].clear();
                }
                ui.separator();
                ui.label(Text::new("YouTube").size(19.).strong().color(Color::LIGHT_RED));
                ui.colored_label(MUTED, "Upload videos with your preferred visibility.");
                if self.yt.refresh_token.is_empty() {
                    ui.colored_label(MUTED, "Connect in Settings → YouTube account");
                } else if self.batch.iter().all(|i| i.tab != 3) {
                    ui.add(
                        eg::TextEdit::singleline(&mut self.yt_title)
                            .hint_text("Video title")
                            .char_limit(88),
                    );
                    ui.horizontal(|ui| {
                        for p in ["private", "unlisted", "public"] {
                            ui.selectable_value(&mut self.privacy, p.into(), p);
                        }
                    });
                    if ui
                        .add_enabled(
                            self.export.is_none(),
                            eg::Button::new(format!(
                                "Upload {} • {}",
                                self.batch.len(),
                                self.privacy
                            )).fill(RED).min_size(eg::vec2(280., 36.)),
                        )
                        .clicked()
                    {
                        let (tx, rx) = mpsc::channel();
                        self.export = Some(rx);
                        let login = self.yt.clone();
                        let files = self.batch.clone();
                        let visibility = self.privacy.clone();
                        let title = self.yt_title.clone();
                        thread::spawn(move || {
                            let _ = tx.send(login.send(files, &visibility, &title));
                        });
                        self.sharing = None;
                        self.status = "Uploading to YouTube…".into();
                        self.privacy = "private".into();
                        self.yt_title.clear()
                    }
                }
                if self.batch.iter().any(|i| i.tab == 3) { ui.weak("YouTube uploads require video files."); }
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
        if let Some((i, details)) = self.properties.clone() {
            let mut open = true;
            eg::SidePanel::right("clip-properties").default_width(320.).show(ctx, |ui| {
                if ui.button("Close properties").clicked() { open = false; }
                ui.heading(&i.game);
                ui.label(format!("File timestamp: {}", clip_timestamp(i.date)));
                ui.label(format!("Size: {:.2} MB", i.bytes as f64 / 1e6));
                ui.label(i.path.to_string_lossy());
                ui.separator();
                eg::ScrollArea::vertical().max_height(320.).show(ui, |ui| { for line in details.lines() {
                    if let Some((key,value)) = line.split_once('=') {
                        let label = match key { "codec_name"=>"Codec", "codec_type"=>"Stream", "width"=>"Width", "height"=>"Height", "avg_frame_rate"=>"Frame rate", "sample_rate"=>"Sample rate", "channels"=>"Channels", "format_name"=>"Format", "duration"=>"Duration (s)", "bit_rate"=>"Bitrate (bps)", _=>key };
                        ui.horizontal_wrapped(|ui| { ui.colored_label(MUTED,label); ui.label(value); });
                    }
                } });
            });
            if !open { self.properties = None; }
        }
        if let Some(i) = self.remove.clone() {
            eg::Window::new("Move to recovery?")
                .collapsible(false)
                .show(ctx, |ui| {
                    if self.batch.len() > 1 {
                        ui.label(format!(
                            "Move all {} selected files to .Recovery?",
                            self.batch.len()
                        ));
                    } else {
                        ui.label(i.path.to_string_lossy());
                    }
                    if button(ui, "Move to recovery", true) {
                        self.close_player();
                        let n = self.batch.len();
                        let count = self
                            .batch
                            .iter()
                            .filter(|x| {
                                fs::metadata(&x.path).is_ok_and(|m| {
                                    m.len() == x.bytes && m.modified().ok() == Some(x.date)
                                }) && archive(&self.cfg.root, x).is_ok()
                            })
                            .count();
                        self.status = format!("Moved {count}/{n} files to .Recovery");
                        self.marked.clear();
                        self.remove = None;
                        self.refresh()
                    }
                    if button(ui, "Cancel", false) {
                        self.remove = None
                    }
                });
        }
    }
}
impl Drop for App {
    fn drop(&mut self) {
        let file = config_path().with_file_name("rust-view.json");
        let _ = fs::create_dir_all(file.parent().unwrap());
        let _ = fs::write(file, json!([self.tab, self.sort]).to_string());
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
            eg::CentralPanel::default().show(ctx, |ui| {
                ui.heading("Installing Galaxy Clips update");
                ui.spinner();
                ui.label(self.updater.message());
            });
            return;
        }
        ctx.set_visuals(palette(if self.settings {self.draft.theme} else {self.cfg.theme}));
        self.poll(ctx);
        if ctx.input(|i| i.viewport().close_requested()) && !self.quit && self.tray {
            ctx.send_viewport_cmd(View::CancelClose);
            ctx.send_viewport_cmd(View::Visible(false))
        }
        if self.player.item.is_some() && ctx.input(|i| i.viewport().close_requested()) {
            self.close_player();
            ctx.send_viewport_cmd(View::Fullscreen(false));
        }
        if self.player.item.is_some() {
            eg::CentralPanel::default()
                .frame(eg::Frame::new().fill(ctx.style().visuals.panel_fill).inner_margin(15))
                .show(ctx, |ui| self.view_media(ui));
            return;
        }
        eg::SidePanel::left("navigation")
            .resizable(false)
            .exact_width(210.)
            .frame(eg::Frame::new().fill(ctx.style().visuals.window_fill).inner_margin(16))
            .show(ctx, |ui| {
                ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            ui.label(Text::new("GALAXY").size(20.).strong().color(Color::WHITE));
                            ui.label(Text::new("CLIPS").size(20.).strong().color(RED));
                        });
                        ui.add_space(10.);
                        ui.horizontal(|ui| {
                            ui.colored_label(MUTED, "LIBRARY");
                            ui.with_layout(eg::Layout::right_to_left(eg::Align::Center), |ui| {
                                if ui.small_button("↻").on_hover_text("Refresh library").clicked() { self.refresh(); }
                            });
                        });
                        for (id, title) in TABS.iter().enumerate() {
                            let count = self.items.iter().filter(|i| i.tab == id).count();
                            let active = self.tab == id && !self.settings && !self.games_view;
                            let fill = if active {
                                Color::from_rgb(72, 25, 35)
                            } else {
                                Color::TRANSPARENT
                            };
                            let response = ui
                                .add_sized(
                                    [ui.available_width(), 35.],
                                    eg::Button::new(
                                        Text::new(format!("     {title}    {count}")).strong().color(if active {
                                            Color::LIGHT_RED
                                        } else {
                                            Color::WHITE
                                        }),
                                    )
                                    .fill(fill)
                                    .corner_radius(8),
                                );
                            library_icon(ui, response.rect, id, if active { Color::LIGHT_RED } else { MUTED });
                            if response.clicked() {
                                if self.tab != id || self.games_view { self.filter.clear(); self.marked.clear(); }
                                self.games_view = false;
                                self.tab = id;
                                self.settings = false;
                            }
                        }
                        if ui.add_sized([ui.available_width(),35.],eg::Button::new("Games").fill(if self.games_view && !self.settings {RED} else {Color::TRANSPARENT})).clicked() {
                            self.games_view=true; self.settings=false; self.game_detail.clear(); self.filter.clear(); self.marked.clear();
                        }
                        ui.add_space((ui.available_height() - if self.updater.available() { 215. } else { 185. }).max(0.));
                        ui.separator();
                        if ui.add_sized([ui.available_width(), 36.], eg::Button::new("Settings").fill(if self.settings { RED } else { Color::TRANSPARENT }).corner_radius(8)).clicked() {
                            self.draft = self.cfg.clone();
                            self.settings = true
                        }
                        ui.separator();
                        ui.colored_label(MUTED, "REPLAY HOTKEY");
                        ui.label(
                            Text::new(platform::shortcut(self.cfg.shortcuts[0]))
                                .strong()
                                .size(18.)
                                .color(Color::LIGHT_RED),
                        );
                        if self.updater.available() && ui.button(Text::new("↓ Update available").strong().color(Color::LIGHT_RED)).clicked() {
                            self.draft = self.cfg.clone();
                            self.settings = true;
                            self.settings_page = 4;
                        }
                        ui.colored_label(MUTED, format!("v{}", update::VERSION));
                    });
            });
        eg::TopBottomPanel::bottom("info")
            .frame(eg::Frame::new().fill(ctx.style().visuals.window_fill).inner_margin(12))
            .show(ctx, |ui| {
                ui.label(&self.status);
                if !self.warning.is_empty() {
                    ui.colored_label(Color::LIGHT_RED, &self.warning);
                }
            });
        self.dialogs(ctx);
        eg::CentralPanel::default()
            .frame(eg::Frame::new().fill(ctx.style().visuals.panel_fill).inner_margin(20))
            .show(ctx, |ui| {
                if self.settings {
                    self.preferences(ui);
                } else {
                    self.controls(ui);
                    ui.separator();
                    if self.games_view { self.games_library(ui); } else { self.gallery(ui); }
                }
            });


    }
}
pub fn run() -> eframe::Result {
    let mut viewport = eg::ViewportBuilder::default()
        .with_inner_size([1380., 850.])
        .with_min_inner_size([980., 650.]);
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
