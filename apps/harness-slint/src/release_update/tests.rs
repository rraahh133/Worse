use super::{asset_url, is_dev_build, is_newer, tag_of};

#[test]
fn tag_comes_from_the_latest_release_redirect() {
    assert_eq!(
        tag_of("https://github.com/rraahh133/Worse/releases/tag/v0.1.10").as_deref(),
        Some("v0.1.10")
    );
    assert_eq!(tag_of("https://github.com/rraahh133/Worse/releases"), None);
    assert_eq!(
        tag_of("https://github.com/rraahh133/Worse/releases/tag/nightly"),
        None
    );
}
use std::path::Path;

#[test]
fn newer_tags_only() {
    assert!(is_newer("v0.1.3", "0.1.2"));
    assert!(is_newer("v0.2.0", "0.1.9"));
    assert!(is_newer("v0.1.10", "0.1.9"));
    assert!(!is_newer("v0.1.2", "0.1.2"));
    assert!(!is_newer("v0.1.1", "0.1.2"));
    assert!(!is_newer("nightly", "0.1.2"));
}

#[test]
fn dev_builds_are_skipped() {
    assert!(is_dev_build(Path::new(
        "C:/code/Worse/target/release/harness-slint.exe"
    )));
    assert!(!is_dev_build(Path::new("C:/Apps/Worse-Harness.exe")));
}

#[test]
fn finds_the_platform_asset() {
    let release = serde_json::json!({"assets": [
        {"name": "a.zip", "browser_download_url": "https://x/a.zip"},
        {"name": "b.zip", "browser_download_url": "https://x/b.zip"},
    ]});
    assert_eq!(asset_url(&release, "b.zip"), Some("https://x/b.zip"));
    assert_eq!(asset_url(&release, "c.zip"), None);
}
