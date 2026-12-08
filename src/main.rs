mod out;
mod packagist;

use clap::{Parser, Subcommand};
use out::Out;
use packagist::{ApiError, Client, Credentials, text};
use serde_json::Value;
use std::io::{BufRead, IsTerminal, Write};
use std::process::ExitCode;

const REPO_OWNER: &str = "jeffersongoncalves";
const REPO_NAME: &str = "packagist-rust";

/// Publish and manage Composer packages on Packagist.
#[derive(Parser)]
#[command(name = "packagist", version)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Authenticate with Packagist and store the API token locally
    Auth {
        /// Your Packagist username
        #[arg(long)]
        username: Option<String>,
        /// Your Packagist API token
        #[arg(long)]
        token: Option<String>,
        /// Show the currently stored credentials
        #[arg(long)]
        show: bool,
        /// Remove the stored credentials
        #[arg(long)]
        forget: bool,
    },
    /// Show details about a package published on Packagist
    Info {
        /// Package name (vendor/name)
        package: String,
    },
    /// List packages published on Packagist by a vendor
    List {
        /// Vendor to list (defaults to the authenticated username)
        vendor: Option<String>,
        /// Vendor to list (alternative to the argument)
        #[arg(long = "vendor", id = "vendor_option", value_name = "VENDOR")]
        vendor_option: Option<String>,
    },
    /// Update the packagist CLI to the latest version
    SelfUpdate {
        /// Only check for updates without installing
        #[arg(long)]
        check: bool,
    },
    /// List every version published for a package on Packagist
    Show {
        /// Package name (vendor/name)
        package: String,
        /// Limit the number of versions shown (0 = all)
        #[arg(long, default_value = "0")]
        limit: String,
    },
    /// Register a new package on Packagist from its repository URL
    Submit {
        /// Repository URL or owner/repo shorthand (assumed GitHub)
        repository: String,
    },
    /// Force Packagist to re-crawl an existing package
    Update {
        /// Package name (vendor/name) or repository URL
        package: String,
    },
}

fn main() -> ExitCode {
    let cli = match Cli::try_parse() {
        Ok(cli) => cli,
        Err(e) => {
            let _ = e.print();
            // Like Symfony Console: usage errors exit 1, help/version exit 0.
            return ExitCode::from(u8::from(e.use_stderr()));
        }
    };
    let out = Out::new();
    let ok = match cli.command {
        // `list` is the default command, as in the PHP version.
        None => list(&out, None),
        Some(Command::Auth {
            username,
            token,
            show,
            forget,
        }) => auth(&out, username, token, show, forget),
        Some(Command::Info { package }) => info(&out, &package),
        Some(Command::List {
            vendor,
            vendor_option,
        }) => list(&out, non_empty(vendor_option).or(non_empty(vendor))),
        Some(Command::SelfUpdate { check }) => self_update(&out, check),
        Some(Command::Show { package, limit }) => show(&out, &package, php_int(&limit)),
        Some(Command::Submit { repository }) => submit(&out, &repository),
        Some(Command::Update { package }) => update(&out, &package),
    };
    if ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// PHP's `?:`: an empty string counts as missing.
fn non_empty(s: Option<String>) -> Option<String> {
    s.filter(|s| !s.is_empty())
}

/// PHP's `(int)` cast: leading integer, or 0.
fn php_int(s: &str) -> i64 {
    let s = s.trim_start();
    let end = s
        .char_indices()
        .find(|&(i, c)| !(c.is_ascii_digit() || (i == 0 && (c == '-' || c == '+'))))
        .map_or(s.len(), |(i, _)| i);
    s[..end].parse().unwrap_or(0)
}

/// `$value['key'] ?? null`: missing and null are the same thing.
fn get<'a>(value: &'a Value, key: &str) -> Option<&'a Value> {
    value.get(key).filter(|v| !v.is_null())
}

/// `(string) ($value['key'] ?? '-')`.
fn field(value: &Value, key: &str) -> String {
    get(value, key).map_or("-".into(), text)
}

fn is_empty(value: &Value) -> bool {
    value.as_object().is_none_or(|o| o.is_empty())
}

/// Mask all but the last four characters of a token.
fn mask(token: &str) -> String {
    let len = token.chars().count();
    if len <= 4 {
        return "*".repeat(len);
    }
    let tail: String = token.chars().skip(len - 4).collect();
    format!("{}{tail}", "*".repeat(len - 4))
}

/// Ask until a non-empty answer is given; None when stdin is closed.
fn prompt(label: &str, hint: Option<&str>, hidden: bool) -> Option<String> {
    loop {
        if let Some(hint) = hint {
            println!("  {hint}");
        }
        let answer = if hidden && std::io::stdin().is_terminal() {
            rpassword::prompt_password(format!("  {label}: ")).ok()?
        } else {
            print!("  {label}: ");
            let _ = std::io::stdout().flush();
            let mut line = String::new();
            if std::io::stdin().lock().read_line(&mut line).ok()? == 0 {
                return None;
            }
            line
        };
        let answer = answer.trim().to_string();
        if !answer.is_empty() {
            return Some(answer);
        }
        println!("  Required.");
    }
}

fn auth(
    out: &Out,
    username: Option<String>,
    token: Option<String>,
    show: bool,
    forget: bool,
) -> bool {
    let path = packagist::config_path().display().to_string();
    if forget {
        packagist::forget_credentials();
        out.info("Stored Packagist credentials removed.");
        return true;
    }
    if show {
        let Some(credentials) = packagist::load_credentials() else {
            out.warn(
                "No Packagist credentials stored. Run <comment>packagist auth</comment> to add them.",
            );
            return false;
        };
        out.two_column("Config file", &path);
        out.two_column("Username", &credentials.username);
        out.two_column("API token", &mask(&credentials.api_token));
        return true;
    }

    let Some(username) = non_empty(username).or_else(|| prompt("Packagist username", None, false))
    else {
        out.error("A Packagist username is required.");
        return false;
    };
    let Some(api_token) = non_empty(token).or_else(|| {
        prompt(
            "Packagist API token",
            Some("Find it at https://packagist.org/profile/"),
            true,
        )
    }) else {
        out.error("A Packagist API token is required.");
        return false;
    };
    if let Err(e) = packagist::save_credentials(&Credentials {
        username,
        api_token,
    }) {
        out.error(&format!("Could not write {path}: {e}"));
        return false;
    }
    out.info(&format!(
        "Packagist credentials saved to <comment>{path}</comment>."
    ));
    true
}

/// Fetch a package, printing the error/not-found message on failure.
fn fetch(out: &Out, name: &str) -> Option<Value> {
    match Client::new().get_package(name) {
        Err(e) => {
            out.error(&e.to_string());
            None
        }
        Ok(p) if is_empty(&p) => {
            out.warn(&format!("Package <comment>{name}</comment> not found."));
            None
        }
        Ok(p) => Some(p),
    }
}

fn info(out: &Out, name: &str) -> bool {
    let Some(package) = fetch(out, name) else {
        return false;
    };
    out.two_column("Name", &get(&package, "name").map_or(name.into(), text));
    out.two_column("Description", &field(&package, "description"));
    out.two_column("Repository", &field(&package, "repository"));
    let count = |v: Option<&Value>| v.filter(|v| !v.is_null()).map_or("0".into(), text);
    out.two_column(
        "Downloads",
        &count(get(&package, "downloads").and_then(|d| d.get("total"))),
    );
    out.two_column("Stars", &count(package.get("github_stars")));
    out.two_column("Dependents", &count(package.get("dependents")));
    let latest = match get(&package, "versions") {
        Some(Value::Object(v)) => v.keys().next().cloned(),
        Some(Value::Array(v)) if !v.is_empty() => Some("0".into()),
        _ => None,
    };
    if let Some(latest) = latest {
        out.two_column("Latest version", &latest);
    }
    true
}

fn list(out: &Out, vendor: Option<String>) -> bool {
    let Some(vendor) = vendor.or_else(|| packagist::load_credentials().map(|c| c.username)) else {
        out.error("No vendor given and no authenticated user. Pass a vendor: <comment>packagist list <vendor></comment>.");
        return false;
    };
    let mut packages = match Client::new().list_by_vendor(&vendor) {
        Ok(p) => p,
        Err(e) => {
            out.error(&e.to_string());
            return false;
        }
    };
    if packages.is_empty() {
        out.warn(&format!(
            "No packages found for vendor <comment>{vendor}</comment>."
        ));
        return true;
    }
    packages.sort();
    let rows: Vec<Vec<String>> = packages.iter().map(|p| vec![p.clone()]).collect();
    out.table(&["Package"], &rows);
    out.info(&format!(
        "{} package(s) for <comment>{vendor}</comment>.",
        packages.len()
    ));
    true
}

/// `date('Y-m-d', strtotime($time))`, `-` when empty.
fn format_time(time: &str) -> String {
    if time.is_empty() {
        return "-".into();
    }
    // ponytail: Packagist times are ISO 8601 in UTC, so the date is the first 10 chars.
    let date = time.get(..10).unwrap_or(time);
    let b = date.as_bytes();
    if b.len() == 10
        && b[4] == b'-'
        && b[7] == b'-'
        && date
            .bytes()
            .enumerate()
            .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit())
    {
        date.into()
    } else {
        time.into()
    }
}

fn format_license(license: Option<&Value>) -> String {
    match license {
        None | Some(Value::Null) => "-".into(),
        Some(Value::Array(a)) if a.is_empty() => "-".into(),
        Some(Value::Array(a)) => a.iter().map(text).collect::<Vec<_>>().join(", "),
        Some(Value::Object(o)) if o.is_empty() => "-".into(),
        Some(Value::Object(o)) => o.values().map(text).collect::<Vec<_>>().join(", "),
        Some(v) => text(v),
    }
}

fn show(out: &Out, name: &str, limit: i64) -> bool {
    let Some(package) = fetch(out, name) else {
        return false;
    };
    out.two_column("Name", &get(&package, "name").map_or(name.into(), text));
    out.two_column("Description", &field(&package, "description"));
    out.two_column("Repository", &field(&package, "repository"));

    let versions: Vec<(String, &Value)> = match get(&package, "versions") {
        Some(Value::Object(v)) => v.iter().map(|(k, v)| (k.clone(), v)).collect(),
        Some(Value::Array(v)) => v
            .iter()
            .enumerate()
            .map(|(i, v)| (i.to_string(), v))
            .collect(),
        _ => vec![],
    };
    if versions.is_empty() {
        out.warn(&format!(
            "No versions published for <comment>{name}</comment>."
        ));
        return true;
    }

    let take = if limit > 0 {
        limit as usize
    } else {
        usize::MAX
    };
    let rows: Vec<Vec<String>> = versions
        .iter()
        .take(take)
        .map(|(key, version)| {
            let version = if version.is_object() {
                *version
            } else {
                &Value::Null
            };
            vec![
                get(version, "version").map_or(key.clone(), text),
                format_time(&get(version, "time").map(text).unwrap_or_default()),
                get(version, "require")
                    .and_then(|r| get(r, "php"))
                    .map_or("-".into(), text),
                format_license(version.get("license")),
            ]
        })
        .collect();
    out.table(&["Version", "Released", "PHP", "License"], &rows);

    let (shown, total) = (rows.len(), versions.len());
    let suffix = if shown < total {
        format!(" (of {total})")
    } else {
        String::new()
    };
    out.info(&format!(
        "{shown} version(s){suffix} for <comment>{name}</comment>."
    ));
    true
}

/// Print the outcome of a create/update request.
fn report(out: &Out, result: Result<Value, ApiError>, done: &str) -> bool {
    match result {
        Ok(response) => {
            let status = get(&response, "status").map_or("success".into(), text);
            out.info(&format!("{done} (<comment>{status}</comment>)."));
            true
        }
        Err(e) => {
            out.error(&e.to_string());
            false
        }
    }
}

fn submit(out: &Out, repository: &str) -> bool {
    let url = packagist::normalize_url(repository);
    out.info(&format!(
        "Submitting <comment>{url}</comment> to Packagist..."
    ));
    report(out, Client::new().create_package(&url), "Package submitted")
}

fn update(out: &Out, input: &str) -> bool {
    let client = Client::new();
    let mut url = packagist::normalize_url(input);
    if packagist::is_package_name(input) {
        // Use the repository Packagist knows; fall back to assuming GitHub.
        if let Ok(package) = client.get_package(input) {
            if let Some(Value::String(repo)) = package.get("repository") {
                if !repo.is_empty() {
                    url = repo.clone();
                }
            }
        }
    }
    out.info(&format!(
        "Requesting update for <comment>{url}</comment>..."
    ));
    report(out, client.update_package(&url), "Update requested")
}

fn self_update(out: &Out, check: bool) -> bool {
    let current = env!("CARGO_PKG_VERSION");
    out.info(&format!("Current version: <comment>{current}</comment>"));

    let releases = match self_update::backends::github::Update::configure()
        .repo_owner(REPO_OWNER)
        .repo_name(REPO_NAME)
        .bin_name("packagist")
        .current_version(current)
        .build()
        .and_then(|u| u.get_latest_release())
    {
        Ok(r) => r,
        Err(e) => {
            out.error(&format!("Failed to fetch latest release from GitHub: {e}"));
            return false;
        }
    };
    let Some(release) = releases.latest() else {
        out.error("Invalid release data from GitHub.");
        return false;
    };
    let latest = release.version().trim_start_matches('v').to_string();

    if !self_update::version::bump_is_greater(current, &latest).unwrap_or(false) {
        out.info("You are already using the latest version.");
        return true;
    }
    out.info(&format!(
        "A new version is available: <comment>{latest}</comment>"
    ));
    if check {
        return true;
    }

    let target = self_update::get_target();
    let ext = if cfg!(windows) { "zip" } else { "tar.gz" };
    let asset_name = format!("{REPO_NAME}-{latest}-{target}.{ext}");
    let Some(asset) = release.assets().iter().find(|a| a.name() == asset_name) else {
        out.error(&format!(
            "Release asset {asset_name} not found in the latest release."
        ));
        return false;
    };

    let result = (|| -> Result<(), String> {
        let tmp = std::env::temp_dir().join(format!("packagist_{}", std::process::id()));
        std::fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
        let archive = tmp.join(&asset_name);
        out.task("Downloading update", || {
            let mut file = std::fs::File::create(&archive).map_err(|e| e.to_string())?;
            self_update::Download::from_url(asset.download_url())
                .request_header("Accept", "application/octet-stream")
                .download_to(&mut file)
                .map_err(|e| format!("Failed to download the update: {e}"))
        })?;
        let bin = format!("packagist{}", std::env::consts::EXE_SUFFIX);
        let replaced = out.task("Replacing binary", || {
            self_update::Extract::from_source(&archive)
                .extract_file(&tmp, &bin)
                .map_err(|e| format!("Failed to extract the update: {e}"))?;
            self_replace::self_replace(tmp.join(&bin))
                .map_err(|e| format!("Failed to replace the binary: {e}"))
        });
        let _ = std::fs::remove_dir_all(&tmp);
        replaced
    })();

    if let Err(e) = result {
        out.error(&e);
        return false;
    }
    println!();
    out.info(&format!(
        "Successfully updated to <comment>{latest}</comment>."
    ));
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn masks_all_but_the_last_four_characters() {
        assert_eq!(mask("supersecret"), "*******cret");
        assert_eq!(mask("abcd"), "****");
        assert_eq!(mask(""), "");
    }

    #[test]
    fn casts_limit_like_php() {
        assert_eq!(php_int("10"), 10);
        assert_eq!(php_int("5abc"), 5);
        assert_eq!(php_int("abc"), 0);
    }

    #[test]
    fn formats_release_times_as_dates() {
        assert_eq!(format_time("2026-02-01T10:00:00+00:00"), "2026-02-01");
        assert_eq!(format_time(""), "-");
        assert_eq!(format_time("garbage"), "garbage");
    }

    #[test]
    fn formats_licenses() {
        assert_eq!(
            format_license(Some(&json!(["MIT", "GPL-3.0"]))),
            "MIT, GPL-3.0"
        );
        assert_eq!(format_license(Some(&json!([]))), "-");
        assert_eq!(format_license(None), "-");
        assert_eq!(format_license(Some(&json!("MIT"))), "MIT");
    }
}
