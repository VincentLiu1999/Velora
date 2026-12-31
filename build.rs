use std::{env, fs, path::PathBuf, process::Command};

fn main() {
    let config = slint_build::CompilerConfiguration::new()
        .with_bundled_translations("translations")
        .with_default_translation_context(slint_build::DefaultTranslationContext::None);
    println!("cargo:rerun-if-changed=translations");
    slint_build::compile_with_config("ui/app.slint", config).expect("Could not compile the UI");
    if env::var_os("CARGO_FEATURE_MIHOMO").is_some() {
        link_mihomo();
    }
}

fn mihomo_version() -> &'static str {
    let mut versions = include_str!("native/mihomo/go.mod")
        .lines()
        .filter_map(|line| {
            let mut words = line.split_whitespace().peekable();
            words.next_if_eq(&"require");
            if words.next()? != "github.com/metacubex/mihomo" {
                return None;
            }
            words.next()
        });
    let version = versions.next().expect("Missing Mihomo dependency");
    let mut parts = version.strip_prefix('v').unwrap_or_default().split('.');
    assert!(
        versions.next().is_none()
            && parts.clone().count() == 3
            && parts
                .all(|part| { !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()) }),
        "Expected a single stable Mihomo version in go.mod"
    );
    version
}

fn link_mihomo() {
    assert_eq!(env::var("TARGET").unwrap(), "x86_64-pc-windows-msvc");
    println!("cargo:rerun-if-changed=native/mihomo");
    println!("cargo:rerun-if-env-changed=CC");
    println!("cargo:rerun-if-env-changed=VELORA_GO_VENDOR");
    println!("cargo:rerun-if-changed=compliance/go");
    let version = mihomo_version();
    println!("cargo:rustc-env=VELORA_MIHOMO_VERSION={version}");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let mut tags = include_str!("compliance/go/tags.txt").trim().to_owned();
    if env::var_os("CARGO_FEATURE_LOCAL_PROXY").is_some() {
        tags.push_str(",velora_forward");
    }
    let module = if env::var("VELORA_GO_VENDOR").as_deref() == Ok("1") {
        // The source attachment already contains the exact reviewed dependency tree.
        PathBuf::from("native/mihomo")
    } else {
        // Never modify the source checkout or the shared module cache.
        let module = out.join("core");
        fs::create_dir_all(&module).expect("Could not create the isolated module");
        for file in [
            "go.mod",
            "go.sum",
            "main.go",
            "main_test.go",
            "forward.go",
            "forward_test.go",
            "forward_check.go",
            "forward_check_test.go",
            "forward_http.go",
            "forward_http_test.go",
            "forward_hy_test.go",
            "forward_listener.go",
            "forward_listener_test.go",
            "forward_node.go",
            "forward_node_test.go",
            "compatibility.go",
            "compatibility_test.go",
            "profile.go",
            "profile_test.go",
            "subscription.go",
            "subscription_test.go",
        ] {
            fs::copy(PathBuf::from("native/mihomo").join(file), module.join(file))
                .expect("Could not stage the Go adapter");
        }
        let prepared = Command::new("pwsh")
            .args([
                "-NoProfile",
                "-File",
                "compliance/go/prepare.ps1",
                "-Directory",
            ])
            .arg(&module)
            .env("GOWORK", "off")
            .env("GOTOOLCHAIN", "local")
            .env("CGO_ENABLED", "1")
            .status()
            .expect("PowerShell 7.4+ is required for the embedded build");
        assert!(
            prepared.success(),
            "Failed to prepare the reviewed Go sources"
        );
        module
    };
    let status = Command::new("go")
        .current_dir(module)
        .env("GOWORK", "off")
        .env("GOTOOLCHAIN", "local")
        .env("CGO_ENABLED", "1")
        .env("CGO_CFLAGS", "-O2 -g0")
        .env(
            "CC",
            env::var_os("CC").unwrap_or_else(|| "x86_64-w64-mingw32-clang".into()),
        )
        .args([
            "build",
            "-buildmode=c-archive",
            "-mod=vendor",
            &format!("-tags={tags}"),
            "-trimpath",
            "-buildvcs=false",
            &format!("-ldflags=-w -X github.com/metacubex/mihomo/constant.Version={version}"),
            "-o",
        ])
        .arg(out.join("velora_mihomo.lib"))
        .arg(".")
        .status()
        .expect("Install Go and LLVM-MinGW or build the preview with --no-default-features");
    assert!(
        status.success(),
        "Could not build the embedded Mihomo library"
    );
    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-lib=static=velora_mihomo");
    // cgo references the out-of-line fprintf symbol on its thread error path.
    println!("cargo:rustc-link-lib=legacy_stdio_definitions");
    println!("cargo:rustc-link-lib=ws2_32");
    println!("cargo:rustc-link-lib=winmm");
    println!("cargo:rustc-link-lib=bcrypt");
    println!("cargo:rustc-link-lib=ntdll");
}
