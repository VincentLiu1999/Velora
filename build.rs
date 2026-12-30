use std::{env, path::PathBuf, process::Command};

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

fn link_mihomo() {
    assert_eq!(env::var("TARGET").unwrap(), "x86_64-pc-windows-msvc");
    println!("cargo:rerun-if-changed=native/mihomo");
    println!("cargo:rerun-if-env-changed=CC");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let status = Command::new("go")
        .current_dir("native/mihomo")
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
            "-mod=readonly",
            "-trimpath",
            "-buildvcs=false",
            "-ldflags=-w -X github.com/metacubex/mihomo/constant.Version=v1.19.36",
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
