#![cfg_attr(windows, windows_subsystem = "windows")]
mod editor;
#[cfg(any(windows, test))]
mod gallery;
#[cfg(any(windows, test))]
mod thumbnails;
mod legacy;
#[cfg(any(windows, test))]
mod player;
mod update;
#[cfg(windows)]
mod updates_ui;
#[cfg(windows)]
mod youtube;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
type Res<T> = Result<T, String>;
const TABS: [&str; 4] = ["Clips", "Edited Clips", "Full Sessions", "Screenshots"];
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
struct Config {
    root: PathBuf,
    auto: bool,
    display: bool,
    custom: String,
    audio: String,
    cursor: bool,
    seconds: u32,
    fps: u32,
    canvas: [u32; 2],
    size: [u32; 2],
    encoder: String,
    bitrate: u32,
    shortcuts: [[u32; 2]; 2],
    startup: bool,
    minimized: bool,
    notifications: bool,
    show_game_artwork: bool,
    theme: usize,
    recording_format: String,
    export_edit: editor::Edit,
}
fn config_path() -> PathBuf {
    PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default())
        .join("GalaxyClips")
        .join("rust-v3.json")
}
impl Config {
    // These are the values consumed by Engine::new and Engine::start.
    fn capture_changed(&self, next: &Self) -> bool {
        self.root != next.root || self.display != next.display || self.audio != next.audio
            || self.cursor != next.cursor || self.seconds != next.seconds || self.fps != next.fps
            || self.canvas != next.canvas || self.size != next.size || self.encoder != next.encoder
            || self.bitrate != next.bitrate || self.recording_format != next.recording_format
    }
}

impl Default for Config {
    fn default() -> Self {
        Self {
            root: PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default())
                .join("Videos")
                .join("Galaxy Clips"),
            auto: true,
            display: false,
            custom: String::new(),
            audio: "Game".into(),
            cursor: true,
            seconds: 120,
            fps: 60,
            canvas: [1920, 1080],
            size: [1920, 1080],
            encoder: "obs_x264".into(),
            bitrate: 12000,
            shortcuts: [[122, 0], [123, 0]],
            startup: false,
            minimized: false,
            notifications: true,
            show_game_artwork: true,
            theme: 0,
            recording_format: "mp4".into(),
            export_edit: editor::Edit::default(),
        }
    }
}
fn config() -> Config {
    let p = config_path();
    if let Ok(s) = fs::read(&p) {
        if let Ok(c) = serde_json::from_slice(&s) {
            return c;
        }
    }
    legacy_config().unwrap_or_default()
}
fn legacy_config() -> Option<Config> {
    let data = fs::read(config_path().with_file_name("settings.json")).ok()?;
    Some(legacy::settings(
        &serde_json::from_slice(data.strip_prefix(&[239, 187, 191]).unwrap_or(&data)).ok()?,
    ))
}
fn stamp() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
}
fn game(exe: &str, title: &str, custom: &str) -> Option<String> {
    let lower = exe.to_ascii_lowercase();
    let n = lower.strip_suffix(".exe").unwrap_or(&lower);
    for entry in custom.split([',', ';', '\n']) {
        if let Some((process, label)) = entry.split_once('=') {
            let process = process.trim();
            if (process.eq_ignore_ascii_case(exe) || process.eq_ignore_ascii_case(n)) && !label.trim().is_empty() {
                return Some(label.trim().to_owned());
            }
        }
    }
    if n == "javaw" && !title.contains("Minecraft") {
        return None;
    }
    if n.starts_with("fivem")
        && (n == "fivem" || n.contains("gtaprocess") || n.contains("gameprocess"))
    {
        return Some("FiveM".into());
    }
    let names: &[(&str, &str)] = include!("games.rs");
    if let Some((_, g)) = names.iter().find(|(k, _)| k.eq_ignore_ascii_case(n)) {
        return Some(g.to_string());
    }
    if custom
        .split([',', ';', '\n'])
        .any(|s| s.trim().eq_ignore_ascii_case(exe) || s.trim().eq_ignore_ascii_case(n))
    {
        return Some(exe[..n.len()].to_owned());
    }
    None
}
#[derive(Clone, Debug)]
struct Item {
    path: PathBuf,
    game: String,
    tab: usize,
    date: SystemTime,
    bytes: u64,
}
type GameAssignments = std::collections::BTreeMap<PathBuf,String>;

fn assignments(root:&Path) -> Res<GameAssignments> {
    match fs::read(root.join(".galaxy-games.json")) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(err),
        Err(e) if e.kind()==std::io::ErrorKind::NotFound => Ok(GameAssignments::new()),
        Err(e) => Err(err(e)),
    }
}

// Game names also become directory components when exporting edits.
fn valid_game(name:&str) -> bool {
    let base = name.split('.').next().unwrap_or("").trim().to_ascii_uppercase();
    !name.is_empty() && name.trim()==name && !name.ends_with('.') && name.encode_utf16().count()<=120
        && !name.chars().any(|c| c.is_control() || r#"<>:"/\|?*"#.contains(c))
        && !matches!(base.as_str(),"CON"|"AUX"|"PRN"|"NUL")
        && !(base.len()==4 && (base.starts_with("COM") || base.starts_with("LPT")) && base.as_bytes()[3].is_ascii_digit())
}

fn change_game(root:&Path, items:&[Item], name:Option<&str>) -> Res<()> {
    if name.is_some_and(|n| !valid_game(n)) { return Err("Enter a valid Windows game folder name.".into()); }
    let mut map = assignments(root)?;
    for item in items {
        let path=item.path.strip_prefix(root).map_err(err)?;
        let info=fs::metadata(&item.path).map_err(err)?;
        if item.bytes!=info.len() || item.date!=info.modified().map_err(err)? {
            return Err("A selected file changed. Refresh the library and try again.".into());
        }
        if let Some(game)=name { map.insert(path.to_owned(),game.to_owned()); }
        else { map.remove(path); }
    }
    let tmp=root.join(format!(".galaxy-games-{}.tmp",stamp()));
    fs::write(&tmp,serde_json::to_vec_pretty(&map).map_err(err)?).map_err(err)?;
    fs::rename(&tmp,root.join(".galaxy-games.json")).map_err(|e| {let _=fs::remove_file(tmp);err(e)})
}

fn scan(root: &Path) -> Vec<Item> {
    fn visit(root: &Path, p: &Path, depth: usize, items: &mut Vec<Item>) {
        for entry in fs::read_dir(p).into_iter().flatten().flatten() {
            let f = entry.path();
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() && depth < 32 && !entry.file_name().to_string_lossy().starts_with('.')
            {
                visit(root, &f, depth + 1, items)
            }
            if !kind.is_file() {
                continue;
            }
            let ext = f
                .extension()
                .unwrap_or_default()
                .to_string_lossy()
                .to_ascii_lowercase();
            let image = matches!(&*ext, "png" | "jpg" | "jpeg");
            if !(image
                || matches!(
                    &*ext,
                    "mp4" | "mkv" | "mov" | "webm" | "avi" | "m4v" | "ts" | "gif" | "flv"
                ))
            {
                continue;
            }
            let (name, tab) = legacy::classify(f.strip_prefix(root).unwrap(), image);
            if let Ok(m) = entry.metadata() {
                items.push(Item {
                    path: f,
                    game: name,
                    tab,
                    date: m.modified().unwrap_or(UNIX_EPOCH),
                    bytes: m.len(),
                })
            }
        }
    }
    let mut v = vec![];
    visit(root, root, 0, &mut v);
    if let Ok(map)=assignments(root) {
        for item in &mut v {
            if let Ok(path)=item.path.strip_prefix(root) {
                if let Some(name)=map.get(path).filter(|n| valid_game(n)) { item.game=name.clone(); }
            }
        }
    }
    v.sort_by_key(|x| std::cmp::Reverse(x.date));
    v
}
fn command(name: &str) -> Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let mut c = Command::new(
            std::env::current_exe()
                .unwrap()
                .with_file_name(format!("{name}.exe")),
        );
        c.creation_flags(0x08000000);
        c
    }
    #[cfg(not(windows))]
    Command::new(name)
}
fn duration(p: &Path) -> f64 {
    command("ffprobe")
        .args([
            "-v",
            "error",
            "-show_entries",
            "format=duration",
            "-of",
            "csv=p=0",
        ])
        .arg(p)
        .output()
        .ok()
        .and_then(|v| String::from_utf8_lossy(&v.stdout).trim().parse().ok())
        .unwrap_or_default()
}
#[cfg(test)]
fn trim(root: &Path, i: &Item, a: f64, b: f64, replace: bool) -> Res<String> {
    editor::export(root, i, a, b, replace, &editor::Edit::default())
}
fn archive(root: &Path, i: &Item) -> Res<()> {
    let dir = root.join(".Recovery");
    fs::create_dir_all(&dir).map_err(err)?;
    let path = dir.join(format!(
        "{}-{}.bak",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos(),
        i.path.file_name().unwrap().to_string_lossy()
    ));
    if path.exists() {
        return Err("Recovery destination exists".into());
    }
    fs::rename(&i.path, path).map_err(err)?;
    #[cfg(windows)]
    thumbnails::remove(i);
    Ok(())
}
fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}
#[cfg(windows)]
mod obs;
#[cfg(windows)]
mod platform;
#[cfg(windows)]
mod share;
#[cfg(windows)]
mod ui;
#[cfg(windows)]
fn main() -> eframe::Result {
    ui::run()
}
#[cfg(not(windows))]
fn main() {
    println!("Windows x64 required")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn capture_changes_are_independent_of_live_preferences() {
        let active = Config::default();
        let mut draft = active.clone();
        draft.theme = 2;
        draft.shortcuts[0] = [117, 0];
        draft.notifications = false;
        draft.show_game_artwork = false;
        assert!(!active.capture_changed(&draft));
        draft.seconds += 30;
        assert!(active.capture_changed(&draft));
        draft.seconds = active.seconds;
        assert!(!active.capture_changed(&draft));
        draft.root.push("New location");
        assert!(active.capture_changed(&draft));
    }

    #[test]
    fn reassign_and_restore_library_media() {
        let root=std::env::temp_dir().join(format!("gc-reassign-{}",stamp()));
        let path=root.join("vodka").join("Clips");
        fs::create_dir_all(&path).unwrap();
        for file in ["test.mkv","test.png"] { fs::write(path.join(file),b"media").unwrap(); }
        let original=scan(&root);
        assert_eq!(original.len(),2);
        assert!(change_game(&root,&original,Some("../escape")).is_err());
        change_game(&root,&original,Some("GTA VI")).unwrap();
        assert!(scan(&root).iter().all(|i|i.game=="GTA VI" && i.path.exists()));
        change_game(&root,&original[..1],None).unwrap();
        assert_eq!(scan(&root).iter().filter(|i|i.game=="GTA VI").count(),1);
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn recognition() {
        assert_eq!(
            game("FiveM_b3258_GTAProcess.exe", "FiveM", "").as_deref(),
            Some("FiveM")
        );
        assert_eq!(
            game("WardogsClient.exe", "x", "").as_deref(),
            Some("Wardogs")
        );
        assert_eq!(game("chrome.exe", "anything", ""), None);
        assert_eq!(game("javaw.exe", "Launcher", ""), None);
        assert_eq!(
            game("Mine.exe", "x", "other.exe, mine.exe").as_deref(),
            Some("Mine")
        );
    }
    #[test]
    fn layout() {
        let root = std::env::temp_dir().join(format!("gc-layout-{}", stamp()));
        for (id, tab) in TABS.iter().enumerate() {
            let dir = root.join("Game").join(tab);
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join(if id == 3 { "a.png" } else { "a.mkv" }), b"x").unwrap();
        }
        let mut list = scan(&root);
        list.sort_by_key(|i| i.tab);
        assert_eq!(list.len(), 4);
        for (n, i) in list.iter().enumerate() {
            assert_eq!(i.tab, n);
            assert_eq!(i.game, "Game")
        }
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn export_and_recover() {
        let root = std::env::temp_dir().join(format!("gc-test-{}", stamp()));
        let dir = root.join("Game").join("Clips");
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("test.mkv");
        assert!(command("ffmpeg")
            .args([
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=size=320x180:duration=3",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=350:duration=3",
                "-c:v",
                "libx264",
                "-c:a",
                "aac"
            ])
            .arg(&path)
            .status()
            .unwrap()
            .success());
        let item = scan(&root).pop().unwrap();
        assert!(trim(&root, &item, 2., 1., true).is_err());
        assert!(path.exists());
        trim(&root, &item, 0.2, 1.5, false).unwrap();
        assert!(path.exists());
        assert_eq!(scan(&root).len(), 2);
        trim(&root, &item, 0.5, 2., true).unwrap();
        assert!(!path.exists());
        let files = scan(&root);
        assert_eq!(files.len(), 2);
        assert!(files.iter().all(|f| f.tab == 1));
        assert_eq!(fs::read_dir(root.join(".Recovery")).unwrap().count(), 1);
        fs::remove_dir_all(root).unwrap();
    }
}
