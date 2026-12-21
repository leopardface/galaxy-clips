use super::*;
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Edit {
    pub crop: usize,
    pub rotation: usize,
    pub speed: f64,
    pub volume: u32,
    pub codec: usize,
    pub caption: String,
    pub position: usize,
}
impl Default for Edit {
    fn default() -> Self {
        Self {
            crop: 0,
            rotation: 0,
            speed: 1.,
            volume: 100,
            codec: 0,
            caption: String::new(),
            position: 1,
        }
    }
}
impl Edit {
    fn filters(&self, caption: bool) -> Vec<String> {
        let mut filters = vec![];
        if self.rotation > 0 {
            filters.push(
                ["", "transpose=clock", "hflip,vflip", "transpose=cclock"][self.rotation].into(),
            )
        }
        if self.crop > 0 {
            let ratio = ["1", "16/9", "9/16", "1", "4/3"][self.crop];
            filters.push(format!(
                "crop='trunc(min(iw,ih*({ratio}))/2)*2':'trunc(min(ih,iw/({ratio}))/2)*2'"
            ))
        }
        if caption {
            let y = ["h*0.07", "h*0.93-text_h", "(h-text_h)/2"][self.position];
            let font = if cfg!(windows) {
                "fontfile=caption.ttf:"
            } else {
                ""
            };
            filters.push(format!("drawtext={font}textfile=caption.txt:expansion=none:fontcolor=white:fontsize=h/20:borderw=3:bordercolor=black:x=(w-text_w)/2:y={y}"))
        }
        if self.speed != 1. {
            filters.push(format!("setpts=(PTS-STARTPTS)/{}", self.speed))
        }
        if self.codec == 3 {
            filters.push("fps=15,scale='min(800,iw)':-2".into())
        } else {
            filters.push("scale=trunc(iw/2)*2:trunc(ih/2)*2,format=yuv420p".into())
        }
        filters
    }
}
pub fn export(
    root: &Path,
    item: &Item,
    start: f64,
    end: f64,
    replace: bool,
    edit: &Edit,
) -> Res<String> {
    if !(start >= 0.
        && end - start >= 0.1
        && end <= duration(&item.path) + 0.05
        && (0.5..=2.).contains(&edit.speed))
    {
        return Err("Check the trim range".into());
    }
    let dir = root.join(&item.game).join(TABS[1]);
    fs::create_dir_all(&dir).map_err(err)?;
    let ext = if edit.codec == 3 { "gif" } else { "mp4" };
    let id = stamp();
    let out = dir.join(format!("Edit-{id}.{ext}"));
    let work = dir.join(format!(".render-{id}"));
    fs::create_dir(&work).map_err(err)?;
    let temp = work.join(format!("result.{ext}"));
    let result = (|| -> Res<()> {
        let caption = !edit.caption.trim().is_empty();
        if caption {
            #[cfg(windows)]
            fs::copy(
                PathBuf::from(std::env::var_os("SystemRoot").ok_or("Missing fonts directory")?)
                    .join("Fonts/arial.ttf"),
                work.join("caption.ttf"),
            )
            .map_err(err)?;
            fs::write(work.join("caption.txt"), &edit.caption).map_err(err)?;
        }
        let mut c = command("ffmpeg");
        c.current_dir(&work)
            .args([
                "-v",
                "error",
                "-nostdin",
                "-n",
                "-ss",
                &start.to_string(),
                "-t",
                &(end - start).to_string(),
                "-i",
            ])
            .arg(&item.path)
            .args(["-vf", &edit.filters(caption).join(",")]);
        if edit.codec == 3 || edit.volume == 0 {
            c.arg("-an");
        } else {
            c.args([
                "-af",
                &format!("atempo={},volume={}", edit.speed, edit.volume as f64 / 100.),
                "-c:a",
                "aac",
            ]);
        }
        if edit.codec != 3 {
            let (codec, preset, crf) = [
                ("libx264", "veryfast", "18"),
                ("libx265", "fast", "22"),
                ("libsvtav1", "8", "28"),
            ][edit.codec];
            c.args([
                "-c:v",
                codec,
                "-preset",
                preset,
                "-crf",
                crf,
                "-movflags",
                "+faststart",
            ]);
        }
        let result = c.arg(&temp).output().map_err(err)?;
        let len = duration(&temp);
        if !result.status.success() || len <= 0. || (len - (end - start) / edit.speed).abs() > 0.25
        {
            return Err(format!(
                "Export failed. Original kept. {}",
                String::from_utf8_lossy(&result.stderr)
                    .chars()
                    .take(320)
                    .collect::<String>()
            ));
        }
        if out.exists() {
            return Err("Destination already exists".into());
        }
        fs::rename(&temp, &out).map_err(err)
    })();
    let _ = fs::remove_file(&temp);
    let _ = fs::remove_file(work.join("caption.txt"));
    let _ = fs::remove_file(work.join("caption.ttf"));
    let _ = fs::remove_dir(&work);
    result?;
    if replace {
        for delay in [0, 100, 250, 500, 1000, 1500] {
            std::thread::sleep(Duration::from_millis(delay));
            let m = fs::metadata(&item.path).map_err(err)?;
            if m.len() != item.bytes || m.modified().ok() != Some(item.date) {
                return Err("Edit saved. Original changed and was kept.".into());
            }
            if archive(root, item).is_ok() {
                return Ok(format!("Saved {}", out.display()));
            }
        }
        return Err("Edit saved. Original still in use and was kept.".into());
    }
    Ok(format!("Saved {}", out.display()))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn transformed_export() {
        let root = std::env::temp_dir().join(format!("gc-effects-{}", stamp()));
        let dir = root.join("Wardogs").join("Clips");
        fs::create_dir_all(&dir).unwrap();
        let src = dir.join("original.mp4");
        assert!(command("ffmpeg")
            .args([
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=size=320x180:duration=3",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=400:duration=3",
                "-c:v",
                "libx264",
                "-c:a",
                "aac"
            ])
            .arg(&src)
            .status()
            .unwrap()
            .success());
        let i = scan(&root).pop().unwrap();
        for codec in [0, 3] {
            let edit = Edit {
                volume: 60,
                rotation: 1,
                crop: 3,
                caption: "100%: Galaxy Clips".into(),
                speed: 2.,
                codec,
                ..Default::default()
            };
            export(&root, &i, 0., 2., false, &edit).unwrap();
        }
        assert_eq!(scan(&root).iter().filter(|x| x.tab == 1).count(), 2);
        assert!(src.exists());
        fs::remove_dir_all(root).unwrap()
    }
}
