// Compatibility with the v2.13.13 LibraryLayout and Settings files.
use super::*;

fn category(name: &str) -> Option<usize> {
    match name.to_ascii_lowercase().as_str() {
        "clips" => Some(0),
        "edited" | "edited clips" => Some(1),
        "sessions" | "full sessions" => Some(2),
        "screenshots" => Some(3),
        _ => None,
    }
}
fn from_filename(stem: &str) -> &str {
    for (i, _) in stem.match_indices(['_', '-', ' ']) {
        let tail = &stem.as_bytes()[i + 1..];
        if tail.len() >= 10
            && (tail.starts_with(b"19") || tail.starts_with(b"20"))
            && tail[..10].iter().enumerate().all(|(j, c)| {
                if j == 4 || j == 7 {
                    matches!(*c, b'-' | b'_')
                } else {
                    c.is_ascii_digit()
                }
            })
        {
            return &stem[..i];
        }
    }
    "Unsorted"
}
pub fn classify(relative: &Path, image: bool) -> (String, usize) {
    let stem = relative.file_stem().unwrap_or_default().to_string_lossy();
    let dirs: Vec<_> = relative
        .parent()
        .unwrap_or(Path::new(""))
        .iter()
        .map(|p| p.to_string_lossy())
        .collect();
    let edited = dirs.iter().any(|s| category(s) == Some(1))
        || stem.split(['_', ' ', '-']).any(|s| {
            matches!(
                s.to_ascii_lowercase().as_str(),
                "edit" | "edited" | "trim" | "trimmed"
            )
        });
    let tab = if image {
        3
    } else if edited {
        1
    } else {
        dirs.iter().find_map(|s| category(s)).unwrap_or(0)
    };
    let name = dirs
        .iter()
        .find(|s| category(s).is_none() && !s.eq_ignore_ascii_case("Incoming"))
        .map(|s| s.as_ref())
        .unwrap_or_else(|| from_filename(&stem));
    let name = name.trim_matches(['.', ' ']);
    let label = if name.is_empty() {
        "Unsorted".into()
    } else {
        game(name, "", "").unwrap_or_else(|| name.into())
    };
    (label, tab)
}
fn resolution(value: &Value) -> Option<[u32; 2]> {
    let (w, h) = value.as_str()?.split_once('x')?;
    let (w, h) = (w.parse::<u32>().ok()?, h.parse::<u32>().ok()?);
    ((320..=7680).contains(&w) && (200..=4320).contains(&h) && w % 2 == 0 && h % 2 == 0)
        .then_some([w, h])
}
pub fn settings(v: &Value) -> Config {
    let mut c = Config::default();
    if let Some(r) = v["ClipFolder"].as_str().filter(|s| !s.is_empty()) {
        c.root = r.into()
    }
    c.custom = v["CustomGameExecutables"]
        .as_str()
        .unwrap_or_default()
        .into();
    c.seconds = v["ReplaySeconds"].as_u64().unwrap_or(120).clamp(10, 600) as u32;
    c.audio = match v["AudioMode"].as_str() {
        Some("desktop") => "Desktop",
        Some("none") => "Muted",
        _ => "Game",
    }
    .into();
    c.display = v["CaptureMode"] == "display";
    c.cursor = v["CaptureCursor"].as_bool().unwrap_or(true);
    c.fps = v["ReplayFps"]
        .as_u64()
        .filter(|v| [30, 60, 120].contains(v))
        .unwrap_or(60) as u32;
    c.size = resolution(&v["OutputResolution"]).unwrap_or(c.size);
    c.canvas = resolution(&v["CanvasResolution"]).unwrap_or(c.canvas);
    if matches!(
        v["VideoEncoder"].as_str(),
        Some("nvenc" | "nvenc_h264" | "obs_nvenc_h264_tex")
    ) {
        c.encoder = "obs_nvenc_h264_tex".into()
    }
    if v["VideoEncoder"] == "nvenc_hevc" {
        c.encoder = "obs_nvenc_hevc_tex".into()
    }
    if v["VideoEncoder"] == "nvenc_av1" {
        c.encoder = "obs_nvenc_av1_tex".into()
    }
    if v["RecordingQuality"] == "HQ" {
        c.bitrate = 24000
    }
    for (id, prefix) in ["Save", "Screenshot"].iter().enumerate() {
        let k = v[format!("{prefix}HotkeyKey")].as_u64().unwrap_or(0);
        if matches!(k,48..=57|65..=90|96..=105|112..=135) {
            c.shortcuts[id] = [
                k as u32,
                v[format!("{prefix}HotkeyModifiers")].as_u64().unwrap_or(0) as u32 & 15,
            ]
        }
    }
    if c.shortcuts[0] == c.shortcuts[1] {
        c.shortcuts = Config::default().shortcuts
    }
    c
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn old_layout() {
        for (p, image, expected, tab) in [
            ("WardogsClient/Clips/x_edit_1.mp4", false, "Wardogs", 1),
            ("Sessions/GTA5/x.mkv", false, "GTA V", 2),
            (
                "Incoming/WardogsClient_2026-11-11_063901_trimmed.mp4",
                false,
                "Wardogs",
                1,
            ),
            (
                "FiveM/Clips/Imported/Edited Clips/nested/x.mp4",
                false,
                "FiveM",
                1,
            ),
            ("FiveM/Edited/image.jpg", true, "FiveM", 3),
            ("Game/Clips/credit.mp4", false, "Game", 0),
        ] {
            assert_eq!(classify(Path::new(p), image), (expected.to_string(), tab))
        }
    }
    #[test]
    fn settings_import() {
        let c = settings(
            &json!({"ReplaySeconds":90,"ReplayFps":30,"CaptureCursor":false,"OutputResolution":"2560x1440","CanvasResolution":"desktop","AudioMode":"desktop","SaveHotkeyKey":117,"SaveHotkeyModifiers":2}),
        );
        assert_eq!(c.seconds, 90);
        assert!(!c.cursor);
        assert_eq!(c.fps, 30);
        assert_eq!(c.size, [2560, 1440]);
        assert_eq!(c.canvas, [1920, 1080]);
        assert_eq!(c.audio, "Desktop");
        assert_eq!(c.shortcuts[0], [117, 2]);
    }
}
