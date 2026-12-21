use super::*;
use std::{collections::BTreeMap, io::Read, os::windows::process::CommandExt};

pub(super) const ICON: usize = 0;
pub(super) const COVER: usize = 1;
pub(super) const BANNER: usize = 2;
const LABELS: [&str; 3] = ["Icon", "Cover", "Banner"];

fn key(name: &str) -> String {
    name.trim().to_lowercase()
}

fn directory(name: &str) -> PathBuf {
    use sha2::{Digest, Sha256};
    config_path().with_file_name("Artwork").join(format!("{:x}", Sha256::digest(key(name).as_bytes())))
}

fn normalize(title: &str) -> String {
    title.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

fn steam_id(data: &Value, name: &str) -> Option<u64> {
    let title = normalize(name);
    if title.is_empty() || title == "desktop" { return None; }
    let mut hits = data["items"].as_array()?.iter()
        .filter(|v| v["type"].as_str().unwrap_or("app") == "app")
        .filter(|v| v["name"].as_str().is_some_and(|n| normalize(n) == title))
        .filter_map(|v| v["id"].as_u64());
    let id = hits.next()?;
    hits.next().is_none().then_some(id)
}

fn decode(bytes: &[u8], slot: usize) -> Option<eg::ColorImage> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(192 * 1024 * 1024);
    reader.limits(limits);
    let (w,h) = [(128,128),(480,720),(1600,600)][slot];
    let b = reader.decode().ok()?.resize_to_fill(w,h,image::imageops::FilterType::Triangle).to_rgba8();
    Some(eg::ColorImage::from_rgba_unmultiplied([w as usize,h as usize], &b))
}

fn read_image(path: &Path, slot: usize) -> Option<eg::ColorImage> {
    if path.metadata().ok()?.len() > 24*1024*1024 { return None; }
    decode(&fs::read(path).ok()?, slot)
}

fn manual(name: &str, slot: usize) -> PathBuf {
    directory(name).join(format!("custom-{slot}"))
}

fn choose(name: &str, slot: usize) -> Res<Option<eg::ColorImage>> {
    let dialog = r#"
Add-Type -AssemblyName System.Windows.Forms
[Console]::OutputEncoding = New-Object System.Text.UTF8Encoding($false)
$d = New-Object System.Windows.Forms.OpenFileDialog
$d.Filter = 'Artwork|*.jpg;*.jpeg;*.png;*.ico'
if ($d.ShowDialog() -eq 'OK') { [Console]::Write($d.FileName) }
"#;
    let r = Command::new("powershell.exe").creation_flags(0x08000000)
        .args(["-NoProfile","-STA","-Command",dialog]).output().map_err(|e| e.to_string())?;
    if !r.status.success() { return Err("Could not open the artwork picker".into()); }
    if r.stdout.is_empty() { return Ok(None); }
    let path = PathBuf::from(String::from_utf8(r.stdout).map_err(|e| e.to_string())?);
    if path.metadata().map_err(|e| e.to_string())?.len() > 24*1024*1024 {
        return Err("Choose an image under 24 MB".into());
    }
    let bytes = fs::read(path).map_err(|e| e.to_string())?;
    let image = decode(&bytes,slot).ok_or("Cannot read image. Try PNG or JPEG up to 8192 pixels.")?;
    let file = manual(name,slot);
    let temp = file.with_extension("tmp");
    fs::create_dir_all(directory(name)).and_then(|_| fs::write(&temp,bytes))
        .and_then(|_| fs::rename(temp,file)).map_err(|e| e.to_string())?;
    Ok(Some(image))
}
fn game_icon(name:&str, exe:&str) -> Option<eg::ColorImage> {
    let dir=directory(name);
    let file=dir.join("icon-v2.png");
    if !file.exists() {
        let lower=exe.to_lowercase();
        if exe.is_empty() || ["easyanticheat","easy_anticheat","battleye","launcher.exe","start_protected"].iter().any(|s|lower.contains(*s)) { return None; }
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

// Read the manifest for the actual install directory, including secondary Steam libraries.
fn installed_id(exe: &str, name: &str) -> Option<u64> {
    let apps = Path::new(exe).ancestors().find(|p| p.ends_with("steamapps"))?;
    let folder = Path::new(exe).strip_prefix(apps.join("common")).ok()?.iter().next()?.to_str()?;
    for entry in fs::read_dir(apps).ok()?.flatten() {
        let path = entry.path();
        if !path.extension().is_some_and(|ext| ext == "acf") { continue; }
        let Ok(data) = fs::read_to_string(path) else { continue };
        let field = |key: &str| data.lines().find_map(|line| {
            let mut parts = line.split('"');
            (parts.nth(1)? == key).then(|| parts.nth(1)).flatten()
        });
        if field("installdir").is_some_and(|s| s.eq_ignore_ascii_case(folder))
            && field("name").is_some_and(|s| normalize(s) == normalize(name)) {
            return field("appid")?.parse().ok();
        }
    }
    None
}

fn steam_cache(id: u64, slot: usize) -> Option<eg::ColorImage> {
    let root = PathBuf::from(std::env::var_os("ProgramFiles(x86)")?)
        .join("Steam").join("appcache").join("librarycache");
    let asset = if slot == COVER { "library_600x900" } else { "library_hero" };
    for file in [root.join(format!("{id}_{asset}.jpg")),root.join(id.to_string()).join(format!("{asset}.jpg"))] {
        if let Some(im) = read_image(&file,slot) { return Some(im); }
    }
    let files = fs::read_dir(root.join(id.to_string())).ok()?;
    for entry in files.flatten() {
        let file = entry.path();
        if !file.is_file() { continue; }
        let Ok((w,h)) = image::image_dimensions(&file) else { continue };
        if (slot == COVER && w >= 300 && u64::from(w)*3 == u64::from(h)*2) ||
           (slot == BANNER && w >= 960 && w as f32 / h as f32 > 2.6) {
            if let Some(im) = read_image(&file,slot) { return Some(im); }
        }
    }
    None
}

fn fetch(agent: &ureq::Agent, url: &str, slot: usize, file: &Path) -> Option<eg::ColorImage> {
    let url = url::Url::parse(url).ok()?;
    let host = url.host_str()?;
    if url.scheme() != "https" || !(host.ends_with(".steamstatic.com") || host.ends_with(".steamusercontent.com")) { return None; }
    let mut bytes = Vec::new();
    agent.get(url.as_str()).call().ok()?.into_reader().take(12*1024*1024).read_to_end(&mut bytes).ok()?;
    let im = decode(&bytes,slot)?;
    let _ = fs::write(file,bytes);
    Some(im)
}

struct Job {
    name: String,
    exe: String,
    sample: Option<Item>,
    force: bool,
    online: bool,
}

enum EventArt {
    Image(String,usize,eg::ColorImage,&'static str),
    Done(String),
}

fn lookup(job: Job, send: impl Fn(EventArt)) {
    let Job { name, exe, sample, force, online } = job;
    let dir = directory(&name);
    let _ = fs::create_dir_all(&dir);
    let mut missing = [true;3];
    let mut custom = [false;3];
    let emit = |slot, image, source| send(EventArt::Image(key(&name),slot,image,source));
    for slot in [BANNER,COVER,ICON] {
        if let Some(im) = read_image(&manual(&name,slot),slot) {
            emit(slot,im,"Custom");
            custom[slot] = true;
        } else if slot == ICON {
            let Some(im) = game_icon(&name,&exe) else { continue };
            emit(slot,im,"Windows");
        } else if let Some(im) = read_image(&dir.join(format!("steam-{slot}")),slot) {
            emit(slot,im,"Steam");
        } else { continue; }
        missing[slot] = false;
    }
    if !online { return; }
    if (missing[BANNER] || missing[COVER]) && key(&name) != "desktop" {
        if let Some(im) = sample.and_then(|i| thumbnail(i).image) {
            // Keep a local fallback only in memory. Never upload capture data.
            for slot in [BANNER,COVER] {
                if missing[slot] { emit(slot,im.clone(),"Capture"); }
            }
        }
    }
    if matches!(key(&name).as_str(),"desktop"|"fivem"|"unknown"|"display capture") { return; }
    let wants = |s: usize| missing[s] || (force && !custom[s]);
    if !wants(BANNER) && !wants(COVER) { return; }
    let agent = ureq::AgentBuilder::new().timeout(Duration::from_secs(6)).build();
    let id = installed_id(&exe,&name).or_else(|| {
        let data = agent.get("https://store.steampowered.com/api/storesearch/")
            .query("term",&name).query("l","english").query("cc","US").call().ok()?.into_json().ok()?;
        steam_id(&data,&name)
    });
    let Some(id) = id else { return };
    let base = format!("https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/{id}");
    for (slot,asset) in [(BANNER,"library_hero.jpg"),(COVER,"library_600x900.jpg")] {
        if !wants(slot) { continue; }
        if let Some(im) = steam_cache(id,slot) {
            emit(slot,im,"Steam library");
            continue;
        }
        let file = dir.join(format!("steam-{slot}"));
        let mut image = [format!("{base}/{asset}"),format!("https://cdn.cloudflare.steamstatic.com/steam/apps/{id}/{asset}")]
            .iter().find_map(|u| fetch(&agent,u,slot,&file));
        if image.is_none() && missing[slot] {
            // Newer Steam titles may have hashed asset paths.
            let details = agent.get("https://store.steampowered.com/api/appdetails")
                .query("appids",&id.to_string()).call().ok().and_then(|r|r.into_json::<Value>().ok());
            if let Some(data) = details {
                let game = &data[id.to_string()]["data"];
                image = ["header_image","background_raw","background"].iter()
                    .filter_map(|k| game[*k].as_str()).find_map(|u|fetch(&agent,u,slot,&file));
            }
            if image.is_none() { image = fetch(&agent,&format!("{base}/header.jpg"),slot,&file); }
        }
        if let Some(im) = image { emit(slot,im,"Steam"); }
    }
}

#[derive(Default)]
struct Entry {
    images: [Option<(eg::TextureHandle,&'static str)>;3],
    busy: bool,
    last: Option<Instant>,
    online: bool,
    exe: String,
    queued: bool,
    overridden: [bool;3],
    sample_count: usize,
}

pub(super) struct Art {
    entries: HashMap<String,Entry>,
    detected: BTreeMap<String,(String,String)>,
    jobs: Sender<Job>,
    results: Receiver<EventArt>,
    picking: Option<Receiver<Res<Option<(String,usize,eg::ColorImage)>>>>,
    search: String,
    custom_tab: bool,
    message: String,
}

fn history() -> PathBuf { config_path().with_file_name("detected-games.json") }

impl Art {
    pub(super) fn new(ctx: &eg::Context) -> Self {
        let (jobs,rx) = mpsc::channel::<Job>();
        let (tx,results) = mpsc::channel();
        let queue = std::sync::Arc::new(std::sync::Mutex::new(rx));
        for _ in 0..3 {
            let (queue,tx,ctx) = (queue.clone(),tx.clone(),ctx.clone());
            thread::spawn(move || loop {
                let job = queue.lock().unwrap().recv();
                let Ok(job) = job else { break };
                let id = key(&job.name);
                lookup(job,|result| { let _ = tx.send(result); ctx.request_repaint(); });
                if tx.send(EventArt::Done(id)).is_err() { break; }
                ctx.request_repaint();
            });
        }
        Self {
            entries:HashMap::new(), jobs, results,
            detected:fs::read(history()).ok().and_then(|v| serde_json::from_slice(&v).ok()).unwrap_or_default(),
            picking:None, search:String::new(), custom_tab:false, message:String::new(),
        }
    }

    pub(super) fn remember(&mut self, targets:&[Target]) {
        let mut changed = false;
        for t in targets {
            let Some(name) = &t.game else { continue };
            let id = key(name);
            if id.is_empty() || self.detected.get(&id).is_some_and(|v| v.1 == t.path) { continue; }
            self.detected.insert(id,(name.clone(),t.path.clone()));
            changed = true;
        }
        if changed {
            let _ = fs::create_dir_all(history().parent().unwrap());
            if let Ok(bytes) = serde_json::to_vec(&self.detected) { let _ = fs::write(history(),bytes); }
        }
    }

    fn preview(&self,name:&str,slot:usize) -> Option<(&eg::TextureHandle,&'static str)> {
        let images = &self.entries.get(&key(name))?.images;
        if let Some((tex,label)) = &images[slot] { return Some((tex,*label)); }
        for (other,label) in [(COVER,"From cover"),(BANNER,"From banner")] {
            if let Some((tex,_)) = &images[other] { return Some((tex,label)); }
        }
        None
    }

    pub(super) fn texture(&self,name:&str,slot:usize) -> Option<&eg::TextureHandle> {
        self.preview(name,slot).map(|v|v.0)
    }

    pub(super) fn placeholder(&self,ui:&eg::Ui,name:&str,rect:eg::Rect) {
        let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
        let accent = ui.visuals().selection.bg_fill;
        let center = eg::pos2(rect.right()-rect.height()*0.78,rect.center().y);
        for i in 0..6 {
            let radius = rect.height()*(0.54+i as f32*0.21);
            painter.circle_stroke(center,radius,eg::Stroke::new(rect.height()*0.14,accent.gamma_multiply(0.28-i as f32*0.04)));
        }
        let size = eg::Vec2::splat(rect.height()*0.62);
        if let Some(tex) = self.texture(name,ICON) {
            paint(ui,tex,eg::Rect::from_center_size(center,size));
        } else {
            painter.text(center,eg::Align2::CENTER_CENTER,name.chars().take(2).collect::<String>().to_uppercase(),
                eg::FontId::proportional(rect.height()*0.24),ui.visuals().text_color());
        }
    }

    fn put(&mut self,ctx:&eg::Context,id:String,slot:usize,image:eg::ColorImage,source:&'static str) {
        let entry = self.entries.entry(id.clone()).or_default();
        if entry.overridden[slot] { return; }
        entry.images[slot] = Some((ctx.load_texture(format!("{id}-{slot}"),image,Default::default()),source));
    }

    pub(super) fn poll(&mut self,ctx:&eg::Context) {
        while let Ok(event) = self.results.try_recv() {
            match event {
                EventArt::Image(id,s,im,source) => self.put(ctx,id,s,im,source),
                EventArt::Done(id) => {
                    let entry = self.entries.entry(id).or_default();
                    entry.busy = false;
                    entry.last = Some(Instant::now());
                }
            }
        }
        if let Some(Ok(result)) = self.picking.as_ref().map(|rx| rx.try_recv()) {
            self.picking = None;
            match result {
                Ok(Some((name,s,im))) => {
                    let entry = self.entries.entry(key(&name)).or_default();
                    entry.images[s] = Some((ctx.load_texture(format!("manual-{name}-{s}"),im,Default::default()),"Custom"));
                    entry.overridden[s] = true;
                    self.message = format!("{} saved for {name}",LABELS[s]);
                }
                Ok(None) => self.message.clear(),
                Err(e) => self.message = e,
            }
        }
    }

    fn previews(&mut self,ui:&mut eg::Ui,name:&str) {
        let id = key(name);
        ui.horizontal_wrapped(|ui| {
            for (s,size) in [(ICON,[64.0_f32,64.]),(COVER,[80.,120.]),(BANNER,[240.,90.])] {
                ui.push_id((name,s),|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(size[0].max(98.0_f32));
                        ui.strong(LABELS[s]);
                        let (rect,_) = ui.allocate_exact_size(eg::vec2(size[0],size[1]),eg::Sense::hover());
                        ui.painter().rect_filled(rect,6.,ui.visuals().panel_fill);
                        let entry = self.entries.get(&id);
                        let busy = entry.is_some_and(|e|e.busy);
                        let source = if let Some((tex,source)) = self.preview(name,s) {
                            paint(ui,tex,rect);
                            source
                        } else if busy { "Searching…" } else if s == BANNER {
                            self.placeholder(ui,name,rect);
                            "Theme"
                        } else { "Missing" };
                        ui.small(source);
                        if ui.add_enabled(self.picking.is_none(),eg::Button::new(if source=="Custom" {"Replace"} else {"Choose file"})).clicked() {
                            let (tx,rx) = mpsc::channel();
                            self.picking = Some(rx);
                            let name = name.to_owned();
                            let ctx = ui.ctx().clone();
                            thread::spawn(move || {
                                let result = choose(&name,s).map(|im| im.map(|im|(name,s,im)));
                                let _ = tx.send(result);
                                ctx.request_repaint();
                            });
                        }
                        if source=="Custom" && ui.add_enabled(!busy && self.picking.is_none(),eg::Button::new("Reset")).clicked() {
                            match fs::remove_file(manual(name,s)) {
                                Ok(()) => {
                                    let entry = self.entries.get_mut(&id).unwrap();
                                    entry.images[s] = None;
                                    entry.overridden[s] = false;
                                    entry.last = None;
                                    self.message = format!("Restored automatic {} for {name}",LABELS[s].to_lowercase());
                                }
                                Err(e) => self.message = e.to_string(),
                            }
                        }
                    });
                });
            }
        });
    }
}

pub(super) fn paint(ui:&eg::Ui,tex:&eg::TextureHandle,rect:eg::Rect) {
    let scale = (rect.width()/rect.height()) / (tex.size()[0] as f32 / tex.size()[1] as f32);
    let uv = eg::Rect::from_center_size(eg::pos2(0.5,0.5),eg::vec2(scale.min(1.),(1./scale).min(1.)));
    eg::Image::new(tex).uv(uv).corner_radius(7).paint_at(ui,rect);
}

impl App {
    pub(super) fn request_art(&mut self,name:&str,force:bool,online:bool) {
        let id = key(name);
        if id.is_empty() { return; }
        let exe = self.art.detected.get(&id).map(|v|v.1.clone()).unwrap_or_default();
        let entry = self.art.entries.entry(id).or_default();
        if entry.busy { entry.queued |= force; return; }
        let force = force || entry.queued;
        let needs_art = [COVER,BANNER].iter().any(|&s|entry.images[s].as_ref().is_none_or(|v|v.1=="Capture"));
        if !force && (!needs_art || entry.sample_count == self.items.len()) && entry.exe == exe && (entry.online || !online) && entry.last.is_some_and(|t|
            !needs_art || !online || t.elapsed()<Duration::from_secs(300)) { return; }
        let sample = self.items.iter().filter(|i|i.game.eq_ignore_ascii_case(name)).max_by_key(|i|i.date).cloned();
        entry.sample_count = self.items.len();
        entry.busy = true;
        entry.queued = false;
        entry.online = online;
        entry.exe = exe.clone();
        let _ = self.art.jobs.send(Job {name:name.to_owned(),exe,sample,force,online});
    }

    pub(super) fn games_settings(&mut self,ui:&mut eg::Ui) -> bool {
        let mut games:BTreeMap<String,String> = self.art.detected.iter().map(|(k,v)|(k.clone(),v.0.clone())).collect();
        for item in &self.items { games.insert(key(&item.game),item.game.clone()); }
        if let Some(e) = self.engine.as_ref().filter(|e|e.running()) { games.insert(key(&e.name),e.name.clone()); }
        let mut custom = BTreeMap::new();
        for rule in self.draft.custom.split([',',';','\n']) {
            let title = rule.split_once('=').map_or(rule,|v|v.1).trim();
            if !title.is_empty() { custom.insert(key(title),title.to_owned()); }
        }
        games.remove("");
        games.retain(|id,_|!custom.contains_key(id));
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut self.art.custom_tab,false,format!("Detected games ({})",games.len()));
            ui.selectable_value(&mut self.art.custom_tab,true,format!("Custom games ({})",custom.len()));
            if button(ui,"Get all artwork",true) {
                for name in games.values().chain(custom.values()) { self.request_art(name,true,true); }
                self.art.message = format!("Requested artwork for {} games",games.len()+custom.len());
            }
        });
        let pending:Vec<_> = games.iter().chain(custom.iter())
            .filter(|(id,_)|self.art.entries.get(*id).is_some_and(|e|e.queued && !e.busy))
            .map(|(_,name)|name.clone()).collect();
        for name in pending { self.request_art(&name,true,true); }
        let busy = self.art.entries.values().filter(|v|v.busy).count();
        if busy>0 { ui.label(format!("Loading artwork for {busy} games…")); }
        if !self.art.message.is_empty() { ui.label(&self.art.message); }
        ui.small("Artwork saves immediately. Automatic searches keep your custom images.");
        if self.art.custom_tab { return true; }
        ui.add(eg::TextEdit::singleline(&mut self.art.search).hint_text("Search detected games"));
        if games.is_empty() { ui.label("Launch a game or add a custom game to get started."); }
        for (id,name) in games {
            if id.contains(&key(&self.art.search)) { self.art_row(ui,&name,None); }
        }
        false
    }

    pub(super) fn art_row(&mut self,ui:&mut eg::Ui,name:&str,edit:Option<usize>) {
        ui.push_id((name,edit),|ui| {
            ui.separator();
            let visible = ui.is_rect_visible(eg::Rect::from_min_size(ui.next_widget_position(),eg::vec2(ui.available_width(),330.)));
            ui.horizontal_wrapped(|ui| {
                ui.strong(name);
                if let Some(index) = edit {
                    if ui.button("Edit").clicked() { self.game_edit = Some(index); }
                }
                if ui.button("Find artwork").clicked() { self.request_art(name,true,true); }
            });
            if visible { self.request_art(name,false,true); }
            self.art.previews(ui,name);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn avoid_unrelated_titles() {
        let results = json!({"items":[{"name":"Five Mysterious Murders","id":1},{"name":"Desktop Explorer","id":2},{"name":"ROB RUN™","id":3}]});
        assert_eq!(steam_id(&results,"FiveM"),None);
        assert_eq!(steam_id(&results,"Desktop"),None);
        assert_eq!(steam_id(&results,"Rob Run"),Some(3));
        assert_eq!(key(" ROB RUN "),key("Rob Run"));
        assert_eq!(manual("ROB RUN",BANNER),manual("Rob Run",BANNER));
        assert_ne!(manual("ROB RUN",BANNER),manual("ROB RUN",COVER));
        assert_ne!(directory("Test+"),directory("Test-"));
        let ambiguous = json!({"items":[{"name":"Rob Run","id":1},{"name":"ROB RUN","id":2}]});
        assert_eq!(steam_id(&ambiguous,"Rob Run"),None);
    }
}
