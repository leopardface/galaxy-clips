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

// Check the original dimensions before cropping. Older builds cached header
// bytes under the cover key, so filenames alone cannot identify artwork.
fn matches_slot(slot: usize, w: u32, h: u32) -> bool {
    if w == 0 || h == 0 { return false; }
    match slot {
        ICON => w == h,
        COVER => (0.55..=0.86).contains(&(w as f32 / h as f32)),
        BANNER => w > h,
        _ => false,
    }
}

fn decode(bytes: &[u8], slot: usize, automatic: bool) -> Option<eg::ColorImage> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(192 * 1024 * 1024);
    reader.limits(limits);
    let (w,h) = [(128,128),(480,720),(1536,496)][slot];
    let image = reader.decode().ok()?;
    if automatic && !matches_slot(slot,image.width(),image.height()) { return None; }
    let b = image.resize_to_fill(w,h,image::imageops::FilterType::Triangle).to_rgba8();
    Some(eg::ColorImage::from_rgba_unmultiplied([w as usize,h as usize], &b))
}

fn read_image(path: &Path, slot: usize, automatic: bool) -> Option<eg::ColorImage> {
    if path.metadata().ok()?.len() > 24*1024*1024 { return None; }
    decode(&fs::read(path).ok()?, slot, automatic)
}

fn manual(name: &str, slot: usize) -> PathBuf {
    directory(name).join(format!("custom-{slot}"))
}

fn choose() -> Res<Option<Vec<u8>>> {
    let dialog = r#"
Add-Type -AssemblyName System.Windows.Forms
[Console]::OutputEncoding = New-Object System.Text.UTF8Encoding($false)
$d = New-Object System.Windows.Forms.OpenFileDialog
$d.Filter = 'Artwork|*.jpg;*.jpeg;*.png;*.ico'
$owner = New-Object System.Windows.Forms.Form
$owner.ShowInTaskbar=$false
$owner.TopMost=$true
$owner.Opacity=0
$owner.Show()
try { if ($d.ShowDialog($owner) -eq 'OK') { [Console]::Write($d.FileName) } }
finally { $d.Dispose(); $owner.Dispose() }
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
    Ok(Some(bytes))
}

fn save_custom(name:&str,slot:usize,bytes:&[u8]) -> Res<eg::ColorImage> {
    let image = decode(bytes,slot,false).ok_or("Cannot read image. Try PNG or JPEG up to 8192 pixels.")?;
    let file = manual(name,slot);
    let temp = file.with_extension("tmp");
    fs::create_dir_all(directory(name)).and_then(|_| fs::write(&temp,bytes))
        .and_then(|_| fs::rename(temp,file)).map_err(|e| e.to_string())?;
    Ok(image)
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
    read_image(&file,ICON,true)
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
    let asset = match slot {
        ICON => "icon",
        COVER => "library_600x900",
        BANNER => "library_hero",
        _ => return None,
    };
    for file in [root.join(format!("{id}_{asset}.jpg")),root.join(id.to_string()).join(format!("{asset}.jpg"))] {
        if let Some(im) = read_image(&file,slot,true) { return Some(im); }
    }
    let files = fs::read_dir(root.join(id.to_string())).ok()?;
    for entry in files.flatten() {
        let file = entry.path();
        if !file.is_file() { continue; }
        let Ok((w,h)) = image::image_dimensions(&file) else { continue };
        if (slot == ICON && w == h && matches!(w,32|64|128|256)) ||
           (slot == COVER && w >= 300 && u64::from(w)*3 == u64::from(h)*2) ||
           (slot == BANNER && w >= 960 && w as f32 / h as f32 > 2.6) {
            if let Some(im) = read_image(&file,slot,true) { return Some(im); }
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
    let im = decode(&bytes,slot,true)?;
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

// Steam now supplies content-addressed capsule filenames for many games.
fn portrait_urls(data: &Value, id: u64) -> Vec<String> {
    let mut urls = Vec::new();
    let Some(items) = data["response"]["store_items"].as_array() else { return urls };
    let Some(item) = items.iter().find(|v| v["appid"].as_u64() == Some(id)) else { return urls };
    let assets = &item["assets"];
    for field in ["library_capsule", "library_capsule_2x", "vertical_capsule", "vertical_capsule_2x"] {
        let Some(path) = assets[field].as_str().filter(|s| !s.is_empty()) else { continue };
        if let Some(template) = assets["asset_url_format"].as_str() {
            if template.contains("${FILENAME}") {
                urls.push(template.replace("${FILENAME}",path));
            }
        }
        let fallback = format!("https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/{id}/{path}");
        if !urls.contains(&fallback) { urls.push(fallback); }
    }
    urls
}

fn steam_portrait(agent: &ureq::Agent, id: u64, file: &Path) -> Option<eg::ColorImage> {
    let input = json!({
        "ids":[{"appid":id}],
        "context":{"language":"english","country_code":"US"},
        "data_request":{"include_assets":true}
    });
    let data: Value = agent.get("https://api.steampowered.com/IStoreBrowseService/GetItems/v1/")
        .query("input_json",&input.to_string()).call().ok()?.into_json().ok()?;
    portrait_urls(&data,id).iter().find_map(|url| fetch(agent,url,COVER,file))
}

fn lookup(job: Job, send: impl Fn(EventArt)) {
    let Job { name, exe, sample, force, online } = job;
    let dir = directory(&name);
    let _ = fs::create_dir_all(&dir);
    let record = dir.join("steam-id.txt");
    let stored = fs::read_to_string(&record).ok().and_then(|s| s.parse::<u64>().ok());
    let local = installed_id(&exe,&name).or(stored.filter(|n| *n != 0));
    let mut missing = [true;3];
    let mut custom = [false;3];
    let emit = |slot, image, source| send(EventArt::Image(key(&name),slot,image,source));
    for slot in [BANNER,COVER,ICON] {
        if let Some(im) = read_image(&manual(&name,slot),slot,false) {
            emit(slot,im,"Custom");
            custom[slot] = true;
        } else if slot == ICON {
            if let Some(im) = game_icon(&name,&exe) {
                emit(slot,im,"Windows");
            } else if let Some(im) = local.and_then(|id| steam_cache(id,slot)) {
                emit(slot,im,"Steam library");
            } else { continue; }
        } else if let Some(im) = read_image(&dir.join(format!("steam-{slot}")),slot,true) {
            emit(slot,im,"Steam");
        } else if let Some(im) = local.and_then(|id| steam_cache(id,slot)) {
            emit(slot,im,"Steam library");
        } else { continue; }
        missing[slot] = false;
    }
    if !online { return; }
    if missing[BANNER] && key(&name) != "desktop" {
        if let Some(im) = sample.and_then(|i| thumbnail(i).image) {
            // Keep a local fallback only in memory. Never upload capture data.
            emit(BANNER,im,"Capture");
        }
    }
    if matches!(key(&name).as_str(),"desktop"|"fivem"|"unknown"|"display capture") { return; }
    let wants = |s: usize| missing[s] || (force && !custom[s]);
    if !wants(BANNER) && !wants(COVER) && !missing[ICON] { return; }
    // A saved app ID is not a successful cover download. Back off only after
    // trying the new portrait lookup. Manual searches always bypass backoff.
    let retry = dir.join("portrait-search-v2");
    let recent = retry.metadata().and_then(|m| m.modified()).ok()
        .and_then(|t| t.elapsed().ok()).is_some_and(|age| age < Duration::from_secs(86400));
    if !force && (recent || (stored.is_some() && !missing[COVER])) { return; }
    let _ = fs::write(&retry, b"");
    let agent = ureq::AgentBuilder::new().timeout(Duration::from_secs(6)).build();
    let id = local.or_else(|| {
        let data = agent.get("https://store.steampowered.com/api/storesearch/")
            .query("term",&name).query("l","english").query("cc","US").call().ok()?.into_json().ok()?;
        let found = steam_id(&data,&name);
        if found.is_none() && data["items"].is_array() {
            let _ = fs::write(&record,"0");
        }
        found
    });
    let Some(id) = id else { return };
    if missing[ICON] {
        if let Some(im) = steam_cache(id,ICON) { emit(ICON,im,"Steam library"); }
    }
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
        if slot == COVER && image.is_none() {
            image = steam_portrait(&agent,id,&file).or_else(|| {
                fetch(&agent,&format!("{base}/library_600x900_2x.jpg"),COVER,&file)
            }).or_else(|| fetch(&agent,&format!("{base}/vertical_capsule_374x448.jpg"),COVER,&file));
        }
        if slot == BANNER && image.is_none() && missing[BANNER] {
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
    let _ = fs::write(&record,id.to_string());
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

struct Details {
    name: String,
    rule: Option<usize>,
    process: String,
    display: String,
}

impl Details {
    fn update(&self, custom: &mut String, remove: bool) -> Res<()> {
        let Some(id) = self.rule else { return Ok(()) };
        let mut rules: Vec<_> = custom.split([',',';','\n']).map(str::trim)
            .filter(|s| !s.is_empty()).map(str::to_owned).collect();
        if id > rules.len() || (id == rules.len() && !self.name.is_empty()) {
            return Err("Reopen this game to edit its updated settings.".into());
        }
        if remove {
            if id < rules.len() { rules.remove(id); }
        } else {
            let process = self.process.trim();
            let display = self.display.trim();
            if [process,display].iter().any(|s| s.is_empty() || s.contains([',',';','=','\n','\r'])) {
                return Err("Enter an executable and display name without commas, semicolons or equals signs.".into());
            }
            let rule = format!("{process}={display}");
            if id < rules.len() { rules[id] = rule; } else { rules.push(rule); }
        }
        *custom = rules.join(",");
        Ok(())
    }
}

struct Candidate {
    bytes: Vec<u8>,
    title: String,
    page: String,
    preview: eg::TextureHandle,
}

struct Search {
    name:String,
    slot:usize,
    query:String,
    commons:bool,
    offset:usize,
    results:Vec<Candidate>,
    incoming:Option<Receiver<Res<Candidate>>>,
    message:String,
}

fn search_images(ctx:&eg::Context, query:&str, slot:usize, commons:bool, offset:usize, tx:&Sender<Res<Candidate>>) -> Res<()> {
    let agent=ureq::AgentBuilder::new().timeout(Duration::from_secs(10))
        .user_agent("GalaxyClips/3.0.1 (https://github.com/leopardface/galaxy-clips)").build();
    let host=if commons {"commons.wikimedia.org"} else {"en.wikipedia.org"};
    let data:Value=agent.get(&format!("https://{host}/w/api.php"))
        .query("action","query").query("format","json").query("formatversion","2")
        .query("generator","search").query("gsrnamespace","6").query("gsrsearch",query)
        .query("gsrlimit","12").query("gsroffset",&offset.to_string())
        .query("prop","imageinfo").query("iiprop","url|size").query("iiurlwidth","1280")
        .call().map_err(err)?.into_json().map_err(err)?;
    if let Some(e)=data["error"]["info"].as_str() { return Err(e.into()); }
    let mut count=0;
    for page in data["query"]["pages"].as_array().into_iter().flatten() {
        if count>=6 { break; }
        let info=&page["imageinfo"][0];
        let Some(title)=page["title"].as_str() else {continue};
        let Some(id)=page["pageid"].as_u64() else {continue};
        let Some(url)=info["thumburl"].as_str().or_else(||info["url"].as_str()) else {continue};
        if !url.starts_with("https://upload.wikimedia.org/") {continue;}
        let Ok(response)=agent.get(url).call() else { continue };
        let mut bytes=Vec::new();
        if response.into_reader().take(4*1024*1024+1).read_to_end(&mut bytes).is_err() || bytes.len()>4*1024*1024 {continue;}
        let Some(im)=decode(&bytes,slot,false) else {continue};
        let preview=ctx.load_texture(format!("preview-{id}-{slot}"),im,Default::default());
        let candidate=Candidate{bytes,title:title.trim_start_matches("File:").into(),page:format!("https://{host}/?curid={id}"),preview};
        if tx.send(Ok(candidate)).is_err() {return Ok(());}
        ctx.request_repaint();
        count+=1;
    }
    if count==0 {return Err("No usable images. Try different words or switch sources.".into());}
    Ok(())
}

impl Search {
    fn start(&mut self,ctx:&eg::Context,offset:usize) {
        self.offset=offset;
        self.results.clear();
        self.message.clear();
        let (tx,rx)=mpsc::channel();
        self.incoming=Some(rx);
        let (query,slot,commons,ctx)=(self.query.clone(),self.slot,self.commons,ctx.clone());
        thread::spawn(move || {
            if let Err(e)=search_images(&ctx,&query,slot,commons,offset,&tx) {let _=tx.send(Err(e));}
            drop(tx);
            ctx.request_repaint();
        });
    }

    fn show(&mut self,ui:&mut eg::Ui)->Option<usize> {
        if let Some(rx)=&self.incoming {
            let mut done=false;
            loop {
                match rx.try_recv() {
                    Ok(Ok(v))=>self.results.push(v),
                    Ok(Err(e))=>self.message=e,
                    Err(mpsc::TryRecvError::Empty)=>break,
                    Err(mpsc::TryRecvError::Disconnected)=>{done=true;break;}
                }
            }
            if done {self.incoming=None;}
        }
        ui.strong(format!("Find {} artwork",LABELS[self.slot].to_lowercase()));
        ui.horizontal_wrapped(|ui|{
            let wiki=ui.selectable_value(&mut self.commons,false,"Wikipedia").changed();
            let commons=ui.selectable_value(&mut self.commons,true,"Wikimedia Commons").changed();
            if wiki || commons { self.start(ui.ctx(),0); }
        });
        ui.horizontal_wrapped(|ui|{
            ui.text_edit_singleline(&mut self.query);
            if ui.add_enabled(!self.query.trim().is_empty(),eg::Button::new("Search again")).clicked(){ self.start(ui.ctx(),0); }
            if ui.button("More results").clicked(){ self.start(ui.ctx(),self.offset+12); }
            if self.incoming.is_some(){ui.spinner();}
        });
        ui.weak("Only your search words are sent. Check the source for usage rights.");
        if !self.message.is_empty() {ui.label(&self.message);}
        let mut selected=None;
        for (idx,item) in self.results.iter().enumerate() {
            ui.push_id(idx,|ui|ui.horizontal(|ui|{
                let size=[eg::vec2(68.,68.),eg::vec2(76.,114.),eg::vec2(210.,68.)][self.slot];
                let (rect,_)=ui.allocate_exact_size(size,eg::Sense::hover());
                paint(ui,&item.preview,rect);
                ui.vertical(|ui|{
                    ui.add(eg::Label::new(&item.title).truncate());
                    ui.horizontal(|ui|{
                        if ui.button("Accept").clicked(){ selected=Some(idx); }
                        ui.hyperlink_to("Source",&item.page);
                    });
                });
            }));
        }
        selected
    }
}

pub(super) struct Art {
    entries: HashMap<String,Entry>,
    detected: BTreeMap<String,(String,String)>,
    jobs: Sender<Job>,
    results: Receiver<EventArt>,
    picking: Option<(String,usize,Receiver<Res<Option<Vec<u8>>>>)>,
    online_search: Option<Search>,
    search: String,
    custom_tab: bool,
    details: Option<Details>,
    message: String,
}

fn history() -> PathBuf { config_path().with_file_name("detected-games.json") }

impl Art {
    pub(super) fn apply_details(&self, custom: &mut String) -> Res<()> {
        if let Some(details) = &self.details { details.update(custom,false)?; }
        Ok(())
    }
    pub(super) fn close_details(&mut self) { self.details = None; self.online_search=None; }
    pub(super) fn details_open(&self) -> bool { self.details.is_some() }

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
            picking:None, online_search:None, search:String::new(), custom_tab:false, details:None, message:String::new(),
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
        let (tex,label) = images[slot].as_ref()?;
        Some((tex,*label))
    }

    pub(super) fn texture(&self,name:&str,slot:usize) -> Option<&eg::TextureHandle> {
        self.preview(name,slot).map(|v|v.0)
    }

    pub(super) fn known_names(&self)->Vec<String> {
        self.detected.values().map(|v|v.0.clone()).collect()
    }

    pub(super) fn hero(&self,ui:&eg::Ui,name:&str,area:eg::Rect) {
        if let Some(tex)=self.texture(name,BANNER) {
            gallery::banner_mesh(ui,area,tex,true);
        } else {
            self.placeholder(ui,name,area);
        }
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
        if let Some((name,slot,rx))=self.picking.take() {
            match rx.try_recv() {
                Err(mpsc::TryRecvError::Empty)=>self.picking=Some((name,slot,rx)),
                Err(mpsc::TryRecvError::Disconnected)=>self.message="Picker closed. Choose a file again.".into(),
                Ok(Ok(Some(bytes)))=>{self.accept(ctx,&name,slot,&bytes);}
                Ok(Ok(None))=>self.message.clear(),
                Ok(Err(e))=>self.message=e,
            }
        }
    }

    fn accept(&mut self,ctx:&eg::Context,name:&str,slot:usize,bytes:&[u8])->bool {
        match save_custom(name,slot,bytes) {
            Ok(im)=>{
                let entry=self.entries.entry(key(name)).or_default();
                entry.images[slot]=Some((ctx.load_texture(format!("manual-{name}-{slot}"),im,Default::default()),"Custom"));
                entry.overridden[slot]=true;
                self.message=format!("{} saved for {name}",LABELS[slot]);
                true
            }
            Err(e)=>{self.message=e;false}
        }
    }

    fn previews(&mut self,ui:&mut eg::Ui,name:&str) {
        let id = key(name);
        if self.picking.is_some() && ui.button("Ignore pending selection and unlock picker").clicked() {
            self.picking=None;
            self.message.clear();
        }
        if let Some(mut search)=self.online_search.take() {
            if search.name==name {
                if ui.button("← Back to artwork").clicked() {return;}
                if let Some(idx)=search.show(ui) {
                    if self.accept(ui.ctx(),name,search.slot,&search.results[idx].bytes) {return;}
                }
                self.online_search=Some(search);
                return;
            }
        }
        ui.horizontal_wrapped(|ui| {
            for (s,size) in [(ICON,[64.0_f32,64.]),(COVER,[80.,120.]),(BANNER,[240.,240./gallery::HERO_RATIO])] {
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
                            self.picking = Some((name.to_owned(),s,rx));
                            let ctx = ui.ctx().clone();
                            thread::spawn(move || {
                                let result = choose();
                                let _ = tx.send(result);
                                ctx.request_repaint();
                            });
                        }
                        if ui.add_enabled(self.picking.is_none(),eg::Button::new("Web search")).clicked() {
                            let query=format!("{} {}",name,["logo","cover","game"][s]);
                            let mut search=Search{name:name.into(),slot:s,query,commons:false,offset:0,results:vec![],incoming:None,message:String::new()};
                            search.start(ui.ctx(),0);
                            self.online_search=Some(search);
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

    pub(super) fn games_settings(&mut self, ui: &mut eg::Ui) {
        let rules: Vec<(String,String)> = self.draft.custom.split([',',';','\n'])
            .map(str::trim).filter(|s| !s.is_empty()).map(|s| {
                let (process,name) = s.split_once('=').unwrap_or((s,s));
                (process.trim().into(), name.trim().into())
            }).collect();
        if let Some(mut details) = self.art.details.take() {
            if ui.button("← Back to games").clicked() { self.art.online_search=None; return; }
            let title: &str = if details.name.is_empty() { "Add custom game" } else { &details.name };
            ui.heading(title);
            if let Some(id) = details.rule {
                ui.label("Executable");
                ui.add(eg::TextEdit::singleline(&mut details.process).hint_text("process.exe"));
                ui.label("Display name");
                ui.add(eg::TextEdit::singleline(&mut details.display).hint_text("Game name"));
                let mut edit = None;
                ui.horizontal(|ui| {
                    if ui.button("Done").clicked() { edit = Some(false); }
                    if id < rules.len() && ui.button("Remove game").clicked() { edit = Some(true); }
                });
                if let Some(remove) = edit {
                    match details.update(&mut self.draft.custom,remove) {
                        Ok(()) => return,
                        Err(message) => { ui.colored_label(Color::LIGHT_RED,message); }
                    }
                }
                ui.small("Apply settings saves changes to game detection.");
            }
            if !details.name.is_empty() {
                ui.separator();
                let find = self.art.online_search.is_none() && ui.button("Find Steam artwork").clicked();
                self.request_art(&details.name,find,true);
                self.art.previews(ui,&details.name);
                ui.small("Artwork saves immediately. Custom images are kept during searches.");
                if !self.art.message.is_empty() { ui.label(&self.art.message); }
            }
            self.art.details = Some(details);
            return;
        }

        let mut games:BTreeMap<String,String> = self.art.detected.iter().map(|(k,v)|(k.clone(),v.0.clone())).collect();
        for item in &self.items { games.insert(key(&item.game),item.game.clone()); }
        if let Some(e) = self.engine.as_ref().filter(|e|e.running()) { games.insert(key(&e.name),e.name.clone()); }
        let custom:BTreeMap<_,_> = rules.iter().map(|(_,name)|(key(name),name.clone())).collect();
        games.remove("");
        games.retain(|id,_|!custom.contains_key(id));
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut self.art.custom_tab,false,format!("Detected games ({})",games.len()));
            ui.selectable_value(&mut self.art.custom_tab,true,format!("Custom games ({})",rules.len()));
            if button(ui,"Get all artwork",true) {
                for name in games.values().chain(custom.values()) { self.request_art(name,true,true); }
                self.art.message = format!("Requested artwork for {} games",games.len()+custom.len());
            }
        });
        for (id,name) in games.iter().chain(custom.iter()) {
            if self.art.entries.get(id).is_some_and(|e|e.queued && !e.busy) {
                self.request_art(name,true,true);
            }
        }
        let busy = self.art.entries.values().filter(|v|v.busy).count();
        if busy>0 { ui.label(format!("Loading artwork for {busy} games…")); }
        if !self.art.message.is_empty() { ui.label(&self.art.message); }
        ui.horizontal_wrapped(|ui| {
            ui.add(eg::TextEdit::singleline(&mut self.art.search).hint_text("Search games"));
            if self.art.custom_tab && ui.button("+ Add game").clicked() {
                self.art.details = Some(Details {name:String::new(),rule:Some(rules.len()),process:String::new(),display:String::new()});
            }
        });
        let search = key(&self.art.search);
        let mut shown = 0;
        let mut row = |name:&str,rule:Option<usize>,process:&str| {
            if !key(name).contains(&search) { return; }
            shown += 1;
            ui.push_id((name,rule),|ui| {
                ui.separator();
                ui.horizontal(|ui| {
                    let title = eg::Label::new(eg::RichText::new(name).strong()).truncate().sense(eg::Sense::click());
                    let width=(ui.available_width()-110.).max(80.);
                    let open=ui.allocate_ui_with_layout(eg::vec2(width,32.),eg::Layout::left_to_right(eg::Align::Center),|ui|{
                        ui.add(title).on_hover_cursor(eg::CursorIcon::PointingHand).on_hover_text(name).clicked()
                    }).inner;
                    if ui.button("Settings").clicked() || open {
                        self.art.message.clear();
                        self.art.online_search=None;
                        self.art.details = Some(Details {
                            name:name.to_owned(),rule,process:process.to_owned(),display:name.to_owned()
                        });
                    }
                });
            });
        };
        if self.art.custom_tab {
            for (id,(process,name)) in rules.iter().enumerate() { row(name,Some(id),process); }
        } else {
            for name in games.values() { row(name,None,""); }
        }
        if shown == 0 { ui.label(if search.is_empty() { "No games yet." } else { "No matching games." }); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn steam_portraits_use_matching_app_and_never_headers() {
        let fixture = json!({"response":{"store_items":[
            {"appid":1,"assets":{"library_capsule":"wrong.jpg"}},
            {"appid":2,"assets":{"asset_url_format":"https://cdn.cloudflare.steamstatic.com/steam/apps/2/${FILENAME}",
              "header":"header.jpg","library_capsule":"hash/library.jpg","vertical_capsule":"hash/vertical.jpg"}}
        ]}});
        let urls = portrait_urls(&fixture,2);
        assert_eq!(urls[0],"https://cdn.cloudflare.steamstatic.com/steam/apps/2/hash/library.jpg");
        assert!(urls.iter().any(|s|s.ends_with("hash/vertical.jpg")));
        assert!(urls.iter().all(|s|s.contains("/2/hash/")));
        assert!(portrait_urls(&fixture,3).is_empty());
    }

    #[test]
    fn automatic_images_stay_in_their_slot() {
        for (w,h,expected) in [(3840,1240,BANNER),(460,215,BANNER),(1920,1080,BANNER),
                               (600,900,COVER),(374,448,COVER),(300,450,COVER),(32,32,ICON),(256,256,ICON)] {
            for slot in [ICON,COVER,BANNER] {
                assert_eq!(matches_slot(slot,w,h), slot == expected);
            }
        }
    }

    #[test]
    fn old_cached_headers_cannot_become_covers() {
        let mut bytes = std::io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgb8(460,215).write_to(&mut bytes,image::ImageFormat::Png).unwrap();
        assert!(decode(bytes.get_ref(),COVER,true).is_none());
        assert!(decode(bytes.get_ref(),ICON,true).is_none());
        assert!(decode(bytes.get_ref(),COVER,false).is_some());
    }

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
