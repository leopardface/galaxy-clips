use super::*;
use semver::Version;
use sha2::{Digest, Sha256};

pub const VERSION: &str = match option_env!("GALAXY_VERSION") {
    Some(v) => v,
    None => env!("CARGO_PKG_VERSION"),
};
pub fn label(version: &str) -> String {
    match version.strip_prefix("3.0.0-beta.") {
        Some(build) => format!("2.0 Beta · Build {build}"),
        None => format!("v{version}"),
    }
}
const SETUP: &str = "GalaxyClips-Rust-Setup.exe";

pub fn repository(raw: &str) -> Res<String> {
    let s = raw.trim().trim_end_matches('/');
    let s = s.strip_prefix("https://github.com/").unwrap_or(s);
    let s = s.strip_suffix(".git").unwrap_or(s);
    let (owner, project) = s
        .split_once('/')
        .ok_or("Enter the public GitHub URL or owner/repository")?;
    if owner.is_empty()
        || owner.len() > 39
        || !owner
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-')
        || project.is_empty()
        || project.len() > 100
        || matches!(project, "." | "..")
        || !project
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
    {
        return Err("Enter a GitHub repository, e.g. owner/GalaxyClips".into());
    }
    Ok(s.to_owned())
}
#[derive(Debug, Clone)]
pub struct Release {
    pub version: Version,
    pub preview: bool,
    pub notes: String,
    pub page: String,
    url: String,
    hash: String,
    size: u64,
}
fn select(repo: &str, current: &str, beta: bool, body: &[u8]) -> Res<Option<Release>> {
    let current = Version::parse(current).map_err(err)?;
    let entries: Vec<Value> =
        serde_json::from_slice(body).map_err(|_| "Invalid response from GitHub")?;
    let mut best = None;
    for r in &entries {
        if r["draft"] == true {
            continue;
        }
        let tag = r["tag_name"].as_str().unwrap_or_default();
        let Ok(v) = Version::parse(tag.trim_start_matches('v')) else {
            continue;
        };
        if !v.build.is_empty()
            || v <= current
            || !beta && (!v.pre.is_empty() || r["prerelease"] == true)
        {
            continue;
        }
        if best.as_ref().is_some_and(|(prev, _, _)| &v <= prev) {
            continue;
        }
        best = Some((v, tag, r));
    }
    let Some((version, tag, r)) = best else {
        return Ok(None);
    };
    let asset = r["assets"]
        .as_array()
        .and_then(|a| {
            a.iter()
                .find(|a| a["name"] == SETUP && a["state"] == "uploaded")
        })
        .ok_or("New release is missing GalaxyClips-Rust-Setup.exe")?;
    let hash = asset["digest"]
        .as_str()
        .and_then(|d| d.strip_prefix("sha256:"))
        .filter(|h| h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or("Missing GitHub SHA-256. Installation blocked.")?;
    let size = asset["size"]
        .as_u64()
        .filter(|n| *n > 0 && *n <= 64 * 1024 * 1024)
        .ok_or("Unexpected installer size")?;
    Ok(Some(Release {
        preview: !version.pre.is_empty() || r["prerelease"] == true,
        version,
        notes: r["body"]
            .as_str()
            .unwrap_or_default()
            .chars()
            .take(1500)
            .collect(),
        page: format!("https://github.com/{repo}/releases/tag/{tag}"),
        url: format!("https://github.com/{repo}/releases/download/{tag}/{SETUP}"),
        hash: hash.to_ascii_lowercase(),
        size,
    }))
}
fn verify(r: &Release, data: &[u8]) -> Res<()> {
    if data.len() as u64 != r.size
        || !data.starts_with(b"MZ")
        || format!("{:x}", Sha256::digest(data)) != r.hash
    {
        return Err("The installer failed verification. Update cancelled.".into());
    }
    Ok(())
}
fn fetch(url: &str, max: u64) -> Res<Vec<u8>> {
    #[cfg(windows)]
    let mut cmd = {
        use std::os::windows::process::CommandExt;
        let mut c = Command::new(
            PathBuf::from(std::env::var_os("SystemRoot").ok_or("Missing Windows path")?)
                .join("System32/curl.exe"),
        );
        c.creation_flags(0x08000000);
        c
    };
    #[cfg(not(windows))]
    let mut cmd = Command::new("curl");
    let out = cmd
        .args([
            "-q",
            "-fsSL",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--max-filesize",
            &max.to_string(),
            "--connect-timeout",
            "12",
            "--max-time",
            "120",
            "-A",
            "GalaxyClips-Updater",
            url,
        ])
        .output()
        .map_err(err)?;
    if !out.status.success() {
        let message = String::from_utf8_lossy(&out.stderr);
        return Err(if message.contains("404") {
            "Repository or release not found. Check that it is public.".into()
        } else if message.contains("403") || message.contains("429") {
            "GitHub refused the request. Try again later.".into()
        } else {
            format!("GitHub download failed. {}", message.trim())
        });
    }
    Ok(out.stdout)
}
pub fn check(s: &str, beta: bool) -> Res<Option<Release>> {
    let repo = repository(s)?;
    let data = fetch(
        &format!("https://api.github.com/repos/{repo}/releases?per_page=100"),
        8 * 1024 * 1024,
    )?;
    select(&repo, VERSION, beta, &data)
}
#[cfg(windows)]
pub fn install(r: Release) -> Res<()> {
    use std::io::Write;
    let data = fetch(&r.url, r.size)?;
    verify(&r, &data)?;
    let dir = config_path().with_file_name("Updates");
    fs::create_dir_all(&dir).map_err(err)?;
    let path = dir.join(format!("GalaxyClips-{}-{}.exe", r.version, stamp()));
    let mut f = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&path)
        .map_err(err)?;
    f.write_all(&data).map_err(err)?;
    f.sync_all().map_err(err)?;
    drop(f);
    verify(&r, &fs::read(&path).map_err(err)?)?;
    Command::new(&path)
        .current_dir(dir)
        .arg("/GALAXYUPDATE")
        .spawn()
        .map_err(err)?;
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    fn release(tag: &str) -> Value {
        json!({"tag_name":tag,"assets":[{"name":SETUP,"state":"uploaded","size":4,"digest":format!("sha256:{:x}",Sha256::digest(b"MZab"))}]})
    }
    #[test]
    fn only_repository_paths() {
        assert_eq!(
            repository("https://github.com/test/clip.git").unwrap(),
            "test/clip"
        );
        for s in [
            "https://other.example/test/clip",
            "a/..",
            "a/b?x",
            "a/b/releases",
            "a/b#foo",
            "",
        ] {
            assert!(repository(s).is_err())
        }
    }
    #[test]
    fn choose_newest_and_verify() {
        let data=json!([release("v3.0.0-beta.9"),release("v3.0.0-beta.10"),{"draft":true,"tag_name":"v9.0.0"}]).to_string();
        let r = select("a/b", "3.0.0-beta.2", true, data.as_bytes())
            .unwrap()
            .unwrap();
        assert_eq!(r.version.to_string(), "3.0.0-beta.10");
        verify(&r, b"MZab").unwrap();
        assert!(verify(&r, b"MZcd").is_err());
        assert!(select("a/b", "3.0.0-beta.10", true, data.as_bytes())
            .unwrap()
            .is_none());
        assert!(select("a/b", "2.9.0", false, data.as_bytes()).unwrap().is_none());
    }
    #[test]
    fn beta_is_optional_even_on_an_installed_beta() {
        let mut preview = release("v3.2.0");
        preview["prerelease"] = json!(true);
        let data = json!([preview,release("v3.1.0-beta.2"),release("v3.0.0")]).to_string();
        let pick = |current, beta| select("a/b", current, beta, data.as_bytes()).unwrap()
            .map(|r| r.version.to_string());
        assert_eq!(pick("3.0.0-beta.26", false).as_deref(), Some("3.0.0"));
        assert_eq!(pick("3.0.0", false), None);
        assert_eq!(pick("3.0.0", true).as_deref(), Some("3.2.0"));
        assert_eq!(pick("3.2.0", true), None);
        assert_eq!(label("3.0.0-beta.26"), "2.0 Beta · Build 26");
    }
    #[test]
    fn require_digest() {
        let mut a = release("v3.1.0");
        a["assets"][0]["digest"] = Value::Null;
        assert!(select("a/b", "3.0.0", false, json!([a]).to_string().as_bytes()).is_err());
    }
    #[test]
    #[ignore]
    fn live_github() {
        assert!(check("obs-rust/obs-studio", false).unwrap().is_none())
    }
}
