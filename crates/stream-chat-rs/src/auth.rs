use anyhow::{Context, Result, anyhow};
use jsonwebtoken::{Algorithm, EncodingKey, Header, encode};
use serde::Serialize;
use std::fmt;
use std::path::{Path, PathBuf};

/// Stream app credentials loaded from environment variables or `.stream/creds.yaml`.
#[derive(Clone)]
pub struct StreamCredentials {
    pub api_key: String,
    pub api_secret: String,
    pub app_id: Option<String>,
}

impl fmt::Debug for StreamCredentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StreamCredentials")
            .field("api_key", &self.api_key)
            .field("api_secret", &"[REDACTED]")
            .field("app_id", &self.app_id)
            .finish()
    }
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
        Self::parse_creds_yaml(&content)
            .with_context(|| format!("parse Stream credentials from {}", path.display()))
    }

    /// Parse Stream credentials from `.stream/creds.yaml` YAML text.
    pub fn parse_creds_yaml(content: &str) -> Result<Self> {
        let mut api_key = None;
        let mut api_secret = None;
        let mut app_id = None;

        for line in content.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            if let Some((k, v)) = trimmed.split_once(':') {
                let val = v.trim().trim_matches('"').trim_matches('\'');
                if val.is_empty() {
                    continue;
                }
                match k.trim() {
                    "key" | "api_key" => api_key = Some(val.to_string()),
                    "secret" | "api_secret" => api_secret = Some(val.to_string()),
                    "app_id" => app_id = Some(val.to_string()),
                    _ => {}
                }
            }
        }

        Ok(Self {
            api_key: api_key.ok_or_else(|| anyhow!("missing `key` in creds.yaml"))?,
            api_secret: api_secret.ok_or_else(|| anyhow!("missing `secret` in creds.yaml"))?,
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

#[cfg(test)]
mod tests {
    use super::*;
    use jsonwebtoken::{DecodingKey, Validation, decode};
    use serde::Deserialize;

    #[derive(Debug, Deserialize)]
    struct DecodedClaims {
        user_id: String,
    }

    #[test]
    fn mint_user_token_valid_hs256_jwt() {
        let secret = "super-secret-test-key";
        let token = mint_user_token("alice", secret).expect("mint JWT");
        assert_eq!(token.split('.').count(), 3);

        let mut validation = Validation::new(Algorithm::HS256);
        validation.required_spec_claims.clear();
        validation.validate_exp = false;

        let decoded = decode::<DecodedClaims>(
            &token,
            &DecodingKey::from_secret(secret.as_bytes()).expect("build decoding key"),
            &validation,
        )
        .expect("verify HS256 JWT");
        assert_eq!(decoded.header.alg, Algorithm::HS256);
        assert_eq!(decoded.claims.user_id, "alice");

        let wrong_secret = decode::<DecodedClaims>(
            &token,
            &DecodingKey::from_secret(b"wrong-secret").expect("build wrong decoding key"),
            &validation,
        );
        assert!(wrong_secret.is_err());
    }

    #[test]
    fn parse_creds_yaml_formats_and_errors() {
        let yaml = r#"
# Stream CLI credentials
app_id: "1740614"
key: 'my_api_key'
secret: "my_api_secret"
ignored_field: whatever
"#;
        let creds = StreamCredentials::parse_creds_yaml(yaml).expect("parse standard creds.yaml");
        assert_eq!(creds.api_key, "my_api_key");
        assert_eq!(creds.api_secret, "my_api_secret");
        assert_eq!(creds.app_id.as_deref(), Some("1740614"));

        // Redacted Debug never leaks api_secret
        let dbg = format!("{creds:?}");
        assert!(dbg.contains("[REDACTED]"));
        assert!(!dbg.contains("my_api_secret"));

        // Supports api_key / api_secret aliases
        let alias_yaml = "api_key: k2\napi_secret: s2\n";
        let alias = StreamCredentials::parse_creds_yaml(alias_yaml).expect("parse alias yaml");
        assert_eq!(alias.api_key, "k2");
        assert_eq!(alias.api_secret, "s2");
        assert_eq!(alias.app_id, None);

        // Missing or blank key/secret errors cleanly
        assert!(StreamCredentials::parse_creds_yaml("key: only_key\n").is_err());
        assert!(StreamCredentials::parse_creds_yaml("key: \"\"\nsecret: s\n").is_err());
    }

    #[test]
    fn from_creds_yaml_reads_file() {
        let path = std::env::temp_dir().join(format!(
            "stream_chat_rs_creds_test_{}.yaml",
            std::process::id()
        ));
        std::fs::write(&path, "key: file_key\nsecret: file_secret\napp_id: 1740614\n")
            .expect("write temp creds");
        let creds = StreamCredentials::from_creds_yaml(&path).expect("load creds file");
        let _ = std::fs::remove_file(&path);

        assert_eq!(creds.api_key, "file_key");
        assert_eq!(creds.api_secret, "file_secret");
        assert_eq!(creds.app_id.as_deref(), Some("1740614"));
    }
}
