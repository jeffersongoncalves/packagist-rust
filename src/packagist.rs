//! Packagist API client, stored credentials and repository URL helpers.

use serde_json::{Map, Value, json};
use std::path::PathBuf;
use std::time::Duration;

const BASE_URL: &str = "https://packagist.org";

/// A failed Packagist request, with the message shown to the user.
#[derive(Debug)]
pub enum ApiError {
    NotAuthenticated,
    Failed(String),
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotAuthenticated => f.write_str("Not authenticated. Run 'packagist auth' first."),
            Self::Failed(message) => f.write_str(message),
        }
    }
}

impl ApiError {
    /// Message from a 4xx JSON body: `message` ?? `error` ?? a default, plus `details`.
    pub fn from_response(status: u16, body: &Value) -> Self {
        let field = |key| body.get(key).filter(|v: &&Value| !v.is_null());
        let mut message = field("message")
            .or_else(|| field("error"))
            .map(stringify)
            .unwrap_or_else(|| {
                if status == 404 {
                    "Package not found.".into()
                } else {
                    "Packagist API request failed.".into()
                }
            });
        if let Some(details) = field("details") {
            message.push(' ');
            message.push_str(&stringify(details));
        }
        Self::Failed(message)
    }
}

/// Flatten an API payload value (string or array) into a readable message.
fn stringify(value: &Value) -> String {
    match value {
        Value::Array(_) | Value::Object(_) => value.to_string(),
        _ => text(value),
    }
}

/// A scalar the way PHP's `(string)` cast prints it.
pub fn text(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Bool(true) => "1".into(),
        Value::Bool(false) | Value::Null => String::new(),
        Value::Number(n) => match n.as_f64() {
            Some(f) if n.is_f64() && f.fract() == 0.0 && f.abs() < 1e15 => (f as i64).to_string(),
            _ => n.to_string(),
        },
        Value::Array(_) | Value::Object(_) => "Array".into(),
    }
}

pub struct Credentials {
    pub username: String,
    pub api_token: String,
}

/// Credentials file: `$XDG_CONFIG_HOME/packagist.json`, else `~/.config/packagist.json`
/// (same file the PHP version reads and writes).
pub fn config_path() -> PathBuf {
    let env = |key| std::env::var(key).ok().filter(|v: &String| !v.is_empty());
    let trim = |s: String| s.trim_end_matches(['/', '\\']).to_string();
    let dir = match env("XDG_CONFIG_HOME") {
        Some(xdg) => PathBuf::from(trim(xdg)),
        None => {
            let home = env("HOME")
                .or_else(|| env("USERPROFILE"))
                .or_else(|| Some(format!("{}{}", env("HOMEDRIVE")?, env("HOMEPATH")?)))
                .map(trim)
                .unwrap_or_else(|| {
                    std::env::current_dir()
                        .map(|d| d.display().to_string())
                        .unwrap_or_else(|_| ".".into())
                });
            PathBuf::from(home).join(".config")
        }
    };
    dir.join("packagist.json")
}

pub fn load_credentials() -> Option<Credentials> {
    let data: Value = serde_json::from_str(&std::fs::read_to_string(config_path()).ok()?).ok()?;
    let get = |key| data.get(key).map(text).unwrap_or_default();
    let credentials = Credentials {
        username: get("username"),
        api_token: get("apiToken"),
    };
    (!credentials.username.is_empty() && !credentials.api_token.is_empty()).then_some(credentials)
}

pub fn save_credentials(credentials: &Credentials) -> std::io::Result<()> {
    let path = config_path();
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700));
        }
    }
    // Same layout as PHP's JSON_PRETTY_PRINT + PHP_EOL.
    let eol = if cfg!(windows) { "\r\n" } else { "\n" };
    let data = format!(
        "{{\n    \"username\": {},\n    \"apiToken\": {}\n}}{eol}",
        json!(credentials.username),
        json!(credentials.api_token)
    );
    std::fs::write(&path, data)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

pub fn forget_credentials() {
    let _ = std::fs::remove_file(config_path());
}

fn is_url(input: &str) -> bool {
    let lower = input.to_ascii_lowercase();
    ["http://", "https://", "git@"]
        .iter()
        .any(|p| lower.starts_with(p))
}

/// `owner/repo` made of `[A-Za-z0-9_.-]` on both sides.
fn is_shorthand(input: &str) -> bool {
    let ok = |s: &str| {
        !s.is_empty()
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'))
    };
    input.split_once('/').is_some_and(|(a, b)| ok(a) && ok(b))
}

/// Normalize a full URL, SSH URL or `owner/repo` shorthand (assumed GitHub).
pub fn normalize_url(input: &str) -> String {
    let input = input.trim();
    if is_url(input) {
        input.trim_end_matches('/').to_string()
    } else if is_shorthand(input) {
        format!("https://github.com/{input}")
    } else {
        input.to_string()
    }
}

/// True when the input looks like a Packagist package name (vendor/name), not a URL.
pub fn is_package_name(input: &str) -> bool {
    let input = input.trim();
    !is_url(input) && is_shorthand(input)
}

pub struct Client {
    base: String,
    agent: ureq::Agent,
}

impl Client {
    pub fn new() -> Self {
        let config = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(30)))
            .http_status_as_error(false)
            .build();
        Self {
            // ponytail: env override exists for the integration tests' mock server.
            base: std::env::var("PACKAGIST_API_URL").unwrap_or_else(|_| BASE_URL.into()),
            agent: config.into(),
        }
    }

    /// POST /api/create-package: register a new package from its repository URL.
    pub fn create_package(&self, repository_url: &str) -> Result<Value, ApiError> {
        self.authenticated_post("/api/create-package", repository_url)
    }

    /// POST /api/update-package: force Packagist to re-crawl a package.
    pub fn update_package(&self, repository_url: &str) -> Result<Value, ApiError> {
        self.authenticated_post("/api/update-package", repository_url)
    }

    /// Package names published by a vendor.
    pub fn list_by_vendor(&self, vendor: &str) -> Result<Vec<String>, ApiError> {
        let data = self.get("/packages/list.json", &[("vendor", vendor)])?;
        Ok(match data.get("packageNames") {
            Some(Value::Array(names)) => names.iter().map(text).collect(),
            _ => vec![],
        })
    }

    /// Package metadata (`package` key of /packages/{name}.json), or an empty object.
    pub fn get_package(&self, name: &str) -> Result<Value, ApiError> {
        let mut data = self.get(&format!("/packages/{name}.json"), &[])?;
        Ok(match data.get_mut("package").map(Value::take) {
            Some(Value::Object(p)) => Value::Object(p),
            _ => Value::Object(Map::new()),
        })
    }

    fn authenticated_post(&self, path: &str, repository_url: &str) -> Result<Value, ApiError> {
        let credentials = load_credentials().ok_or(ApiError::NotAuthenticated)?;
        let body = json!({"repository": {"url": repository_url}}).to_string();
        // Bearer header (Packagist's recommended auth) keeps the token out of URLs and logs.
        let response = self
            .agent
            .post(format!("{}{path}", self.base))
            .header("Content-Type", "application/json")
            .header(
                "Authorization",
                format!("Bearer {}:{}", credentials.username, credentials.api_token),
            )
            .send(body);
        Self::parse(response)
    }

    fn get(&self, path: &str, query: &[(&str, &str)]) -> Result<Value, ApiError> {
        let response = self
            .agent
            .get(format!("{}{path}", self.base))
            .header("Accept", "application/json")
            .query_pairs(query.iter().copied())
            .call();
        Self::parse(response)
    }

    fn parse(
        response: Result<ureq::http::Response<ureq::Body>, ureq::Error>,
    ) -> Result<Value, ApiError> {
        let mut response =
            response.map_err(|e| ApiError::Failed(format!("Packagist request failed: {e}")))?;
        let status = response.status().as_u16();
        let body = response.body_mut().read_to_string().unwrap_or_default();
        let body: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
        match status {
            400..=499 => Err(ApiError::from_response(status, &body)),
            500.. => Err(ApiError::Failed(format!(
                "Packagist request failed: server error {status}."
            ))),
            _ => Ok(match body {
                Value::Object(map) => Value::Object(map),
                _ => Value::Object(Map::new()),
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uses_a_string_message_verbatim() {
        let e = ApiError::from_response(400, &json!({"message": "Bad repo URL."}));
        assert_eq!(e.to_string(), "Bad repo URL.");
    }

    #[test]
    fn serializes_array_messages_and_errors() {
        let body = json!({"status": "error", "message": {"repository": ["The url is invalid."]}});
        assert_eq!(
            ApiError::from_response(406, &body).to_string(),
            r#"{"repository":["The url is invalid."]}"#
        );
        let e = ApiError::from_response(422, &json!({"error": ["a", "b"]}));
        assert_eq!(e.to_string(), r#"["a","b"]"#);
    }

    #[test]
    fn appends_details() {
        let body = json!({"message": "Failed.", "details": {"field": "url"}});
        assert_eq!(
            ApiError::from_response(400, &body).to_string(),
            r#"Failed. {"field":"url"}"#
        );
    }

    #[test]
    fn falls_back_to_a_default_message() {
        assert_eq!(
            ApiError::from_response(404, &json!({})).to_string(),
            "Package not found."
        );
        assert_eq!(
            ApiError::from_response(500, &json!([])).to_string(),
            "Packagist API request failed."
        );
    }

    #[test]
    fn normalizes_repository_urls() {
        let cases = [
            (
                "https://github.com/owner/repo",
                "https://github.com/owner/repo",
            ),
            (
                "https://github.com/owner/repo/",
                "https://github.com/owner/repo",
            ),
            (
                "git@github.com:owner/repo.git",
                "git@github.com:owner/repo.git",
            ),
            (
                "jeffersongoncalves/packagist-cli",
                "https://github.com/jeffersongoncalves/packagist-cli",
            ),
            ("  owner/repo  ", "https://github.com/owner/repo"),
            ("not a repo", "not a repo"),
        ];
        for (input, expected) in cases {
            assert_eq!(normalize_url(input), expected, "{input}");
        }
    }

    #[test]
    fn detects_package_names() {
        assert!(is_package_name("jeffersongoncalves/packagist-cli"));
        assert!(!is_package_name("https://github.com/owner/repo"));
        assert!(!is_package_name("git@github.com:owner/repo.git"));
        assert!(!is_package_name("a/b/c"));
        assert!(!is_package_name("vendor"));
    }

    #[test]
    fn casts_scalars_like_php() {
        assert_eq!(text(&json!(92)), "92");
        assert_eq!(text(&json!(true)), "1");
        assert_eq!(text(&json!(null)), "");
    }
}
