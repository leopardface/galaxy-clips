use super::*;
use image::{DynamicImage, ImageFormat};
use sha2::{Digest, Sha256};
use std::io::Cursor;

fn location(item: &Item) -> Option<PathBuf> {
    let root = PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
        .join("GalaxyClips").join("thumbnails-v1");
    let key = Sha256::digest(item.path.as_os_str().as_encoded_bytes());
    Some(root.join(format!("{key:x}.thumb")))
}

#[cfg(windows)]
pub fn remove(item: &Item) {
    if let Some(path) = location(item) {
        let _ = fs::remove_file(path);
    }
}

// One entry per path. Replacing a recording overwrites its old preview.
fn stamp(item: &Item) -> Option<[u8; 24]> {
    let mut stamp = [0; 24];
    stamp[..8].copy_from_slice(&item.bytes.to_le_bytes());
    stamp[8..].copy_from_slice(&item.date.duration_since(UNIX_EPOCH).ok()?.as_nanos().to_le_bytes());
    Some(stamp)
}

fn read(file: &Path, item: &Item) -> Option<(f64, DynamicImage)> {
    if fs::metadata(file).ok()?.len() > 512 * 1024 { return None; }
    let data = fs::read(file).ok()?;
    if data.get(..24)? != stamp(item)? { return None; }
    let seconds = f64::from_le_bytes(data.get(24..32)?.try_into().ok()?);
    if !seconds.is_finite() || seconds < 0. { return None; }
    let mut reader = image::ImageReader::with_format(Cursor::new(&data[32..]), ImageFormat::Png);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(384);
    limits.max_image_height = Some(216);
    reader.limits(limits);
    Some((seconds, reader.decode().ok()?))
}

fn write(file: &Path, item: &Item, seconds: f64, image: &DynamicImage) -> Option<()> {
    let mut data = Cursor::new(Vec::new());
    use std::io::Write;
    data.write_all(&stamp(item)?).ok()?;
    data.write_all(&seconds.to_le_bytes()).ok()?;
    image.write_to(&mut data, ImageFormat::Png).ok()?;
    fs::create_dir_all(file.parent()?).ok()?;
    let tmp = file.with_extension(format!("{}.tmp", std::process::id()));
    if fs::write(&tmp, data.into_inner()).and_then(|_| fs::rename(&tmp, file)).is_err() {
        let _ = fs::remove_file(tmp);
        return None;
    }
    Some(())
}

pub fn load(item: &Item) -> (f64, Option<DynamicImage>) {
    let file = location(item);
    if let Some((seconds, image)) = file.as_deref().and_then(|p| read(p, item)) {
        return (seconds, Some(image));
    }
    let (seconds, image) = generate(item);
    let image = image.map(|im| im.thumbnail(384, 216));
    if let (Some(file), Some(im)) = (file, &image) {
        if item.tab == 3 || (seconds.is_finite() && seconds > 0.) {
            let _ = write(&file, item, seconds, im);
        }
    }
    (seconds, image)
}

#[cfg(test)]
#[test]
fn cache_rejects_changed_and_corrupt_previews() {
    let file = std::env::temp_dir().join(format!("galaxy-{}.thumb", std::process::id()));
    let mut item = Item { path: "test.mp4".into(), game: "Game".into(), tab: 0,
        date: UNIX_EPOCH + Duration::from_secs(5), bytes: 150 };
    write(&file, &item, 3.25, &DynamicImage::new_rgba8(32, 18)).unwrap();
    let (seconds, image) = read(&file, &item).unwrap();
    assert_eq!((seconds, image.width(), image.height()), (3.25, 32, 18));
    item.bytes += 1;
    assert!(read(&file, &item).is_none());
    item.bytes -= 1;
    item.date += Duration::from_nanos(1);
    assert!(read(&file, &item).is_none());
    item.date -= Duration::from_nanos(1);
    fs::write(&file, b"broken").unwrap();
    assert!(read(&file, &item).is_none());
    fs::remove_file(file).unwrap();
}

fn generate(i: &Item) -> (f64, Option<DynamicImage>) {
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
    (seconds, img)
}
