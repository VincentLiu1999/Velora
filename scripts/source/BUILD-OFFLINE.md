# Rebuild Velora from the source attachment

Check `SHA256SUMS.txt` for both the source and licenses attachments before extraction. Extract the source ZIP into a short, clean directory on Windows x64. `RELEASE.json` records the source commit, application, core and toolchain versions. The accompanying licenses ZIP contains `DEPENDENCIES.json`, detected notices and runtime terms. Retain both archives together.

Before disconnecting, install the matching Rust MSVC toolchain, Visual Studio C++ Build Tools and Windows SDK, Go and LLVM-MinGW UCRT x64 as described in the project README and Windows setup action. Use the matching Go and LLVM-MinGW `bin` directories on `PATH`. The archives supply the dependency sources, not preinstalled compilers, Windows SDKs or signing credentials.

Run in PowerShell 7.4 or later from the extracted source root:

```powershell
$env:GOTOOLCHAIN = 'local'
$env:GOWORK = 'off'
$env:GOPROXY = 'off'
$env:CGO_ENABLED = '1'
$env:CC = 'x86_64-w64-mingw32-clang'
$env:VELORA_GO_VENDOR = '1'
$tags = (Get-Content compliance/go/tags.txt -Raw).Trim()
go -C native/mihomo test -mod=vendor "-tags=$tags" ./...
cargo --config .cargo/offline.toml test --frozen --release --no-default-features
cargo --config .cargo/offline.toml test --frozen --release
cargo --config .cargo/offline.toml build --frozen --release
```

The result is `target/release/velora.exe`. The original Git snapshot is augmented with `vendor/` (Cargo), `.cargo/offline.toml`, `native/mihomo/vendor/` (Go, including the replacement in `go.mod`), `runtime-sources/` (reference standard-library sources), `RELEASE.json` and this guide. The installed toolchains provide the standard libraries. The original configuration files are not rewritten. Build flags, paths, toolchains, timestamps and signatures may affect byte identity. Follow the release workflow's path-remapping and verification steps before distributing any rebuild.

This archive targets Windows x64 only. The `compliance/` directory documents the reviewed source selection and modifications. Unused platform packages may contain only resolution metadata. Do not regenerate the vendor directories: the supplied Go tree already excludes the optional components identified in the review. A normal checkout runs the preparation script automatically during `cargo build`.
