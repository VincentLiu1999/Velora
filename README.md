# Velora

[![License: GPL-3.0-only](https://img.shields.io/badge/license-GPL--3.0--only-blue.svg)](LICENSE)
[![Windows CI](https://github.com/VincentLiu1999/Velora/actions/workflows/ci.yml/badge.svg)](https://github.com/VincentLiu1999/Velora/actions/workflows/ci.yml)

**Lightweight by design. Fast by nature.**

[English](#english) · [Roadmap](#roadmap) · [简体中文](#简体中文) · [开发路线](#开发路线)

## English

Velora is a native Windows x64 desktop client built with Rust and Slint. **[0.4.0](https://github.com/VincentLiu1999/Velora/releases/tag/v0.4.0) is an unsigned subscription and node catalog preview.** The embedded Mihomo session stays offline. Velora does not route traffic or change Windows proxy settings. Windows 10 has not been verified for this preview.

In the default build, open **Subscriptions → Import link**. Paste a trusted Clash/Mihomo HTTPS subscription and choose **Fetch preview**. Review the nodes and choose **Save catalog** or **Cancel**. Use **Update now** to check the saved link manually. **Change link** previews a replacement; **Import YAML** reads a local file instead. Both inputs require UTF-8 YAML with an inline `proxies` list (up to 1 MiB, 512 nodes). Base64 share lists and provider-only profiles are not supported.

Velora contacts providers directly on request or on a schedule you enable. Use a public HTTPS URL without user info or fragments. Cross-origin redirects are blocked. Treat the URL like a password: never include it in screenshots or issues. Confirming saves the link, selection and all inline node fields **including credentials** with Windows account encryption under `%LOCALAPPDATA%\Velora\catalog-v1.dat`. Names are visible on screen. The raw response and other top-level sections are not saved. Velora does not apply the configuration or test nodes.

Already imported a catalog with just names and types? Choose **Update now** or reimport the local file. **Add parameters** means there are no old values to compare. Save to opt in or cancel to keep the old catalog. Subsequent previews flag changes to servers, credentials and nested options without displaying their values. Older development builds cannot open snapshots containing parameters.

Use **Add link** or **Add YAML** to keep up to eight catalogs. **Change link** and **Replace YAML** replace the current source instead. Rename or switch catalogs without losing their individual selections or rollback points. **Delete** removes both versions of just the selected catalog after confirmation. Existing single catalogs open without a download. Once the new collection has been saved, older builds cannot read it.

- **Usage and expiry** come from the provider's `Subscription-Userinfo` header, not local measurements. Usage is upload plus download, in decimal units. Expiry is in UTC. Missing information appears as unknown. A change to these figures alone does not consume the rollback point.
- **Auto-update** is off by default for each link. Enable a check at startup, every 1, 6, 12 or 24 hours while open, or both. Even inactive subscriptions with permission can update. Eligible changes are saved automatically. Removals, missing old parameters and compatibility warnings require **Update now** for manual review. Errors or cancellation keep the saved catalog.
- **Mihomo offline check** uses the embedded version's option types to check inline nodes, static references and selected configuration fields. A partial check means some sections or options were not examined. This is not full validation or a connectivity test.
- **Nodes** and **Overview** share the selection. Updates keep the selected name if possible, otherwise select the first node. **Restore previous** recovers the last source, settings and selection. Restoring or replacing the source disables its schedule. See [limits and recovery](docs/core-integration.md#local-catalog).

### Try the sample pages before importing a catalog

1. Start on **Overview**. Switch the traffic chart between one and five minutes, or open a summary card. All numbers and events are examples, not measurements.
2. In **Subscriptions**, choose Aurora or Horizon. Open **Nodes**, pick a city, then return to **Overview**. Changing the subscription selects the first node in its list.
3. Filter **Connections** by protocol and **Logs** by level. These filters and sample selections last only until you close the app. Use Tab to move between controls and Enter or Space to activate them.
4. In **Settings**, choose **System**, **English** or **Simplified Chinese** under **Display language**. System uses Simplified Chinese for Chinese locales and English otherwise. **Appearance** supports System, Light and Dark. Changes take effect immediately. Both settings are stored in `%LOCALAPPDATA%\Velora\preferences.ini`. Select System in both rows to restore the defaults.

The preview uses decimal SI prefixes for sample rates and totals. Each direction selects its own unit: 1,000 B/s = 1 kB/s, 1,000 kB/s = 1 MB/s and 1,000 MB/s = 1 GB/s. The chart still uses example data, not live traffic.

**Settings → General → Mihomo core** has two independent preferences. Both default to on, including when upgrading from a build without these options. They are saved alongside language and appearance.

- **Start the core with Velora** starts embedded Mihomo v1.19.36 once when you open the app, not at Windows sign-in. Changing the switch affects the next launch. Use **Start core** or **Stop core** for the current session. A manual stop or failed start does not trigger an automatic retry.
- **Automatically enable system proxy** records your preference only. This offline build has no traffic listener and rejects all traffic, so it never changes Windows proxy settings. A running core does not mean traffic is routed. Sample nodes and charts are independent of the core.

### Windows tray (development builds only)

Click the tray icon to show Velora. Right-click for **Hide to tray**, the current offline core status, available core controls and **Exit Velora**. The menu never shows subscription or node names. Hiding keeps the session and any enabled subscription schedules running. It does not start a proxy.

Closing the window exits by default. Enable **Settings → Windows → Hide to tray when closing the window** to stay open instead. If the tray cannot be registered, closing still exits. Use **Exit Velora** in the tray or Windows tab to quit regardless of this preference.

### Manual local proxy (separate development build only)

The published preview and normal build stay offline. Build the separate development target with `cargo build --locked --release --features local-proxy`. It uses the same local catalogs and preferences; close other copies first. The window title identifies this build. **Do not use it on a shared computer:** any local process or user can use the listening port without authentication.

1. Save and select a trusted basic Hysteria2 or TLS-enabled HTTP node. Certificate verification is mandatory. Start Mihomo in **Settings → General** if stopped. This alone never opens a proxy.
2. In **Settings → Windows**, leave **Local port** blank for automatic selection or enter a fixed port (1024–65535). Choose **Review proxy**, check the node and port, then **Start proxy** or **Cancel**. Starting resolves the node, not the target website. A successful bind remembers your choice, not the temporary port number. If the port is unavailable, choose another or clear the field and review again. Velora never silently switches ports. Listening does not prove node connectivity.
3. Set just your test application's HTTP proxy to the displayed `127.0.0.1` and port. Use CONNECT to port 443 or a bodyless HTTP/1.1 GET or HEAD to port 80. Ordinary HTTP is **not encrypted between the node and website**. Use only public, non-sensitive URLs. Cookies and authentication headers are not forwarded for ordinary HTTP. The provider can see destination names. No SOCKS, UDP, system proxy, TUN or direct fallback. Charts and logs remain samples.
4. Clear the test application's proxy before stopping: another program could later use that address. Use **Stop proxy** in Settings or the tray. A different catalog, node or selected node parameters, stopping the core or exiting ends the session. Hiding the window does not. Forwarding never starts automatically. See [supported parameters and limits](docs/core-integration.md#manual-forwarding-development-target).

**Check Google** is optional while listening. Only a click sends one HTTPS `GET /generate_204` request to `www.google.com` through the selected node. The node sees the destination and Google sees the exit address. No cookies, redirect following, automatic retry or direct fallback. Only a verified TLS connection and a **204 No Content** response count as success. A login page or redirect does not. The last result is for that request only, not a speed test or proof that your app is configured correctly. Stopping clears it.

Right-click the tray icon to see the check status, **Cancel check** without stopping the proxy, or open **Local proxy settings**. The shortcut is hidden during catalog edits, transfers and reviews. Opening settings never starts a proxy or a check. Before installing an update, clear the test application's proxy and stop the listener. A ready download stays available until you confirm installation or dismiss it.

While listening, choose **Proxy preview** to see the proposed Windows change for the actual bound port. This is a **read-only explanation**, not a check of your current settings. It does not read or change Windows proxy settings. Choose **Back** to keep using the local proxy. Do not set this limited listener as your system proxy. Enable and restore are being tested with simulated settings only.

### Updates

Go to **Settings → Updates** to view the app and embedded core versions. **Check for updates** contacts the official GitHub Releases API. Checks on launch and preview releases are separate opt-ins. Enable **Include preview releases** to see published previews; drafts never appear. Older builds without this page need a [manual download](https://github.com/VincentLiu1999/Velora/releases) first.

Choose **Download update**, then **Install and restart** to replace the portable app and its embedded core together. Velora checks the Windows x64 image, GitHub asset digests and SHA-256 manifest. These checks do not authenticate an unsigned publisher. Only update in a writable, trusted folder. Close other instances first. A backup remains in `.velora-update-*/previous.exe` beside the app. See the [update and recovery guide](docs/automation.md).

### Build on Windows

Install PowerShell 7.4 or newer (`pwsh`), Rustup with the x64 MSVC host, Visual Studio 2022 Build Tools with the MSVC v143 x64/x86 tools, and a Windows SDK. Rustup selects the pinned toolchain. After setting up Go and LLVM-MinGW as described below, run these commands from the repository root:

```powershell
cargo build --locked --release
.\target\release\velora.exe
```

For the default build, add [Go 1.26.12](https://go.dev/dl/) and the `bin` directory of [LLVM-MinGW 20261215 UCRT x64](https://github.com/mstorsjo/llvm-mingw/releases/tag/20261215) to `PATH` first. The first build needs crates.io and the Go module proxy and checksum database. Cargo builds the static core from source and embeds the artwork and translation catalog. No Go installation or web runtime is needed to run Velora. For the UI-only preview without Go, use `cargo build --locked --release --no-default-features`; Settings will show **Unavailable**.

### Verify a change

```powershell
./scripts/ci.ps1
```

This runs formatting checks, Go vet and tests, strict Clippy and tests in both Rust configurations, a locked release build and automation fixtures. Go checks and Cargo use an isolated, [filtered source tree](compliance/go/REVIEW.md), not the unmodified upstream module graph. For a release attachment, follow `BUILD-OFFLINE.md` inside the source ZIP instead.

English messages live in the Slint components under `ui/`. Update `translations/zh-CN/LC_MESSAGES/velora.po` alongside any copy change. The catalog test checks single-line messages across all components. Verify both languages and themes, then reopen the app to check persistence.

### Automation

[Windows CI](.github/workflows/ci.yml) checks pushes and pull requests. The [daily Mihomo check](.github/workflows/mihomo.yml) proposes verified stable updates for review; it never merges them. Increasing the app version on `main` triggers a [preview draft](.github/workflows/release.yml) with a Windows executable, vendored source, licenses and checksums. A maintainer reviews and publishes it manually. [Public verification](.github/workflows/verify-release.yml) then checks the downloads. See [workflow permissions and release instructions](docs/automation.md).

### License

Copyright © 2026 Velora contributors. You may redistribute and modify Velora under the [GNU General Public License, version 3 only](LICENSE) (`GPL-3.0-only`). Velora comes without warranty, to the extent permitted by law. Third-party components retain their own licenses. See [third-party notices](THIRD_PARTY_NOTICES.md).

### Roadmap

**Preview:** v0.4.0 adds encrypted catalogs, subscription updates, persistent node selection and rollback to the offline core in [v0.3.0](https://github.com/VincentLiu1999/Velora/releases/tag/v0.3.0). See the [changelog](CHANGELOG.md) for details. Future milestones are plans, not release dates.

#### v0.3.0 — Core integration review and validation

The Windows x64 preview links Mihomo into Velora. See the [dependency, corresponding source and release checks](docs/core-integration.md).

1. **Review licensing.** Record the exact component versions, applicable licenses, redistribution terms and any source or notice requirements. Resolve open questions before packaging.
2. **Define user controls.** Specify what runs, what data it can access and what happens on exit. Support automatic startup with Velora and manual controls. Keep Windows proxy settings unchanged in this milestone.
3. **Design status and errors.** Separate sample data from verified status. Cover unavailable, stopped, starting, running and failed states in both languages. Never present an unavailable measurement as zero.
4. **Validate on an approved test system.** Check clean startup, repeated start and stop, invalid configuration, unexpected termination and app exit. If policy blocks execution, stop and report the reason without retrying automatically.

**Acceptance:** Licensing and architecture decisions are documented. Tests demonstrate accurate status, responsive controls, resource cleanup and unchanged Windows proxy settings. UI simulations alone do not qualify for release.

#### Planned milestones after v0.4.0

| Version | Steps in order | Acceptance check |
| --- | --- | --- |
| v0.5.0 · Windows and tray | Add tray controls, explain the proposed proxy change, then offer explicit enable, disable and restore actions. | Cancel leaves Windows unchanged. Restore preserves unrelated changes made by other apps. |
| v0.6.0 · Live activity | Distinguish live and sample views, display rates and totals, then add bounded connection and log histories. | Compare against known byte counts. Check disconnects, filter results, history limits and redaction of private data. |
| v0.7.0 · Rules and configuration | Add validation, preview changes, then allow users to apply or revert them. | Invalid edits identify the problem without replacing working settings. Revert restores the previous configuration. |
| v0.8.0 · Advanced network settings | Review each proposed option, show its impact and compatibility, then add opt-in controls and reset behavior. | Unsupported options explain why they are unavailable. Reset restores only settings owned by Velora. |
| v0.9.0 · Performance and stability | Establish a release-build baseline, measure startup, idle CPU and memory, then run extended sessions and recovery tests. | Publish the test conditions and before/after measurements. Investigate regressions and unbounded growth. |
| v1.0.0 · Stable release | Freeze scope, test fresh installs, upgrades and rollback, then finish security, licensing and documentation reviews. | Windows 10 and 11 x64 pass the release checklist. No release-blocking defects remain; known limitations are documented. |

#### Release checklist for each milestone

1. Run the build and verification commands above. Check keyboard navigation, minimum window size, both languages, both themes and saved preferences.
2. Update the version and bilingual changelog. Review the diff for private data, commit and verify the exact revision on the remote.
3. Build the Windows x64 executable with local source paths remapped. Test that artifact, check for embedded local paths, record signing status and generate SHA-256 checksums.
4. Prepare a bilingual draft with the GPL text, applicable third-party notices and a link to the complete Corresponding Source for that exact binary. Verify the attachments and source access before publication.
5. Publish under a new tag, then check the tag target and the downloaded executable's checksum. Mark preview builds as pre-releases.

## 简体中文

Velora 是一款使用 Rust 和 Slint 构建的 Windows x64 原生桌面客户端。**[0.4.0](https://github.com/VincentLiu1999/Velora/releases/tag/v0.4.0) 是未签名的订阅与节点目录预览版**。内嵌 Mihomo 会话仍离线运行，不代理流量，也不更改 Windows 系统代理。本预览版尚未在 Windows 10 上验证。

使用默认构建进入「订阅 → 导入链接」，粘贴可信的 Clash/Mihomo HTTPS 订阅，点击「获取预览」，核对节点后选择「保存目录」或「取消」。通过「立即更新」手动检查已保存的订阅。「更换链接」可预览新订阅，也可用「导入 YAML」读取本地文件。两种方式均要求含内联 `proxies` 列表的 UTF-8 YAML（不超过 1 MiB、512 个节点）。不支持 Base64 分享列表或仅含远程提供者的配置。

仅在你主动请求或按你启用的计划直连服务商。请使用不含用户信息或片段的公网 HTTPS 链接，不支持跨源跳转。订阅链接相当于密码，不要在截图或问题报告中包含它。确认后，链接、节点选择和所有内联节点字段（**含凭据**）将用当前 Windows 账户加密，保存在 `%LOCALAPPDATA%\Velora\catalog-v1.dat`。名称会显示在屏幕上，不保存响应原文或其他顶层配置。不会启用配置，也不测试节点。

如果之前只保存了节点名称和类型，请点击「立即更新」或重新导入本地文件。「补全参数」表示没有旧参数可供比较。确认保存后才会写入参数，取消则保留旧目录。之后的预览会标记服务器、凭据和嵌套选项的变化，不显示具体值。旧开发版无法打开含参数的快照。

通过「新增订阅链接」或「新增 YAML」最多可保存 8 份目录。「更换链接」和「替换 YAML」则会替换当前来源。重命名或切换目录不会丢失各自的节点选择和回退记录。「删除」经确认后只移除当前目录的两版记录。已有的单目录可直接打开，无需下载。保存为新格式后，旧开发版无法读取。

- **用量和到期时间**来自服务商的 `Subscription-Userinfo` 响应头，不是本地统计。用量为上传与下载之和，采用十进制单位。到期时间以 UTC 显示，信息缺失时显示未知。仅更新这些数字不会占用回退记录。
- **自动更新**按链接单独设置，默认关闭。可选择在启动时、运行期间每隔 1、6、12 或 24 小时更新，也可以同时开启。已获授权的非当前订阅也能更新。符合条件的变更会自动保存；遇到节点移除、缺少旧参数或兼容性警告时需点「立即更新」手动核对。失败或取消会保留原目录。
- **Mihomo 离线检查**使用内嵌版本的选项类型，检查内联节点、静态引用及部分配置字段。「部分检查」表示有未检查的配置段或选项。它不等同于完整验证或连通性测试。
- 「节点」与「概览」共享选择。更新时优先保留同名节点，否则选择首项。「恢复上一版」可恢复上一次的来源、参数和节点选择。恢复或更换来源后，该目录的自动更新会关闭。详见[限制与恢复说明](docs/core-integration.md#local-catalog)。

### 导入目录前体验示例页面

1. 在「概览」中切换 1 分钟和 5 分钟流量图，或点击摘要卡片。所有数值和事件均为示例，并非实测结果。
2. 在「订阅」中选择 Aurora 或 Horizon，进入「节点」选择城市，返回「概览」查看结果。切换订阅时会选中新列表的第一个节点。
3. 在「连接」中按协议筛选，在「日志」中按级别筛选。筛选条件和示例选择会在关闭应用时重置。可用 Tab 移动焦点，按回车键或空格键操作。
4. 在「设置」的「显示语言」中选择「跟随系统」、English 或「简体中文」。跟随系统时，中文区域使用简体中文，其他区域使用英文。「外观」支持跟随系统、浅色和深色。更改即时生效，两项偏好保存在 `%LOCALAPPDATA%\Velora\preferences.ini`。两行均选「跟随系统」即可恢复默认值。

预览版中的示例速率和累计流量采用国际单位制十进制前缀。上传和下载分别选择单位：1,000 B/s = 1 kB/s，1,000 kB/s = 1 MB/s，1,000 MB/s = 1 GB/s。图表仍是示例数据，并非实时流量。

**「设置 → 常规 → Mihomo 内核」**提供两个独立的开关。首次使用或从不含这些选项的旧版本升级时，两项均默认开启，与语言和外观偏好一起保存。

- **随应用启动内核**：打开 Velora 时自动启动一次内嵌的 Mihomo v1.19.36，不是 Windows 开机自启。开关变更在下次打开应用时生效。当前会话可用「启动内核」或「停止内核」手动控制。手动停止或启动失败后不会自动重试。
- **自动开启系统代理**：当前仅记录选择。离线版没有流量监听端口，且配置会拒绝全部流量，因此不会更改 Windows 代理设置。内核运行中不代表正在代理流量。示例节点和图表与内核运行相互独立。

### Windows 托盘（仅限开发版）

单击托盘图标可显示 Velora。右键菜单提供「隐藏到托盘」、离线内核当前状态、可用的内核操作和「退出 Velora」。菜单不显示订阅或节点名称。隐藏窗口后，当前会话和已开启的订阅更新计划继续运行，不会开启代理。

默认关闭窗口会退出应用。若要保持后台运行，请开启「设置 → Windows → 关闭窗口时隐藏到托盘」。托盘注册失败时，关闭窗口仍会退出。无论此选项是否开启，都可以通过托盘或 Windows 设置页中的「退出 Velora」完全退出。

### 手动本地代理（仅限独立开发构建）

已发布的预览版和常规构建仍保持离线。使用 `cargo build --locked --release --features local-proxy` 单独构建代理开发版。它沿用同一份本地目录和偏好，请先退出其他实例。窗口标题会标明开发版。**请勿在多人共用的电脑上使用**：本机其他进程和用户都可以免认证使用监听端口。

1. 保存并选择可信的基础 Hysteria2 或已开启 TLS 的 HTTP 节点。必须验证证书。若内核未运行，在「设置 → 常规」启动 Mihomo。单独启动内核不会开放代理端口。
2. 进入「设置 → Windows」，将「本地端口」留空以自动分配，或填写固定端口（1024–65535）。点击「核对代理设置」，确认节点和端口后选择「启动代理」或「取消」。启动时会解析节点地址，不在本机解析目标网站域名。监听成功后记住选择，不会将临时端口号保存为固定值。若端口不可用，请更换或清空后重新核对，程序不会自行换端口。监听成功不代表节点可用。
3. 仅在测试应用中将 HTTP 代理设为页面显示的 `127.0.0.1` 和端口。支持发往 443 端口的 CONNECT 隧道，或发往 80 端口、不带请求体的 HTTP/1.1 GET 和 HEAD。普通 HTTP **从节点到网站之间不加密**，请仅使用不含敏感信息的公开网址；普通 HTTP 不转发 Cookie 和认证头。节点服务商可以看到目标域名。不支持 SOCKS、UDP、系统代理或 TUN，失败时不回退直连。图表和日志仍为示例。
4. 停止前先清除测试应用中的代理设置，避免之后其他程序占用相同地址。通过设置页或托盘选择「停止代理」。切换目录或节点、选中节点参数改变、停止内核或退出程序都会结束会话，隐藏窗口则不会。转发不会自动启动。详见[支持的参数和限制](docs/core-integration.md#manual-forwarding-development-target)。

监听期间可选「检查 Google」。只有手动点击才会通过所选节点向 `www.google.com` 发送一次 HTTPS `GET /generate_204` 请求。节点可见目标域名，Google 可见出口地址。不发送 Cookie，不跟随重定向，不自动重试，也不回退直连。只有 TLS 验证通过并收到 **204 No Content** 响应才算成功，登录页面或重定向不算通过。结果仅代表上一次请求，不是测速，也不能证明测试应用的代理设置正确。停止代理后结果清空。

右键点击托盘图标，可查看检查状态、选择「取消检查」而不停止代理，或打开「本地代理设置」。编辑、传输或核对目录时会隐藏设置快捷入口。打开设置不会启动代理或发起检查。安装更新前，请先清除测试应用的代理设置并停止监听。已下载的更新会保留，等你确认安装或取消。

监听期间，点击「预览系统代理」可查看按实际端口拟定的 Windows 变更。这是**只读说明**，不会读取或修改 Windows 代理设置，也不代表当前系统状态。点击「返回」可继续使用本地代理。当前监听器支持的请求有限，请勿将其设为系统代理。启用和恢复流程目前仅使用模拟设置测试。

### 版本更新

进入「设置 → 版本更新」查看应用及内嵌内核版本。点击「检查更新」会访问 GitHub 官方发布接口。启动时检查和包含预发布版本是两个独立选项，默认关闭。要接收已发布的预览版，请开启「包含预发布版本」。草稿不会出现在客户端。没有此页面的旧版本需先[手动下载新版](https://github.com/VincentLiu1999/Velora/releases)。

选择「下载更新」，再确认「安装并重启」，即可一并替换便携版应用和内嵌内核。Velora 会检查 Windows x64 程序格式、GitHub 附件摘要及 SHA-256 清单。校验不能证明未签名程序的发布者身份。请先关闭其他实例，只在可信且可写的目录中更新。原程序保留在应用同目录下的 `.velora-update-*/previous.exe`。详见[更新与恢复指南](docs/automation.md)。

### 在 Windows 上构建

安装 PowerShell 7.4 或更高版本（`pwsh`）、默认使用 x64 MSVC 的 Rustup、包含 MSVC v143 x64/x86 工具的 Visual Studio 2022 Build Tools 和 Windows SDK。Rustup 会自动选择项目固定的工具链。按下文配置 Go 和 LLVM-MinGW 后，在仓库根目录执行：

```powershell
cargo build --locked --release
.\target\release\velora.exe
```

默认构建还需先把 [Go 1.26.12](https://go.dev/dl/) 和 [LLVM-MinGW 20261215 UCRT x64](https://github.com/mstorsjo/llvm-mingw/releases/tag/20261215) 的 `bin` 目录加入 `PATH`。首次构建需要访问 crates.io、Go 模块代理和校验数据库。Cargo 会从源码构建静态内核，并内嵌插图和翻译资源。运行 Velora 无需安装 Go 或浏览器运行时。如需不依赖 Go 的纯界面预览版，可执行 `cargo build --locked --release --no-default-features`，此时设置页显示「不可用」。

### 验证变更

```powershell
./scripts/ci.ps1
```

此命令执行格式检查、Go 静态检查和测试、两种 Rust 配置下的严格 Clippy 检查和测试、锁定依赖的发布构建以及自动化脚本测试。Go 检查与 Cargo 构建都使用隔离的[筛选后源码](compliance/go/REVIEW.md)，而非未经修改的上游模块。使用发布附件重建时，请改按源码压缩包内的 `BUILD-OFFLINE.md` 操作。

英文源文案位于 `ui/` 下的 Slint 组件中。修改时同步更新 `translations/zh-CN/LC_MESSAGES/velora.po`。翻译测试会检查所有组件中的单行文案。请验证两种语言和主题，然后重新打开应用，确认偏好已保存。

### 自动化

[Windows CI](.github/workflows/ci.yml) 检查推送及拉取请求。[Mihomo 每日检查](.github/workflows/mihomo.yml) 对稳定版更新进行验证并提出合并申请，不自动合并。在 `main` 分支提高应用版本号会触发[预发布草稿构建](.github/workflows/release.yml)，附带 Windows 程序、含依赖的源码、许可证和校验清单。维护者审核后手动发布，随后[自动核对公开下载](.github/workflows/verify-release.yml)。详见[工作流权限与发布指南](docs/automation.md)。

### 开源许可

版权所有 © 2026 Velora 贡献者。你可以依照 [GNU 通用公共许可证（仅第 3 版）](LICENSE)（`GPL-3.0-only`）再分发和修改 Velora。在法律允许的范围内，Velora 不提供任何担保。第三方组件保留各自的许可条款，详见[第三方许可声明](THIRD_PARTY_NOTICES.md)。

### 开发路线

**预览版：** v0.4.0 在 [v0.3.0](https://github.com/VincentLiu1999/Velora/releases/tag/v0.3.0) 的离线内核基础上增加加密目录、订阅更新、节点选择持久化和回退。详见[更新日志](CHANGELOG.md)。后续版本均为计划，不承诺发布日期。

#### v0.3.0 — 内核集成评估与验证

Windows x64 预览版已将 Mihomo 直接链接到 Velora 进程中。详见[依赖许可、对应源码及发布检查](docs/core-integration.md)。

1. **核对许可。** 记录各组件的确切版本、适用许可证、再分发条款，以及源码提供和版权声明要求。打包前解决未决问题。
2. **明确用户控制范围。** 说明将运行哪些组件、可访问哪些数据、退出后如何处理。支持随应用自动启动内核和手动启停。本阶段不更改 Windows 系统代理设置。
3. **设计状态和错误提示。** 将示例数据与已验证的运行状态分开。中英文界面均覆盖不可用、已停止、启动中、运行中和失败状态。无法取得的测量值不能显示为零。
4. **在获准的测试环境中验证。** 依次检查首次启动、重复启停、无效配置、意外终止和应用退出。若设备策略阻止运行，停止操作并说明原因，不自动重试。

**验收标准：** 许可和架构决策有记录，实测状态准确、控件响应正常、退出后资源已释放，且 Windows 系统代理设置保持不变。仅通过模拟界面测试不能发布本阶段版本。

#### v0.4.0 之后的计划

| 版本 | 开发步骤（按顺序） | 验收标准 |
| --- | --- | --- |
| v0.5.0 · Windows 与托盘 | 添加托盘控件，说明拟修改的代理设置，再提供明确的启用、停用和恢复操作。 | 取消操作不改变系统设置；恢复时保留其他应用所做的无关更改。 |
| v0.6.0 · 实时活动 | 区分实时和示例视图，展示速率与累计流量，再为连接和日志历史设置容量上限。 | 用已知字节数核对结果，验证断连、筛选、历史容量上限和隐私数据脱敏。 |
| v0.7.0 · 规则与配置 | 增加校验和变更预览，再支持应用或撤销更改。 | 无效编辑会明确指出问题，不覆盖可用设置；撤销可恢复上一份配置。 |
| v0.8.0 · 高级网络设置 | 逐项评估候选功能，说明影响和兼容性，再提供手动启用及重置选项。 | 不支持的选项说明原因；重置只恢复由 Velora 管理的设置。 |
| v0.9.0 · 性能与稳定性 | 建立发布构建基线，测量启动耗时、空闲 CPU 和内存占用，再进行长时间运行和故障恢复测试。 | 公布测试条件及优化前后数据，排查性能回退与资源持续增长。 |
| v1.0.0 · 稳定版 | 冻结功能范围，验证全新安装、升级和回滚，完成安全、许可和文档审查。 | Windows 10 和 11 x64 均通过发布检查，不存在阻碍发布的缺陷，并已记录已知限制。 |

#### 每个里程碑的发布检查

1. 执行上文构建与验证命令，检查键盘导航、最小窗口、中英文、深浅色主题和偏好保存。
2. 更新版本号和双语更新日志。审查差异并排除私有数据，提交后核对远端的完整提交编号。
3. 映射本机源码路径后构建 Windows x64 程序。实测待发布程序，检查是否残留本机路径，记录签名状态并生成 SHA-256 校验清单。
4. 编写双语发布草稿，提供 GPL 正文、适用的第三方许可声明，以及该二进制程序完整对应源码的链接。发布前核对附件并确认源码可访问。
5. 使用新标签发布，再检查标签指向及回下载程序的校验值。预览版本标记为预发布版。
