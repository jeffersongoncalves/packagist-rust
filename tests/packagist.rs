use mockito::{Matcher, Server};
use std::path::{Path, PathBuf};
use std::process::Command;

/// A fresh, empty config dir per test (used as XDG_CONFIG_HOME).
fn config_dir(test: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("packagist-rust-{test}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

fn packagist(server: &Server, config: &Path, args: &[&str]) -> (i32, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_packagist"))
        .args(args)
        .env("PACKAGIST_API_URL", server.url())
        .env("XDG_CONFIG_HOME", config)
        .env("COLUMNS", "80")
        .output()
        .unwrap();
    (
        out.status.code().unwrap(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
    )
}

fn login(server: &Server, config: &Path) {
    let (code, _) = packagist(
        server,
        config,
        &["auth", "--username=jeff", "--token=supersecret"],
    );
    assert_eq!(code, 0);
}

#[test]
fn saves_shows_and_forgets_credentials() {
    let server = Server::new();
    let config = config_dir("auth");

    let (code, out) = packagist(&server, &config, &["auth", "--show"]);
    assert_eq!(code, 1);
    assert!(
        out.contains("  WARN  No Packagist credentials stored. Run packagist auth to add them."),
        "{out}"
    );

    login(&server, &config);
    let file = std::fs::read_to_string(config.join("packagist.json")).unwrap();
    let data: serde_json::Value = serde_json::from_str(&file).unwrap();
    assert_eq!(data["username"], "jeff");
    assert_eq!(data["apiToken"], "supersecret");

    let (code, out) = packagist(&server, &config, &["auth", "--show"]);
    assert_eq!(code, 0);
    assert!(out.contains(" jeff\n"), "{out}");
    assert!(out.contains(" *******cret\n"), "{out}");
    assert!(!out.contains("supersecret"), "{out}");

    let (code, out) = packagist(&server, &config, &["auth", "--forget"]);
    assert_eq!(code, 0);
    assert!(
        out.contains("  INFO  Stored Packagist credentials removed."),
        "{out}"
    );
    assert!(!config.join("packagist.json").exists());
}

#[test]
fn lists_a_vendor_s_packages_sorted() {
    let mut server = Server::new();
    let config = config_dir("list");
    let mock = server
        .mock("GET", "/packages/list.json")
        .match_query(Matcher::UrlEncoded("vendor".into(), "acme".into()))
        .with_body(r#"{"packageNames":["acme/zeta","acme/alpha"]}"#)
        .create();

    let (code, out) = packagist(&server, &config, &["list", "acme"]);
    mock.assert();
    assert_eq!(code, 0);
    assert!(
        out.contains(
            "+------------+\n\
             | Package    |\n\
             +------------+\n\
             | acme/alpha |\n\
             | acme/zeta  |\n\
             +------------+\n"
        ),
        "{out}"
    );
    assert!(out.contains("  INFO  2 package(s) for acme."), "{out}");
}

#[test]
fn list_defaults_to_the_authenticated_user_and_is_the_default_command() {
    let mut server = Server::new();
    let config = config_dir("list-default");
    login(&server, &config);
    let mock = server
        .mock("GET", "/packages/list.json")
        .match_query(Matcher::UrlEncoded("vendor".into(), "jeff".into()))
        .with_body(r#"{"packageNames":[]}"#)
        .expect(3)
        .create();

    for args in [&["list"][..], &[], &["list", "--vendor=jeff"]] {
        let (code, out) = packagist(&server, &config, args);
        assert_eq!(code, 0);
        assert!(
            out.contains("  WARN  No packages found for vendor jeff."),
            "{out}"
        );
    }
    mock.assert();
}

#[test]
fn list_without_vendor_or_login_fails() {
    let server = Server::new();
    let (code, out) = packagist(&server, &config_dir("list-none"), &["list"]);
    assert_eq!(code, 1);
    assert!(
        out.contains("  ERROR  No vendor given and no authenticated user."),
        "{out}"
    );
}

const PACKAGE: &str = r#"{"package":{"name":"vendor/pkg","description":"A package",
    "repository":"https://github.com/vendor/pkg-src","downloads":{"total":1234},"github_stars":5,
    "versions":{
      "2.0.0":{"version":"2.0.0","time":"2026-02-01T10:00:00+00:00","require":{"php":"^8.2"},"license":["MIT"]},
      "1.0.0":{"version":"1.0.0","time":"2026-01-01T10:00:00+00:00","require":{"php":"^8.1"},"license":["MIT"]}}}}"#;

#[test]
fn shows_package_info() {
    let mut server = Server::new();
    server
        .mock("GET", "/packages/vendor/pkg.json")
        .with_body(PACKAGE)
        .create();

    let (code, out) = packagist(&server, &config_dir("info"), &["info", "vendor/pkg"]);
    assert_eq!(code, 0, "{out}");
    let line = |label: &str, value: &str| {
        let dots = 76 - label.len() - value.len() - 2;
        format!("  {label} {} {value}\n", ".".repeat(dots))
    };
    assert!(out.contains(&line("Name", "vendor/pkg")), "{out}");
    assert!(out.contains(&line("Downloads", "1234")), "{out}");
    assert!(out.contains(&line("Stars", "5")), "{out}");
    assert!(out.contains(&line("Dependents", "0")), "{out}");
    assert!(out.contains(&line("Latest version", "2.0.0")), "{out}");
}

#[test]
fn shows_every_version_in_api_order() {
    let mut server = Server::new();
    server
        .mock("GET", "/packages/vendor/pkg.json")
        .with_body(PACKAGE)
        .create();

    let (code, out) = packagist(&server, &config_dir("show"), &["show", "vendor/pkg"]);
    assert_eq!(code, 0, "{out}");
    assert!(
        out.contains(
            "| Version | Released   | PHP  | License |\n\
             +---------+------------+------+---------+\n\
             | 2.0.0   | 2026-02-01 | ^8.2 | MIT     |\n\
             | 1.0.0   | 2026-01-01 | ^8.1 | MIT     |\n"
        ),
        "{out}"
    );
    assert!(
        out.contains("  INFO  2 version(s) for vendor/pkg."),
        "{out}"
    );

    let (_, out) = packagist(
        &server,
        &config_dir("show-limit"),
        &["show", "vendor/pkg", "--limit=1"],
    );
    assert!(
        out.contains("  INFO  1 version(s) (of 2) for vendor/pkg."),
        "{out}"
    );
}

#[test]
fn surfaces_a_missing_package() {
    let mut server = Server::new();
    server
        .mock("GET", "/packages/vendor/missing.json")
        .with_status(404)
        .with_body(r#"{"status":"error","message":"Package not found"}"#)
        .create();
    server
        .mock("GET", "/packages/vendor/empty.json")
        .with_body("{}")
        .create();

    let (code, out) = packagist(&server, &config_dir("missing"), &["show", "vendor/missing"]);
    assert_eq!(code, 1);
    assert!(out.contains("  ERROR  Package not found."), "{out}");

    let (code, out) = packagist(&server, &config_dir("empty"), &["info", "vendor/empty"]);
    assert_eq!(code, 1);
    assert!(
        out.contains("  WARN  Package vendor/empty not found."),
        "{out}"
    );
}

#[test]
fn submit_requires_credentials() {
    let server = Server::new();
    let (code, out) = packagist(&server, &config_dir("submit-anon"), &["submit", "a/b"]);
    assert_eq!(code, 1);
    assert!(
        out.contains("  ERROR  Not authenticated. Run 'packagist auth' first."),
        "{out}"
    );
}

#[test]
fn submits_a_shorthand_as_a_github_url() {
    let mut server = Server::new();
    let config = config_dir("submit");
    login(&server, &config);
    let mock = server
        .mock("POST", "/api/create-package")
        .match_header("authorization", "Bearer jeff:supersecret")
        .match_header("content-type", "application/json")
        .match_body(Matcher::Json(
            serde_json::json!({"repository": {"url": "https://github.com/acme/pkg"}}),
        ))
        .with_status(202)
        .with_body(r#"{"status":"success"}"#)
        .create();

    let (code, out) = packagist(&server, &config, &["submit", "acme/pkg"]);
    mock.assert();
    assert_eq!(code, 0, "{out}");
    assert!(
        out.contains("  INFO  Submitting https://github.com/acme/pkg to Packagist..."),
        "{out}"
    );
    assert!(
        out.contains("  INFO  Package submitted (success)."),
        "{out}"
    );
    assert!(!out.contains("supersecret"), "{out}");
}

#[test]
fn surfaces_api_validation_errors() {
    let mut server = Server::new();
    let config = config_dir("submit-err");
    login(&server, &config);
    server
        .mock("POST", "/api/create-package")
        .with_status(406)
        .with_body(r#"{"status":"error","message":{"repository":"A package with the name acme/pkg already exists."}}"#)
        .create();

    let (code, out) = packagist(&server, &config, &["submit", "acme/pkg"]);
    assert_eq!(code, 1);
    assert!(
        out.contains(
            r#"  ERROR  {"repository":"A package with the name acme/pkg already exists."}"#
        ),
        "{out}"
    );
}

#[test]
fn update_uses_the_repository_packagist_knows() {
    let mut server = Server::new();
    let config = config_dir("update");
    login(&server, &config);
    server
        .mock("GET", "/packages/vendor/pkg.json")
        .with_body(PACKAGE)
        .create();
    let mock = server
        .mock("POST", "/api/update-package")
        .match_body(Matcher::Json(
            serde_json::json!({"repository": {"url": "https://github.com/vendor/pkg-src"}}),
        ))
        .with_body(r#"{"status":"success","jobs":["abc"]}"#)
        .create();

    let (code, out) = packagist(&server, &config, &["update", "vendor/pkg"]);
    mock.assert();
    assert_eq!(code, 0, "{out}");
    assert!(
        out.contains("  INFO  Requesting update for https://github.com/vendor/pkg-src..."),
        "{out}"
    );
    assert!(out.contains("  INFO  Update requested (success)."), "{out}");
}

#[test]
fn update_falls_back_to_github_for_unknown_packages() {
    let mut server = Server::new();
    let config = config_dir("update-fallback");
    login(&server, &config);
    server
        .mock("GET", "/packages/vendor/new.json")
        .with_status(404)
        .with_body("{}")
        .create();
    let mock = server
        .mock("POST", "/api/update-package")
        .match_body(Matcher::Json(
            serde_json::json!({"repository": {"url": "https://github.com/vendor/new"}}),
        ))
        .with_body(r#"{"status":"success"}"#)
        .create();

    let (code, _) = packagist(&server, &config, &["update", "vendor/new"]);
    mock.assert();
    assert_eq!(code, 0);
}

#[test]
fn lists_every_command() {
    let server = Server::new();
    let (code, out) = packagist(&server, &config_dir("help"), &["--help"]);
    assert_eq!(code, 0);
    for cmd in [
        "auth",
        "info",
        "list",
        "self-update",
        "show",
        "submit",
        "update",
    ] {
        assert!(out.contains(cmd), "{out}");
    }
}

#[test]
fn missing_argument_exits_1() {
    let server = Server::new();
    let (code, _) = packagist(&server, &config_dir("usage"), &["show"]);
    assert_eq!(code, 1);
}
