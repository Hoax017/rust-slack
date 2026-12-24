//! "Sign in with Slack" for a desktop app: OAuth v2 with PKCE and a loopback
//! redirect. No client secret. Tokens are kept in the macOS Keychain.

use anyhow::{Context, Result, anyhow, bail};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Must match the redirect URL registered in the Slack app manifest.
pub const REDIRECT_PORT: u16 = 53682;
const AUTHORIZE_URL: &str = "https://slack.com/oauth/v2/authorize";
const SCOPES: &str = "channels:read,channels:history,groups:read,groups:history,im:read,\
im:history,mpim:read,mpim:history,users:read,chat:write,reactions:read,reactions:write";
const KEYCHAIN_SERVICE: &str = "Fast Slack";
const KEYCHAIN_ACCOUNT: &str = "slack-oauth";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Tokens {
    pub client_id: String,
    pub access_token: String,
    pub refresh_token: Option<String>,
    /// Unix seconds; `None` for tokens that do not expire.
    pub expires_at: Option<u64>,
}

impl Tokens {
    pub fn needs_refresh(&self) -> bool {
        self.expires_at.is_some_and(|t| t <= now() + 300)
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

pub fn load(client_id: &str) -> Option<Tokens> {
    let raw =
        security_framework::passwords::get_generic_password(KEYCHAIN_SERVICE, KEYCHAIN_ACCOUNT)
            .ok()?;
    serde_json::from_slice::<Tokens>(&raw)
        .ok()
        .filter(|t| t.client_id == client_id)
}

pub fn save(tokens: &Tokens) -> Result<()> {
    security_framework::passwords::set_generic_password(
        KEYCHAIN_SERVICE,
        KEYCHAIN_ACCOUNT,
        &serde_json::to_vec(tokens)?,
    )
    .context("Keychain write failed")
}

pub fn logout() -> Result<()> {
    security_framework::passwords::delete_generic_password(KEYCHAIN_SERVICE, KEYCHAIN_ACCOUNT)
        .context("Keychain delete failed")
}

fn base64url(bytes: &[u8]) -> String {
    const ABC: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |n, (i, b)| n | u32::from(*b) << (16 - 8 * i));
        for i in 0..=chunk.len() {
            out.push(ABC[(n >> (18 - 6 * i) & 63) as usize] as char);
        }
    }
    out
}

fn random() -> Result<String> {
    let mut buf = [0u8; 32];
    aws_lc_rs::rand::fill(&mut buf).map_err(|_| anyhow!("no randomness"))?;
    Ok(base64url(&buf))
}

pub fn challenge(verifier: &str) -> String {
    let digest = aws_lc_rs::digest::digest(&aws_lc_rs::digest::SHA256, verifier.as_bytes());
    base64url(digest.as_ref())
}

fn form(pairs: &[(&str, &str)]) -> String {
    url::form_urlencoded::Serializer::new(String::new())
        .extend_pairs(pairs)
        .finish()
}

/// Waits for the browser to come back with `?code=…&state=…`. Requests with a
/// wrong `state` are refused and ignored.
fn wait_for_code(listener: &TcpListener, state: &str, timeout: Duration) -> Result<String> {
    listener.set_nonblocking(true)?;
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        let Ok((mut stream, _)) = listener.accept() else {
            std::thread::sleep(Duration::from_millis(100));
            continue;
        };
        stream.set_nonblocking(false)?;
        stream.set_read_timeout(Some(Duration::from_secs(5)))?;
        let mut line = String::new();
        if BufReader::new(&stream).read_line(&mut line).is_err() {
            continue;
        }
        let path = line.split(' ').nth(1).unwrap_or("");
        let url = url::Url::parse(&format!("http://localhost{path}"));
        let param = |name: &str| {
            url.as_ref()
                .ok()?
                .query_pairs()
                .find(|(k, _)| k == name)
                .map(|(_, v)| v.into_owned())
        };
        let ours = path.starts_with("/callback") && param("state").as_deref() == Some(state);
        let (status, message) = match (ours, param("code")) {
            (true, Some(_)) => ("200 OK", "Connecté. Retourne dans l'application."),
            (true, None) => ("200 OK", "Connexion refusée."),
            _ => ("400 Bad Request", "Requête ignorée."),
        };
        let _ = write!(
            stream,
            "HTTP/1.1 {status}\r\ncontent-type: text/html; charset=utf-8\r\n\
             content-length: {}\r\nconnection: close\r\n\r\n{message}",
            message.len()
        );
        if ours {
            return param("code").ok_or_else(|| {
                anyhow!(
                    "sign-in refused: {}",
                    param("error").unwrap_or_else(|| "unknown".into())
                )
            });
        }
    }
    bail!("sign-in timed out")
}

async fn token_request(
    http: &reqwest::Client,
    base_url: &str,
    pairs: &[(&str, &str)],
) -> Result<Value> {
    let body: Value = http
        .post(format!("{base_url}/oauth.v2.access"))
        .header("content-type", "application/x-www-form-urlencoded")
        .body(form(pairs))
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    if body["ok"].as_bool() != Some(true) {
        bail!(
            "oauth.v2.access: {}",
            body["error"].as_str().unwrap_or("unknown error")
        );
    }
    Ok(body)
}

fn tokens_from(client_id: &str, v: &Value) -> Result<Tokens> {
    // The first exchange nests the user token; a refresh may return it flat.
    let t = if v["authed_user"]["access_token"].is_string() {
        &v["authed_user"]
    } else {
        v
    };
    Ok(Tokens {
        client_id: client_id.to_string(),
        access_token: t["access_token"]
            .as_str()
            .context("no access token in response")?
            .to_string(),
        refresh_token: t["refresh_token"].as_str().map(str::to_string),
        expires_at: t["expires_in"].as_u64().map(|s| now() + s),
    })
}

/// Opens the browser through `open` and returns the user's tokens.
pub async fn login(
    http: &reqwest::Client,
    base_url: &str,
    client_id: &str,
    listener: TcpListener,
    open: impl FnOnce(&str),
) -> Result<Tokens> {
    let verifier = random()?;
    let state = random()?;
    let redirect = format!("http://localhost:{}/callback", listener.local_addr()?.port());
    let query = form(&[
        ("client_id", client_id),
        ("user_scope", SCOPES),
        ("redirect_uri", &redirect),
        ("state", &state),
        ("code_challenge", &challenge(&verifier)),
        ("code_challenge_method", "S256"),
    ]);
    open(&format!("{AUTHORIZE_URL}?{query}"));
    let code = tokio::task::spawn_blocking(move || {
        wait_for_code(&listener, &state, Duration::from_secs(300))
    })
    .await??;
    let body = token_request(
        http,
        base_url,
        &[
            ("client_id", client_id),
            ("code", &code),
            ("code_verifier", &verifier),
            ("redirect_uri", &redirect),
        ],
    )
    .await?;
    tokens_from(client_id, &body)
}

pub async fn refresh(http: &reqwest::Client, base_url: &str, old: &Tokens) -> Result<Tokens> {
    let refresh_token = old.refresh_token.as_deref().context("no refresh token")?;
    let body = token_request(
        http,
        base_url,
        &[
            ("client_id", &old.client_id),
            ("grant_type", "refresh_token"),
            ("refresh_token", refresh_token),
        ],
    )
    .await?;
    tokens_from(&old.client_id, &body)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    fn get(port: u16, path: &str) -> String {
        let mut s = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(s, "GET {path} HTTP/1.1\r\n\r\n").unwrap();
        let mut out = String::new();
        let _ = s.read_to_string(&mut out);
        out
    }

    /// One-shot fake token endpoint; returns its base URL and the body it got.
    fn token_server(reply: &'static str) -> (String, std::thread::JoinHandle<String>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", l.local_addr().unwrap());
        let handle = std::thread::spawn(move || {
            let (s, _) = l.accept().unwrap();
            let mut r = BufReader::new(s);
            let mut len = 0;
            loop {
                let mut h = String::new();
                r.read_line(&mut h).unwrap();
                if let Some(v) = h.to_lowercase().strip_prefix("content-length:") {
                    len = v.trim().parse().unwrap();
                }
                if h == "\r\n" {
                    break;
                }
            }
            let mut body = vec![0; len];
            r.read_exact(&mut body).unwrap();
            write!(
                r.get_mut(),
                "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{reply}",
                reply.len()
            )
            .unwrap();
            String::from_utf8(body).unwrap()
        });
        (base, handle)
    }

    #[test]
    fn pkce_challenge_matches_rfc_7636() {
        assert_eq!(
            challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }

    #[tokio::test]
    async fn login_ignores_wrong_state_then_exchanges_the_code() {
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
        let (base, body) = token_server(
            r#"{"ok":true,"authed_user":{"access_token":"xoxp-test","refresh_token":"r1","expires_in":43200}}"#,
        );
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let tokens = login(&reqwest::Client::new(), &base, "CID", listener, |url| {
            let url = url::Url::parse(url).unwrap();
            let state = url
                .query_pairs()
                .find(|(k, _)| k == "state")
                .unwrap()
                .1
                .into_owned();
            std::thread::spawn(move || {
                assert!(get(port, "/callback?code=evil&state=bad").contains("400"));
                get(port, &format!("/callback?code=good&state={state}"));
            });
        })
        .await
        .unwrap();
        assert_eq!(tokens.access_token, "xoxp-test");
        assert!(!tokens.needs_refresh());
        let sent = body.join().unwrap();
        assert!(sent.contains("code=good") && sent.contains("code_verifier="));
        assert!(!sent.contains("client_secret"));
    }

    #[test]
    fn refusal_is_an_error() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let t = std::thread::spawn(move || get(port, "/callback?error=access_denied&state=s"));
        let err = wait_for_code(&listener, "s", Duration::from_secs(5)).unwrap_err();
        assert!(err.to_string().contains("access_denied"));
        t.join().unwrap();
    }

    #[tokio::test]
    async fn refresh_reads_a_flat_response() {
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
        let (base, body) =
            token_server(r#"{"ok":true,"access_token":"new","refresh_token":"r2","expires_in":10}"#);
        let old = Tokens {
            client_id: "CID".into(),
            access_token: "old".into(),
            refresh_token: Some("r1".into()),
            expires_at: Some(0),
        };
        assert!(old.needs_refresh());
        let new = refresh(&reqwest::Client::new(), &base, &old).await.unwrap();
        assert_eq!(new.access_token, "new");
        assert!(body.join().unwrap().contains("grant_type=refresh_token"));
    }
}
