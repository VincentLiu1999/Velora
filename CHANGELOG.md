# Changelog / 更新日志

## Unreleased / 尚未发布

### English

- In the local proxy development build, check Google through the active node on demand. Require a verified HTTPS 204 response. Distinguish timeouts, connection failures, target TLS failures and unexpected responses.
- Open local proxy settings, see the last result or cancel a check from the tray. Revoke forwarding before stopping the core or exiting. Require the local proxy to stop before installing updates.
- Support date-based cache checks and conditional range reads for ordinary HTTP. Accept a single zero content length on GET/HEAD requests and discard bounded HTTP 103 Early Hints.
- Preview the proposed Windows manual proxy change for the active local port in the development build. The preview does not read or change Windows proxy settings. Test conditional restoration with simulated settings and protected temporary files only.
- Allow bodyless HTTP/1.1 GET and HEAD on port 80 in the local proxy development build. Remember automatic or fixed loopback port selection after a successful start. Report unavailable ports without switching silently.
- Add a separate `local-proxy` development target for manually confirmed HTTP CONNECT to port 443 via one basic Hysteria2 or HTTPS proxy node. Do not change Windows settings, start automatically or include forwarding in preview builds.
- Show or hide Velora, check the offline core state, start or stop it when available, and exit from the Windows tray. Closing the window still exits by default. Opt into background operation in Settings → Windows.

### 简体中文

- 本地代理开发版可手动通过当前节点检查 Google 连通性。只有通过 HTTPS 验证并收到 204 响应才算成功。区分超时、连接失败、目标 TLS 握手失败和响应异常。
- 可从托盘打开本地代理设置、查看上次结果或取消检查。停止内核或退出前先撤销转发，安装更新前须先停止本地代理。
- 普通 HTTP 支持基于日期的缓存检查和有条件的分段读取。GET/HEAD 请求允许单个零长度声明，有限度地接收并丢弃 HTTP 103 早期提示。
- 开发版可按实际监听端口预览拟议的 Windows 手动代理变更，不读取或修改系统代理设置。仅在模拟设置和加密临时文件中测试有条件的恢复流程。
- 本地代理开发版支持发往 80 端口、无请求体的 HTTP/1.1 GET 和 HEAD。启动成功后记住自动分配或固定的回环端口选择。端口不可用时提示，不会自行更换。
- 新增独立的 `local-proxy` 开发构建，手动确认后可通过一个基础 Hysteria2 或 HTTPS 代理节点转发至 443 端口的 HTTP CONNECT 请求。不修改 Windows 设置，不自动启动转发，预览构建不包含该功能。
- 可通过 Windows 托盘显示或隐藏 Velora、查看离线内核状态、在可用时启停内核或退出应用。默认关闭窗口仍会退出，可在「设置 → Windows」中选择关闭后留在后台运行。

## 0.4.0 — Subscription and node catalog preview / 订阅与节点目录预览版

### English

- Ship an unsigned Windows x64 preview with corresponding source, licenses and checksums. The embedded core stays offline; no traffic is forwarded or Windows proxy settings changed. Windows 10 is unverified.
- Manage up to eight encrypted subscriptions or local catalogs, each with its own selection, name and rollback point. Read existing single catalogs without fetching them. Older development builds cannot open the new collection format.
- Show provider-reported usage and UTC expiry. Support opt-in startup and interval updates, leaving removals, legacy upgrades and warnings for manual review.
- Check selected Mihomo options, references and rule fields offline during preview. Do not activate configurations or test connections.
- Encrypt inline node settings, including credentials, after confirmation. Detect parameter-only changes, upgrade older catalogs on request and restore the previous settings with the selection.
- Import a Clash/Mihomo YAML subscription over HTTPS and update it manually. Preview changes before saving the encrypted link; cancel or restore the previous source and selection without activating the configuration.
- Preview local YAML node names and types, confirm changes, select a node across pages and restore the previous catalog. Protect both snapshots with Windows user encryption. The offline core does not use imported data.

### 简体中文

- 发布未签名的 Windows x64 预览版，并提供对应源码、许可证和校验清单。内嵌内核仍离线运行，不转发流量或修改 Windows 代理设置。尚未验证 Windows 10。
- 最多管理 8 份加密订阅或本地目录，分别保存选择、名称和回退记录。读取已有单目录无需下载。旧开发版无法打开新版集合格式。
- 显示服务商提供的流量用量和 UTC 到期时间。可单独开启启动更新及定时更新，节点移除、旧版补全和兼容性警告留待手动核对。
- 预览时离线检查部分 Mihomo 选项、引用和规则字段，不启用配置或测试连接。
- 确认后加密保存内联节点参数（含凭据），识别仅参数发生变化的节点。旧目录可手动补全参数，回退时一并恢复参数与节点选择。
- 支持通过 HTTPS 导入 Clash/Mihomo YAML 订阅并手动更新。保存加密链接前可预览变更，支持取消或恢复上一版来源及选择，不启用订阅配置。
- 预览本地 YAML 节点名称和类型，确认变更，跨页面选择节点并可恢复上一版目录。两版目录均使用 Windows 用户账户加密。离线内核不使用导入的数据。

## 0.3.0 — Embedded core preview / 内嵌内核预览版

### English

- Ship an unsigned Windows x64 preview with the corresponding source, license inventory and upstream notices. This is an offline core validation build, not a traffic proxy.
- Check Windows builds on pushes and pull requests. Propose stable Mihomo upgrades after validation and derive the displayed core version from the Go module pin.
- Build preview drafts with source, notices and checksums on app version bumps. Verify public downloads after manual publication.
- Add Settings → Updates with optional startup and preview checks, verified downloads, confirmed portable installation and a recovery copy.
- License Velora under GNU GPL version 3 only (`GPL-3.0-only`) and document third-party notices and source distribution requirements.
- Select decimal units independently for download and upload rates. Use the same 1,000-based scale for connection totals and subscription usage.
- Statically link Mihomo v1.19.36 on Windows x64. Start and stop an offline validation session in Settings without routing traffic or changing Windows proxy settings. Keep a UI-only build option.
- Start Mihomo when Velora opens by default. Save independent, default-on core startup and automatic system proxy preferences. The offline preview stores the proxy choice without applying it.

### 简体中文

- 提供未签名的 Windows x64 预览版、对应源码、许可清单和上游声明。本版只验证离线内核，不代理流量。
- 推送或创建拉取请求时检查 Windows 构建。验证 Mihomo 稳定版更新后提出合并申请，内核版本显示以 Go 模块固定版本为准。
- 提高应用版本号时生成含源码、许可声明及校验清单的预发布草稿，人工发布后验证公开下载。
- 新增「设置 → 版本更新」，支持可选的启动检查和预发布渠道、下载校验、确认后安装便携版及保留恢复副本。
- Velora 采用 GNU GPL 仅第 3 版（`GPL-3.0-only`），补充第三方许可声明和源码分发要求。
- 上传和下载速率分别自动选择十进制单位。连接累计流量和订阅用量统一采用 1,000 进制。
- Windows x64 默认静态链接 Mihomo v1.19.36。在设置页手动启停离线验证会话，不转发流量、不修改 Windows 系统代理。保留纯界面构建选项。
- 打开 Velora 时默认启动 Mihomo。新增「随应用启动内核」和「自动开启系统代理」两个独立保存的开关，均默认开启。离线预览版只保存系统代理选择，不实际应用。

## 0.2.0 — Interactive desktop preview / 交互式桌面预览版

### English

- Replaced the welcome screen with six pages and keyboard-accessible navigation.
- Added a sample traffic chart, two subscriptions and eight nodes. The overview follows the selected subscription and node.
- Added protocol filters for connections and severity filters for logs.
- Moved language and appearance to Settings and extended translation checks to all UI components.

Only language and appearance persist. The preview uses local examples and does not monitor or route traffic.

### 简体中文

- 将欢迎页扩展为六个页面，支持键盘导航。
- 新增示例流量图、两个示例订阅和八个节点，概览会同步显示所选订阅和节点。
- 连接页支持按协议筛选，日志页支持按级别筛选。
- 将语言和外观选项移至设置页，翻译检查覆盖全部界面组件。

仅保存语言和外观偏好。预览版使用本地示例，不监测或代理网络流量。

## 0.1.0 — Desktop preview / 桌面预览版

### English

- Added a native Windows x64 preview with a custom Velora mark and landscape illustration.
- Added English and Simplified Chinese with automatic locale detection and live switching.
- Added system, light and dark appearance options and local preference storage.
- Added tests for language selection, preference handling and translation coverage.

This build does not include a proxy core or change network settings.

### 简体中文

- 新增 Windows x64 原生预览窗口、Velora 标志及山景插图。
- 支持英文和简体中文，自动识别系统语言并可即时切换。
- 支持跟随系统、浅色和深色外观，并在本机保存偏好设置。
- 新增语言选择、偏好设置和翻译覆盖率测试。

此版本不包含代理内核，不更改网络设置。
