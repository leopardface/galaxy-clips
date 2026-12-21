#![cfg_attr(windows, windows_subsystem = "windows")]
mod update;
#[cfg(windows)]
mod updates_ui;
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
}
fn config_path() -> PathBuf {
    PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default())
        .join("GalaxyClips")
        .join("rust-v3.json")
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
    let mut c = Config::default();
    if let Ok(s) = fs::read(p.with_file_name("settings.json")) {
        if let Ok(v) = serde_json::from_slice::<Value>(&s) {
            if let Some(r) = v["ClipFolder"].as_str().filter(|s| !s.is_empty()) {
                c.root = r.into()
            }
            c.custom = v["CustomGameExecutables"]
                .as_str()
                .unwrap_or_default()
                .into();
            c.seconds = v["ReplaySeconds"].as_u64().unwrap_or(120).clamp(10, 600) as u32;
        }
    }
    c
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
fn scan(root: &Path) -> Vec<Item> {
    fn visit(p: &Path, depth: usize, items: &mut Vec<Item>) {
        for entry in fs::read_dir(p).into_iter().flatten().flatten() {
            let f = entry.path();
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() && depth < 3 {
                visit(&f, depth + 1, items)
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
            if !(image || matches!(&*ext, "mp4" | "mkv" | "mov" | "webm" | "avi" | "m4v")) {
                continue;
            }
            let parent = p.file_name().unwrap_or_default().to_string_lossy();
            let folder = TABS.iter().position(|x| x.eq_ignore_ascii_case(&parent));
            let name = if depth == 0 || depth == 1 && folder.is_some() {
                "Unsorted".into()
            } else if folder.is_some() {
                p.parent()
                    .unwrap()
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned()
            } else {
                parent.into_owned()
            };
            if let Ok(m) = entry.metadata() {
                items.push(Item {
                    path: f,
                    game: name,
                    tab: if image { 3 } else { folder.unwrap_or(0) },
                    date: m.modified().unwrap_or(UNIX_EPOCH),
                    bytes: m.len(),
                })
            }
        }
    }
    let mut v = vec![];
    visit(root, 0, &mut v);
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
fn trim(root: &Path, item: &Item, start: f64, end: f64, replace: bool) -> Res<String> {
    if !(start >= 0. && end - start >= 0.1 && end <= duration(&item.path) + 0.05) {
        return Err("Check the trim range".into());
    }
    let dir = root.join(&item.game).join(TABS[1]);
    fs::create_dir_all(&dir).map_err(err)?;
    let out = dir.join(format!("Edit-{}.mp4", stamp()));
    let r = command("ffmpeg")
        .args([
            "-v",
            "error",
            "-nostdin",
            "-n",
            "-ss",
            &start.to_string(),
            "-i",
        ])
        .arg(&item.path)
        .args([
            "-t",
            &(end - start).to_string(),
            "-c:v",
            "libx264",
            "-preset",
            "veryfast",
            "-crf",
            "18",
            "-c:a",
            "aac",
            "-movflags",
            "+faststart",
        ])
        .arg(&out)
        .output()
        .map_err(err)?;
    if !r.status.success() || (duration(&out) - (end - start)).abs() > 0.25 || duration(&out) <= 0.
    {
        return Err(format!(
            "Export failed. Original kept. {}",
            String::from_utf8_lossy(&r.stderr)
        ));
    }
    if replace {
        let m = fs::metadata(&item.path).map_err(err)?;
        if m.len() != item.bytes || m.modified().ok() != Some(item.date) {
            return Err("Saved edit. Original changed and was kept.".into());
        }
        archive(root, item).map_err(|e| format!("Saved edit. Original kept: {e}"))?;
    }
    Ok(format!("Saved {}", out.display()))
}
fn archive(root: &Path, i: &Item) -> Res<()> {
    let dir = root.join(".Recovery");
    fs::create_dir_all(&dir).map_err(err)?;
    let path = dir.join(format!(
        "{}-{}.bak",
        stamp(),
        i.path.file_name().unwrap().to_string_lossy()
    ));
    fs::rename(&i.path, path).map_err(err)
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
