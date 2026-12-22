use anyhow::{Context, Result, anyhow};
use jsonwebtoken::{Algorithm, EncodingKey, Header, encode};
use serde::Serialize;
use std::path::{Path, PathBuf};

/// Stream app credentials loaded from environment variables or `.stream/creds.yaml`.
#[derive(Debug, Clone)]
pub struct StreamCredentials {
    pub api_key: String,
    pub api_secret: String,
    pub app_id: Option<String>,
}

impl StreamCredentials {
    /// Load credentials from `STREAM_API_KEY` / `STREAM_API_SECRET` env vars,
    /// falling back to walking up parent directories for `.stream/creds.yaml`.
    pub fn load() -> Result<Self> {
        if let (Ok(api_key), Ok(api_secret)) = (
            std::env::var("STREAM_API_KEY"),
            std::env::var("STREAM_API_SECRET"),
        ) && !api_key.is_empty()
            && !api_secret.is_empty()
        {
            return Ok(Self {
                api_key,
                api_secret,
                app_id: std::env::var("STREAM_APP_ID").ok(),
            });
        }

        let creds_path = find_stream_creds_file().ok_or_else(|| {
            anyhow!(
                "Stream credentials not found. Set STREAM_API_KEY/STREAM_API_SECRET or run `getstream init`."
            )
        })?;
        Self::from_creds_yaml(&creds_path)
    }

    pub fn from_creds_yaml(path: &Path) -> Result<Self> {
        let content = std::fs::read_to_string(path)
            .with_context(|| format!("read Stream credentials from {}", path.display()))?;
        let mut api_key = None;
        let mut api_secret = None;
        let mut app_id = None;

        for line in content.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            if let Some((k, v)) = trimmed.split_once(':') {
                let val = v.trim().trim_matches('"').trim_matches('\'').to_string();
                match k.trim() {
                    "key" | "api_key" => api_key = Some(val),
                    "secret" | "api_secret" => api_secret = Some(val),
                    "app_id" => app_id = Some(val),
                    _ => {}
                }
            }
        }

        Ok(Self {
            api_key: api_key.ok_or_else(|| anyhow!("missing `key` in {}", path.display()))?,
            api_secret: api_secret
                .ok_or_else(|| anyhow!("missing `secret` in {}", path.display()))?,
            app_id,
        })
    }

    /// Mint an HS256 Stream user JWT for `user_id`.
    pub fn mint_user_token(&self, user_id: &str) -> Result<String> {
        mint_user_token(user_id, &self.api_secret)
    }
}

#[derive(Serialize)]
struct UserTokenClaims<'a> {
    user_id: &'a str,
}

/// Create an HS256 JWT accepted by Stream Chat and Stream Video.
pub fn mint_user_token(user_id: &str, api_secret: &str) -> Result<String> {
    let header = Header::new(Algorithm::HS256);
    let claims = UserTokenClaims { user_id };
    let key = EncodingKey::from_secret(api_secret.as_bytes())
        .context("build HS256 encoding key")?;
    encode(&header, &claims, &key).context("encode Stream HS256 user JWT")
}

fn find_stream_creds_file() -> Option<PathBuf> {
    let mut dir = std::env::current_dir().ok()?;
    loop {
        let candidate = dir.join(".stream").join("creds.yaml");
        if candidate.is_file() {
            return Some(candidate);
        }
        if !dir.pop() {
            break;
        }
    }
    None
}
