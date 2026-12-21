use super::*;
use base64::{engine::general_purpose::STANDARD, Engine};
use std::{io::Write, os::windows::process::CommandExt, process::Stdio, ptr::null_mut as nil};
use windows_sys::Win32::{Foundation::LocalFree, Security::Cryptography::*};
#[derive(Default, Serialize, Deserialize, Clone)]
#[serde(rename_all = "PascalCase", default)]
pub struct Destination {
    pub name: String,
    encrypted_url: String,
    pub discord_user_id: String,
}
pub(crate) fn crypt(mut data: Vec<u8>, encrypt: bool) -> Res<Vec<u8>> {
    let blob = CRYPT_INTEGER_BLOB {
        cbData: data.len() as u32,
        pbData: data.as_mut_ptr(),
    };
    unsafe {
        let mut output = std::mem::zeroed();
        let ok = if encrypt {
            CryptProtectData(&blob, nil(), nil(), nil(), nil(), 1, &mut output)
        } else {
            CryptUnprotectData(&blob, nil(), nil(), nil(), nil(), 1, &mut output)
        };
        if ok == 0 {
            return Err("Windows could not access saved credentials".into());
        }
        let bytes = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        LocalFree(output.pbData.cast());
        Ok(bytes)
    }
}
fn path() -> PathBuf {
    config_path().with_file_name("discord-rust.json")
}
pub fn load() -> Vec<Destination> {
    let p = path();
    fs::read(if p.exists() {
        p
    } else {
        p.with_file_name("discord-destinations.v2.json")
    })
    .ok()
    .and_then(|v| serde_json::from_slice(&v).ok())
    .unwrap_or_default()
}
fn validate(url: &str) -> Res<()> {
    if let Some((id, key)) = url
        .strip_prefix("https://discord.com/api/webhooks/")
        .and_then(|s| s.split_once('/'))
    {
        if !id.is_empty()
            && id.bytes().all(|c| c.is_ascii_digit())
            && key.len() > 10
            && key
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
        {
            return Ok(());
        }
    }
    Err("Enter a discord.com webhook URL".into())
}
pub fn save(list: &[Destination]) -> Res<String> {
    fs::create_dir_all(path().parent().unwrap()).map_err(err)?;
    fs::write(path(), serde_json::to_vec_pretty(list).map_err(err)?).map_err(err)?;
    Ok("Destinations saved".into())
}
pub fn add(list: &mut Vec<Destination>, name: &str, url: &str, user: &str) -> Res<String> {
    validate(url)?;
    if name.trim().is_empty() || !user.bytes().all(|b| b.is_ascii_digit()) {
        return Err("Enter a name and optional numeric Discord ID".into());
    }
    let dest = Destination {
        name: name.into(),
        encrypted_url: STANDARD.encode(crypt(url.as_bytes().to_vec(), true)?),
        discord_user_id: user.into(),
    };
    list.retain(|d| !d.name.eq_ignore_ascii_case(name));
    list.push(dest);
    save(list)
}
pub fn edit_fields(dest: &Destination) -> Res<[String; 3]> {
    let url = String::from_utf8(crypt(STANDARD.decode(&dest.encrypted_url).map_err(err)?, false)?).map_err(err)?;
    Ok([dest.name.clone(), url, dest.discord_user_id.clone()])
}
pub fn change(list: &mut Vec<Destination>, index: Option<usize>, fields: &[String;3]) -> Res<String> {
    let name = fields[0].trim();
    let url = fields[1].trim();
    let user = fields[2].trim();
    validate(url)?;
    if name.is_empty() || !user.bytes().all(|b| b.is_ascii_digit()) { return Err("Enter a name and optional numeric Discord ID".into()); }
    if list.iter().enumerate().any(|(i,d)| Some(i) != index && d.name.eq_ignore_ascii_case(name)) { return Err("Destination name already exists".into()); }
    let dest = Destination { name: name.into(), encrypted_url: STANDARD.encode(crypt(url.as_bytes().to_vec(),true)?), discord_user_id: user.into() };
    let mut next = list.clone();
    if let Some(i) = index { *next.get_mut(i).ok_or("Destination no longer exists")? = dest; } else { next.push(dest); }
    let result = save(&next)?;
    *list = next;
    Ok(result)
}
pub fn discord_format(item: &Item) -> bool {
    item.path.extension().and_then(|x| x.to_str()).is_some_and(|x| matches!(x.to_ascii_lowercase().as_str(), "mp4" | "png" | "jpg" | "jpeg"))
}
pub fn send(dest: Destination, item: Item) -> Res<String> {
    if !discord_format(&item) { return Err("Discord video uploads require MP4".into()); }
    if fs::metadata(&item.path).map_err(err)?.len() > 20 * 1024 * 1024 {
        return Err("Discord limit in Galaxy Clips is 20 MB".into());
    }
    let url = String::from_utf8(crypt(
        STANDARD.decode(dest.encrypted_url).map_err(err)?,
        false,
    )?)
    .map_err(err)?;
    validate(&url)?;
    let user = dest.discord_user_id;
    let payload = if !user.is_empty() && user.bytes().all(|b| b.is_ascii_digit()) {
        json!({"content":format!("<@{user}>"),"allowed_mentions":{"parse":[],"users":[user]}})
    } else {
        json!({"allowed_mentions":{"parse":[]}})
    };
    let ext = item.path.extension().unwrap().to_string_lossy();
    let path = item.path.to_string_lossy().replace('\\', "/");
    let mut child = Command::new(
        PathBuf::from(std::env::var_os("SystemRoot").ok_or("Missing Windows folder")?)
            .join("System32/curl.exe"),
    )
    .creation_flags(0x08000000)
    .args([
        "-q",
        "--silent",
        "--fail",
        "--max-time",
        "180",
        "--config",
        "-",
        "--form-string",
        &format!("payload_json={payload}"),
        "--form",
        &format!("files[0]=@\"{path}\";filename=GalaxyClip.{ext}"),
    ])
    .stdin(Stdio::piped())
    .stdout(Stdio::null())
    .spawn()
    .map_err(err)?;
    writeln!(child.stdin.take().unwrap(), "url = \"{url}?wait=true\"").map_err(err)?;
    if child.wait().map_err(err)?.success() {
        Ok(format!("Uploaded to {}", dest.name))
    } else {
        Err("Discord upload failed. Check the webhook and file size.".into())
    }
}
