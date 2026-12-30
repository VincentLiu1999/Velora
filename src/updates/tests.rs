use super::*;
use serde_json::{Value, json};
use std::fmt::Write as _;

fn digest(bytes: &[u8]) -> String {
    let mut text = String::new();
    for byte in Sha256::digest(bytes) {
        write!(text, "{byte:02x}").unwrap();
    }
    text
}

fn attachment(tag: &str, name: &str, bytes: &[u8]) -> Value {
    json!({
        "name": name, "state": "uploaded", "size": bytes.len(),
        "digest": format!("sha256:{}", digest(bytes)),
        "browser_download_url": format!("{DOWNLOADS}/{tag}/{name}")
    })
}

fn entry(tag: &str, preview: bool) -> Value {
    let name = format!("Velora-{tag}-windows-x86_64.exe");
    json!({
        "tag_name": tag, "draft": false, "prerelease": preview,
        "assets": [attachment(tag, &name, b"executable"), attachment(tag, SUMS, b"manifest")]
    })
}

fn choose(list: Value, previews: bool) -> Result<Option<Release>, Error> {
    select(&serde_json::to_vec(&list).unwrap(), "0.2.0", previews)
}

#[test]
fn version_selection_is_numeric_and_only_uses_strict_published_tags() {
    let mut draft = entry("v1.0.0", false);
    draft["draft"] = json!(true);
    let data = json!([
        draft,
        entry("v0.10.0", true),
        entry("v0.9.5", false),
        entry("v0.4.0", false),
        entry("v2.0.0-rc.1", true),
        entry("v2.0.0+meta", false),
        entry("v02.0.0", false),
        entry("v3.0", false),
        entry("3.0.0", false),
        entry("v3.0.0/other", false)
    ]);
    let stable = choose(data.clone(), false).unwrap().unwrap();
    assert_eq!(stable.version, "0.9.5");
    assert!(!stable.preview);
    let preview = choose(data, true).unwrap().unwrap();
    assert_eq!(preview.version, "0.10.0");
    assert!(preview.preview);
}

#[test]
fn no_downgrade_or_reinstall_even_when_previews_are_enabled() {
    let list = json!([entry("v0.1.0", true), entry("v0.2.0", true)]);
    assert!(choose(list.clone(), false).unwrap().is_none());
    assert!(choose(list, true).unwrap().is_none());
    assert!(
        choose(json!([entry("v0.3.0", true)]), false)
            .unwrap()
            .is_none()
    );
}

#[test]
fn reject_incomplete_ambiguous_or_foreign_assets() {
    for (field, value) in [
        ("name", json!("other.exe")),
        ("size", json!(MAX_EXE + 1)),
        ("size", json!(0)),
        ("state", json!("new")),
        ("digest", Value::Null),
        ("digest", json!("sha256:bad")),
        (
            "browser_download_url",
            json!("https://github.com/another/repository"),
        ),
    ] {
        let mut item = entry("v0.3.0", false);
        item["assets"][0][field] = value;
        assert_eq!(
            choose(json!([item]), false).unwrap_err(),
            Error::InvalidRelease
        );
    }
    let mut item = entry("v0.3.0", false);
    let duplicate = item["assets"][0].clone();
    item["assets"].as_array_mut().unwrap().push(duplicate);
    assert_eq!(
        choose(json!([item]), false).unwrap_err(),
        Error::InvalidRelease
    );
    assert_eq!(
        bounded(&b"12345"[..], 4).unwrap_err(),
        Error::InvalidRelease
    );
}

#[test]
fn redirects_are_https_only_and_limited_to_exact_asset_authorities() {
    assert!(
        asset_redirect("https://release-assets.githubusercontent.com/file?signature=sample")
            .is_ok()
    );
    for location in [
        "http://release-assets.githubusercontent.com/file",
        "https://github.com/file",
        "https://user@objects.githubusercontent.com/file",
        "https://objects.githubusercontent.com:444/file",
        "https://objects.githubusercontent.com.example.org/file",
        "/file",
        "file:///test",
    ] {
        assert_eq!(asset_redirect(location), Err(Error::InvalidRelease));
    }
}

fn asset(bytes: &[u8]) -> Asset {
    Asset {
        size: bytes.len() as u64,
        digest: Sha256::digest(bytes).into(),
        url: String::new(),
    }
}

#[test]
fn checksum_must_match_exact_name_and_both_github_digests() {
    let mut release = choose(json!([entry("v0.3.0", false)]), false)
        .unwrap()
        .unwrap();
    let hash = digest(b"executable");
    let line = format!("{hash}  {}\r\n", executable_name(&release.version));
    release.checksums = asset(line.as_bytes());
    assert_eq!(verify_manifest(&release, line.as_bytes()), Ok(()));
    assert_eq!(
        verify_manifest(&release, b"modified"),
        Err(Error::Integrity)
    );
    for invalid in [
        line.repeat(2),
        line.replace(&hash, &digest(b"other")),
        line.replace("  ", "  ../"),
    ] {
        release.checksums = asset(invalid.as_bytes());
        assert!(verify_manifest(&release, invalid.as_bytes()).is_err());
    }
}

#[test]
fn staging_is_exclusive_and_cleans_up_on_failed_verification() {
    let mut image = vec![0; 512];
    image[..2].copy_from_slice(b"MZ");
    image[60] = 128;
    image[128..134].copy_from_slice(b"PE\0\0\x64\x86");
    image[150] = 2;
    image[152..154].copy_from_slice(&[0x0b, 0x02]);
    let exe = asset(&image);
    let path = std::env::temp_dir().join(format!("velora-staging-{}.tmp", std::process::id()));
    assert_eq!(stage(&exe, &image[..200], &path), Err(Error::Integrity));
    assert!(!path.exists());
    let mut invalid = image.clone();
    invalid[132] = 0;
    assert_eq!(
        stage(&asset(&invalid), &invalid[..], &path),
        Err(Error::Integrity)
    );
    assert!(!path.exists());
    invalid[132] = 0x64;
    invalid[511] = 1;
    assert_eq!(stage(&exe, &invalid[..], &path), Err(Error::Integrity));
    assert!(!path.exists());
    stage(&exe, &image[..], &path).unwrap();
    assert_eq!(stage(&exe, &invalid[..], &path), Err(Error::Io));
    let mut release = choose(json!([entry("v0.3.0", false)]), false)
        .unwrap()
        .unwrap();
    release.executable = exe;
    verify_file(&release, &path).unwrap();
    fs::write(&path, invalid).unwrap();
    assert_eq!(verify_file(&release, &path), Err(Error::Integrity));
    fs::remove_file(path).unwrap();
}
