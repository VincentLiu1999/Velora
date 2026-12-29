# Velora

**Lightweight by design. Fast by nature.**

[English](#english) · [简体中文](#简体中文)

## English

Velora is a native desktop client for Windows 10 and 11 x64 built with Rust and Slint. **0.1.0 is a UI preview.** It does not include Mihomo, route traffic, download subscriptions or change Windows proxy settings.

### Try the preview

Choose **System**, **English** or **Simplified Chinese** under **Display language**. System uses Simplified Chinese for Chinese locales and English otherwise. **Appearance** supports System, Light and Dark. Changes take effect immediately. Both settings are stored in `%LOCALAPPDATA%\Velora\preferences.ini`. Select System in both rows to restore the defaults.

### Build on Windows

Install Rustup with the x64 MSVC host, Visual Studio 2022 Build Tools with the MSVC v143 x64/x86 tools, and a Windows SDK. Rustup selects the pinned toolchain. Run these commands from the repository root in PowerShell:

```powershell
cargo build --locked --release
.\target\release\velora.exe
```

The first build needs access to crates.io. The executable embeds the artwork and translation catalog. It does not need a separate web runtime.

### Verify a change

```powershell
cargo fmt --all --check
cargo clippy --locked --release --all-targets -- -D warnings
cargo test --locked --release
```

English messages live in `ui/app.slint`. Update `translations/zh-CN/LC_MESSAGES/velora.po` alongside any copy change. The catalog test checks the current preview's single-line messages. Verify both languages and themes, then reopen the app to check persistence.

## 简体中文

Velora 是一款使用 Rust 和 Slint 构建的 Windows 10/11 x64 原生桌面客户端。**0.1.0 是界面预览版**，不包含 Mihomo 内核，不代理流量，不下载订阅，也不更改 Windows 系统代理。

### 体验预览版

在「显示语言」中选择「跟随系统」、English 或「简体中文」。跟随系统时，中文区域使用简体中文，其他区域使用英文。「外观」支持跟随系统、浅色和深色。更改即时生效，两项偏好保存在 `%LOCALAPPDATA%\Velora\preferences.ini`。两行均选「跟随系统」即可恢复默认值。

### 在 Windows 上构建

安装默认使用 x64 MSVC 的 Rustup、包含 MSVC v143 x64/x86 工具的 Visual Studio 2022 Build Tools 和 Windows SDK。Rustup 会自动选择项目固定的工具链。在仓库根目录的 PowerShell 中执行：

```powershell
cargo build --locked --release
.\target\release\velora.exe
```

首次构建需要访问 crates.io。插图和翻译资源已内嵌到可执行程序，无需额外的浏览器运行时。

### 验证变更

```powershell
cargo fmt --all --check
cargo clippy --locked --release --all-targets -- -D warnings
cargo test --locked --release
```

英文源文案位于 `ui/app.slint`。修改时同步更新 `translations/zh-CN/LC_MESSAGES/velora.po`。翻译测试会检查当前预览版使用的单行文案。请验证两种语言和主题，然后重新打开应用，确认偏好已保存。
