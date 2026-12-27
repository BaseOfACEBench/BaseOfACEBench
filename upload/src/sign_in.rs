//! Signing in to Google, as its guide for desktop programs describes:
//! https://developers.google.com/identity/protocols/oauth2/native-app
//!
//! Never print a token, a code or the client secret.

use std::{
    fs::{self, OpenOptions},
    io::{BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use anyhow::{Context, Result, anyhow, bail, ensure};
use base64::{Engine, prelude::BASE64_URL_SAFE_NO_PAD};
use reqwest::{Url, blocking::Client};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::problem;

/// What a sign-in allows, and the file that keeps it. Each has its own, so that uploading never
/// holds more rights than it needs.
#[derive(Clone, Copy)]
pub struct Access {
    scope: &'static str,
    file: &'static str,
}

/// Can upload, but not read or delete.
pub const UPLOAD: Access = Access { scope: "https://www.googleapis.com/auth/youtube.upload", file: "token.json" };
/// Can do nearly anything to the channel. Google has nothing narrower that can change a video.
pub const EDIT: Access = Access { scope: "https://www.googleapis.com/auth/youtube.force-ssl", file: "edit-token.json" };

/// What Google answered to a request for a token.
enum Answer {
    Token(Value),
    /// The sign-in was revoked or has expired.
    Expired,
}

pub struct Account<'a> {
    pub client: &'a Client,
    /// Holds client_secret.json, and the access's own file once signed in.
    pub folder: PathBuf,
    pub access: Access,
}

fn text<'v>(value: &'v Value, name: &str) -> Result<&'v str> {
    value[name].as_str().with_context(|| format!("no {name}"))
}

fn random() -> String {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).expect("no random numbers");
    BASE64_URL_SAFE_NO_PAD.encode(bytes)
}

impl Account<'_> {
    fn read(&self, name: &str) -> Result<Option<Value>> {
        let path = self.folder.join(name);
        if !path.exists() {
            return Ok(None);
        }
        let data = fs::read(&path).with_context(|| path.display().to_string())?;
        // The error would quote the file.
        Ok(Some(serde_json::from_slice(&data).map_err(|_| anyhow!("{} is not valid JSON", path.display()))?))
    }

    fn save(&self, token: &Value) -> Result<()> {
        let (path, new) = (self.folder.join(self.access.file), self.folder.join(format!("{}.new", self.access.file)));
        let _ = fs::remove_file(&new); // Or it could keep other permissions.
        let mut file = OpenOptions::new().write(true).create_new(true).mode(0o600).open(&new)
            .with_context(|| new.display().to_string())?;
        file.write_all(token.to_string().as_bytes())?;
        fs::rename(&new, &path).with_context(|| path.display().to_string())
    }

    fn ask(&self, url: &str, form: &[(&str, &str)]) -> Result<Answer> {
        let reply = self.client.post(url).form(form).send().map_err(|e| anyhow!("signing in: {}", problem(&e)))?;
        let ok = reply.status().is_success();
        let reply: Value = reply.json().map_err(|e| anyhow!("signing in: {}", problem(&e)))?;
        match reply["error"].as_str() {
            None if ok => Ok(Answer::Token(reply)),
            Some("invalid_grant") => Ok(Answer::Expired),
            error => bail!("Google refused the sign-in: {} {}", error.unwrap_or("no reason"),
                reply["error_description"].as_str().unwrap_or("")),
        }
    }

    /// A fresh access token from the last sign-in, if that is still good.
    pub fn renew(&self) -> Result<Option<String>> {
        let Some(mut token) = self.read(self.access.file)? else { return Ok(None) };
        let form = [
            ("grant_type", "refresh_token"), ("refresh_token", text(&token, "refresh_token")?),
            ("client_id", text(&token, "client_id")?), ("client_secret", text(&token, "client_secret")?),
        ];
        let Answer::Token(new) = self.ask(text(&token, "token_uri")?, &form)? else { return Ok(None) };
        let access = text(&new, "access_token")?.to_string();
        token["token"] = json!(access);
        // We always renew, so don't keep a time that is no longer right.
        if let Some(token) = token.as_object_mut() {
            token.shift_remove("expiry");
        }
        if let Some(refresh) = new["refresh_token"].as_str() {
            token["refresh_token"] = json!(refresh);
        }
        self.save(&token)?;
        Ok(Some(access))
    }

    /// An access token. Opens a browser if you have to sign in.
    pub fn token(&self) -> Result<String> {
        match self.renew()? {
            Some(token) => Ok(token),
            None => self.sign_in(open_browser),
        }
    }

    fn sign_in(&self, open: impl FnOnce(&str)) -> Result<String> {
        let secret = self.read("client_secret.json")?
            .with_context(|| format!("missing {}: see docs/publishing.md", self.folder.join("client_secret.json").display()))?;
        let program = &secret["installed"];
        let (id, password, token_url) =
            (text(program, "client_id")?, text(program, "client_secret")?, text(program, "token_uri")?);
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let here = format!("http://127.0.0.1:{}", listener.local_addr()?.port());
        let (state, verifier) = (random(), random());
        let challenge = BASE64_URL_SAFE_NO_PAD.encode(Sha256::digest(&verifier));
        let url = Url::parse_with_params(text(program, "auth_uri")?, [
            ("client_id", id), ("redirect_uri", &here), ("response_type", "code"), ("scope", self.access.scope), ("state", &state),
            ("code_challenge", &challenge), ("code_challenge_method", "S256"), ("access_type", "offline"),
            ("prompt", "consent"),
        ])?;
        open(url.as_str());
        let code = wait_for_code(&listener, &state)?;
        let form = [("grant_type", "authorization_code"), ("code", &code[..]), ("client_id", id), ("client_secret", password),
            ("redirect_uri", &here), ("code_verifier", &verifier)];
        let Answer::Token(new) = self.ask(token_url, &form)? else { bail!("Google did not accept the sign-in. Try again") };
        let access = text(&new, "access_token")?.to_string();
        self.save(&json!({
            "token": access, "refresh_token": text(&new, "refresh_token")?, "token_uri": token_url,
            "client_id": id, "client_secret": password, "scopes": [self.access.scope],
        }))?;
        Ok(access)
    }
}

fn open_browser(url: &str) {
    eprintln!("Sign in here, and choose the channel:\n{url}");
    let _ = Command::new("xdg-open").arg(url).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
}

/// Wait until the browser comes back from Google with a code for us.
fn wait_for_code(listener: &TcpListener, state: &str) -> Result<String> {
    loop {
        let (mut browser, _) = listener.accept()?;
        let Ok(url) = requested(&browser) else { continue };
        let value = |name: &str| url.query_pairs().find(|(n, _)| n == name).map(|(_, v)| v.into_owned());
        let ours = value("state").as_deref() == Some(state);
        let (status, message) = match (ours, value("code").is_some()) {
            (false, _) => ("404 Not Found", "Nothing here."),
            (true, true) => ("200 OK", "Signed in. You can close this page."),
            (true, false) => ("200 OK", "Not signed in. You can close this page."),
        };
        let _ = write!(browser, "HTTP/1.1 {status}\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{message}",
            message.len());
        if ours {
            let reason = value("error").unwrap_or_default();
            return value("code").with_context(|| format!("the sign-in was refused: {reason}"));
        }
    }
}

fn requested(browser: &TcpStream) -> Result<Url> {
    browser.set_read_timeout(Some(std::time::Duration::from_secs(5)))?;
    let mut lines = BufReader::new(browser).lines();
    let first = lines.next().context("nothing")??;
    // Read the rest, or closing the connection could discard our answer.
    while lines.next().is_some_and(|l| l.is_ok_and(|l| !l.is_empty())) {}
    let path = first.strip_prefix("GET ").and_then(|l| l.split(' ').next()).context("not a page")?;
    ensure!(path.starts_with('/'), "not a page");
    Ok(Url::parse(&format!("http://127.0.0.1{path}"))?)
}

pub fn default_folder() -> Result<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()).map(PathBuf::from)
        .or_else(|| Some(Path::new(&std::env::var_os("HOME")?).join(".config"))).context("no home folder")?;
    Ok(base.join("ace-upload"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pretend::{Reply, folder, serve};
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn signs_in_then_renews() {
        let google = serve(|n, request| match n {
            0 => {
                assert!(request.body.contains("grant_type=authorization_code") && request.body.contains("code=c0de"));
                Reply::json(200, json!({"access_token": "a1", "refresh_token": "r1", "expires_in": 3600}))
            }
            1 => {
                assert!(request.body.contains("grant_type=refresh_token") && request.body.contains("refresh_token=r1"));
                Reply::json(200, json!({"access_token": "a2", "expires_in": 3600}))
            }
            _ => Reply::json(400, json!({"error": "invalid_grant", "error_description": "revoked"})),
        });
        let (folder, client) = (folder("sign-in"), Client::new());
        let account = Account { client: &client, folder: folder.clone(), access: UPLOAD };
        assert!(account.renew().unwrap().is_none());
        fs::write(folder.join("client_secret.json"), json!({"installed": {"client_id": "id", "client_secret": "s",
            "auth_uri": "https://example.com/auth", "token_uri": google.url}}).to_string()).unwrap();
        let token = account.sign_in(|url| {
            let url = Url::parse(url).unwrap();
            let value = |name: &str| url.query_pairs().find(|(n, _)| n == name).unwrap().1.into_owned();
            assert_eq!((value("scope"), value("code_challenge_method")), (UPLOAD.scope.into(), "S256".into()));
            let (back, state) = (value("redirect_uri"), value("state"));
            std::thread::spawn(move || {
                // Other pages, and answers to somebody else's question, don't count.
                assert_eq!(reqwest::blocking::get(format!("{back}/favicon.ico")).unwrap().status(), 404);
                assert_eq!(reqwest::blocking::get(format!("{back}/?state=x&code=bad")).unwrap().status(), 404);
                assert_eq!(reqwest::blocking::get(format!("{back}/?state={state}&code=c0de")).unwrap().status(), 200);
            });
        }).unwrap();
        assert_eq!(token, "a1");
        assert_eq!(account.renew().unwrap().as_deref(), Some("a2"));
        let saved = account.read("token.json").unwrap().unwrap();
        assert_eq!((&saved["token"], &saved["refresh_token"]), (&json!("a2"), &json!("r1")));
        assert_eq!(fs::metadata(folder.join("token.json")).unwrap().permissions().mode() & 0o777, 0o600);
        let editor = Account { client: &client, folder: folder.clone(), access: EDIT };
        assert!(editor.renew().unwrap().is_none(), "a sign-in for uploads must not count for edits");
        assert!(account.renew().unwrap().is_none(), "a revoked sign-in needs a new one");
    }
}
