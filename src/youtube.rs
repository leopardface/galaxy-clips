// Installed-app OAuth with a temporary IPv4 loopback receiver and PKCE.
// Only the current user's desktop client profile and refresh token go to disk.
use super::*;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD as B64, Engine};
use sha2::{Digest, Sha256};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    time::Instant,
};
use url::Url;
#[derive(Default, Serialize, Deserialize, Clone)]
#[serde(default, rename_all = "PascalCase")]
pub struct Login {
    pub client_id: String,
    pub client_secret: String,
    pub refresh_token: String,
}
fn path() -> PathBuf {
    config_path().with_file_name("youtube-rust.dat")
}
pub fn load() -> Login {
    let file = if path().exists() {
        path()
    } else {
        path().with_file_name("youtube-oauth-profile.dat")
    };
    fs::read(file)
        .ok()
        .and_then(|bytes| share::crypt(bytes, false).ok())
        .and_then(|raw| serde_json::from_slice(&raw).ok())
        .unwrap_or_default()
}
fn nonce() -> Res<String> {
    let mut b = [0u8; 32];
    getrandom::getrandom(&mut b).map_err(err)?;
    Ok(B64.encode(b))
}
fn client() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .redirects(0)
        .timeout_connect(Duration::from_secs(20))
        .timeout_read(Duration::from_secs(120))
        .timeout_write(Duration::from_secs(120))
        .build()
}
fn failure(e: ureq::Error) -> String {
    match e {
        ureq::Error::Status(code, _) => format!(
            "YouTube returned HTTP {code}. Check your OAuth profile, upload permissions and quota."
        ),
        _ => "Could not reach YouTube.".into(),
    }
}
impl Login {
    fn token(&self, params: Vec<(&str, &str)>) -> Res<Value> {
        let mut form = vec![("client_id", self.client_id.as_str())];
        if !self.client_secret.is_empty() {
            form.push(("client_secret", self.client_secret.as_str()))
        }
        form.extend(params);
        client()
            .post("https://oauth2.googleapis.com/token")
            .send_form(&form)
            .map_err(failure)?
            .into_json()
            .map_err(|_| "Invalid Google response".to_string())
    }
    pub fn connect(mut self) -> Res<String> {
        if !self.client_id.ends_with(".apps.googleusercontent.com") {
            return Err("Enter a Google Desktop OAuth client ID".into());
        }
        let listener = TcpListener::bind("127.0.0.1:0").map_err(err)?;
        listener.set_nonblocking(true).map_err(err)?;
        let redirect = format!("http://{}/", listener.local_addr().map_err(err)?);
        let verifier = nonce()?;
        let challenge = B64.encode(Sha256::digest(verifier.as_bytes()));
        let state = nonce()?;
        let mut url = Url::parse("https://accounts.google.com/o/oauth2/v2/auth").unwrap();
        url.query_pairs_mut().extend_pairs([
            ("client_id", self.client_id.as_str()),
            ("redirect_uri", &redirect),
            ("scope", "https://www.googleapis.com/auth/youtube.upload"),
            ("response_type", "code"),
            ("access_type", "offline"),
            ("prompt", "consent"),
            ("code_challenge_method", "S256"),
            ("code_challenge", &challenge),
            ("state", &state),
        ]);
        webbrowser::open(url.as_str()).map_err(err)?;
        let start = Instant::now();
        let code = loop {
            if start.elapsed().as_secs() > 240 {
                return Err("YouTube sign-in timed out".into());
            }
            let (mut stream, _) = match listener.accept() {
                Ok(v) => v,
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(100));
                    continue;
                }
                Err(e) => return Err(err(e)),
            };
            stream.set_nonblocking(false).map_err(err)?;
            stream
                .set_read_timeout(Some(Duration::from_secs(3)))
                .map_err(err)?;
            let mut line = String::new();
            if BufReader::new((&stream).take(8192))
                .read_line(&mut line)
                .is_err()
            {
                continue;
            }
            let Some(query) = line
                .strip_prefix("GET /?")
                .and_then(|s| s.split_once(' '))
                .map(|v| v.0)
            else {
                continue;
            };
            let values: std::collections::HashMap<_, _> =
                url::form_urlencoded::parse(query.as_bytes())
                    .into_owned()
                    .collect();
            if values.get("state") != Some(&state) {
                continue;
            }
            let _=stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nConnection: close\r\n\r\nReturn to Galaxy Clips to check sign-in.");
            break values.get("code").ok_or("YouTube access declined")?.clone();
        };
        let token = self.token(vec![
            ("code", &code),
            ("redirect_uri", &redirect),
            ("grant_type", "authorization_code"),
            ("code_verifier", &verifier),
        ])?;
        self.refresh_token = token["refresh_token"]
            .as_str()
            .ok_or("Google did not issue a refresh token")?
            .into();
        fs::create_dir_all(path().parent().unwrap()).map_err(err)?;
        let bytes = share::crypt(serde_json::to_vec(&self).map_err(err)?, true)?;
        fs::write(path(), bytes).map_err(err)?;
        Ok("Connected to YouTube".into())
    }
    pub fn forget() -> Res<String> {
        if path().exists() {
            fs::remove_file(path()).map_err(err)?
        }
        Ok("Removed this app's saved YouTube login".into())
    }
    pub fn send(&self, files: Vec<Item>, privacy: &str, title: &str) -> Res<String> {
        let token = self.token(vec![
            ("refresh_token", &self.refresh_token),
            ("grant_type", "refresh_token"),
        ])?;
        let auth = format!(
            "Bearer {}",
            token["access_token"]
                .as_str()
                .ok_or("Sign into YouTube again")?
        );
        let agent = client();
        let mut links = Vec::new();
        for (n, item) in files.iter().enumerate() {
            let name = if title.trim().is_empty() {
                format!("{} highlight", item.game)
            } else {
                title.trim().to_owned()
            };
            let name = if files.len() > 1 {
                format!("{name} {}", n + 1)
            } else {
                name
            };
            let f = fs::File::open(&item.path).map_err(err)?;
            let length = f.metadata().map_err(err)?.len().to_string();
            let res=agent.post("https://www.googleapis.com/upload/youtube/v3/videos?uploadType=resumable&part=snippet,status")
 .set("Authorization",&auth).set("X-Upload-Content-Type","application/octet-stream").set("X-Upload-Content-Length",&length)
 .send_json(json!({"snippet":{"title":name},"status":{"privacyStatus":privacy}})).map_err(failure)?;
            let target =
                Url::parse(res.header("Location").ok_or("No upload URL returned")?).map_err(err)?;
            if target.scheme() != "https"
                || !target
                    .host_str()
                    .is_some_and(|h| h.ends_with(".googleapis.com"))
            {
                return Err("Invalid YouTube upload URL".into());
            }
            let info: Value = agent
                .put(target.as_str())
                .set("Authorization", &auth)
                .set("Content-Length", &length)
                .set("Content-Type", "application/octet-stream")
                .send(f)
                .map_err(failure)?
                .into_json()
                .map_err(err)?;
            links.push(format!(
                "https://youtu.be/{}",
                info["id"].as_str().ok_or("Missing YouTube video ID")?
            ))
        }
        Ok(links.join("  "))
    }
}
