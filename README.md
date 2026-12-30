# Velora

**Lightweight by design. Fast by nature.**

[English](#english) · [简体中文](#简体中文)

## English

Velora is a native desktop client for Windows 10 and 11 x64 built with Rust and Slint. **0.2.0 is an interactive UI preview.** It does not include Mihomo, route traffic, download subscriptions or change Windows proxy settings.

### Try the preview

1. Start on **Overview**. Switch the traffic chart between one and five minutes, or open a summary card. All numbers and events are examples, not measurements.
2. In **Subscriptions**, choose Aurora or Horizon. Open **Nodes**, pick a city, then return to **Overview**. Changing the subscription selects the first node in its list.
3. Filter **Connections** by protocol and **Logs** by level. These filters and sample selections last only until you close the app. Use Tab to move between controls and Enter or Space to activate them.
4. In **Settings**, choose **System**, **English** or **Simplified Chinese** under **Display language**. System uses Simplified Chinese for Chinese locales and English otherwise. **Appearance** supports System, Light and Dark. Changes take effect immediately. Both settings are stored in `%LOCALAPPDATA%\Velora\preferences.ini`. Select System in both rows to restore the defaults.

The development build uses decimal SI prefixes for sample rates and totals. Each direction selects its own unit: 1,000 B/s = 1 kB/s, 1,000 kB/s = 1 MB/s and 1,000 MB/s = 1 GB/s. The chart still uses example data, not live traffic.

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

English messages live in the Slint components under `ui/`. Update `translations/zh-CN/LC_MESSAGES/velora.po` alongside any copy change. The catalog test checks single-line messages across all components. Verify both languages and themes, then reopen the app to check persistence.

## 简体中文

Velora 是一款使用 Rust 和 Slint 构建的 Windows 10/11 x64 原生桌面客户端。**0.2.0 是可交互的界面预览版**，不包含 Mihomo 内核，不代理流量，不下载订阅，也不更改 Windows 系统代理。

### 体验预览版

1. 在「概览」中切换 1 分钟和 5 分钟流量图，或点击摘要卡片。所有数值和事件均为示例，并非实测结果。
2. 在「订阅」中选择 Aurora 或 Horizon，进入「节点」选择城市，返回「概览」查看结果。切换订阅时会选中新列表的第一个节点。
3. 在「连接」中按协议筛选，在「日志」中按级别筛选。筛选条件和示例选择会在关闭应用时重置。可用 Tab 移动焦点，按回车键或空格键操作。
4. 在「设置」的「显示语言」中选择「跟随系统」、English 或「简体中文」。跟随系统时，中文区域使用简体中文，其他区域使用英文。「外观」支持跟随系统、浅色和深色。更改即时生效，两项偏好保存在 `%LOCALAPPDATA%\Velora\preferences.ini`。两行均选「跟随系统」即可恢复默认值。

开发版中的示例速率和累计流量采用国际单位制十进制前缀。上传和下载分别选择单位：1,000 B/s = 1 kB/s，1,000 kB/s = 1 MB/s，1,000 MB/s = 1 GB/s。图表仍是示例数据，并非实时流量。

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

英文源文案位于 `ui/` 下的 Slint 组件中。修改时同步更新 `translations/zh-CN/LC_MESSAGES/velora.po`。翻译测试会检查所有组件中的单行文案。请验证两种语言和主题，然后重新打开应用，确认偏好已保存。
