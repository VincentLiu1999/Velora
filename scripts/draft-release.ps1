[CmdletBinding()]
param([Parameter(Mandatory)][string]$Version, [Parameter(Mandatory)][string]$Directory)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
Set-StrictMode -Version Latest
. "$PSScriptRoot/release-assets.ps1"
$repo = 'VincentLiu1999/Velora'
$sha = git rev-parse HEAD
if ($env:GITHUB_REPOSITORY -cne $repo -or $env:GITHUB_REF -cne 'refs/heads/main' -or $env:GITHUB_SHA -cne $sha) { throw 'Expected a trusted main checkout' }
Assert-ReleaseAssets $Directory $Version $sha
$tag = "v$Version"
$existing = @(gh api --paginate "repos/$repo/releases?per_page=100" --jq '.[].tag_name')
if ($existing -contains $tag -or (git tag --list $tag)) { throw 'Tag or draft already exists; inspect it manually' }
$names = @(Get-ReleaseNames $Version) + 'SHA256SUMS.txt'
$assets = @($names | ForEach-Object { Join-Path $Directory $_ })
$description = if ($Version -ceq '0.3.0') {
    @'
### Embedded Mihomo preview / 内嵌内核预览版

Mihomo runs inside Velora for offline validation. It starts with the app by default; use Settings → General to stop it or opt out. The charts and nodes remain examples. **No traffic is forwarded, no subscriptions are fetched and no Windows proxy settings are changed.** App update checks are optional. Windows 10 compatibility has not been verified for this preview.

Includes Juju ratelimit (Copyright 2014 Canonical Ltd.), licensed under LGPLv3 with a static-linking exception. See `compliance/go/NOTICES.md` and `LICENSE` in the licenses ZIP. This software is based in part on the work of the Independent JPEG Group.

Mihomo 在 Velora 进程内运行，仅用于离线验证。默认随应用启动，可在「设置 → 常规」中停止或关闭自动启动。图表与节点仍为示例。**不转发流量、不拉取订阅、不更改 Windows 代理设置。** 应用更新检查为可选功能。本预览版尚未在 Windows 10 上验证。

本版包含 Juju ratelimit（Copyright 2014 Canonical Ltd.），采用附静态链接例外的 LGPLv3 许可。详见许可压缩包内的 `compliance/go/NOTICES.md` 和 `LICENSE`。本软件部分基于 Independent JPEG Group 的工作。
'@
}
$notes = @"
$description

Windows x64 preview · **Unsigned** · GNU GPL v3 only

[Changes](https://github.com/$repo/blob/$sha/CHANGELOG.md) · [Commit $sha](https://github.com/$repo/commit/$sha) · [Build](https://github.com/$repo/actions/runs/$env:GITHUB_RUN_ID)

Download $($names[0]) and check its SHA-256 against SHA256SUMS.txt. The complete source and offline build instructions are in $($names[1]); licenses and notices are in $($names[2]).

Windows x64 预览版 · **未签名** · GNU GPL 仅第 3 版

[更新记录](https://github.com/$repo/blob/$sha/CHANGELOG.md) · [对应提交](https://github.com/$repo/commit/$sha)

下载 $($names[0])，按 SHA256SUMS.txt 核对 SHA-256。完整源码及离线构建说明见 $($names[1])，许可证及第三方声明见 $($names[2])。
"@
# Never publish, edit or overwrite an existing release. A failed upload stays a draft.
gh release create $tag @assets --repo $repo --draft --prerelease --target $sha --title "Velora $tag" --notes $notes
$id = Get-DraftId $repo $tag
# Read the REST asset digests rather than relying on CLI-specific JSON formatting.
$draft = gh api "repos/$repo/releases/$id" | ConvertFrom-Json
if (!$draft.draft -or !$draft.prerelease -or $draft.tag_name -cne $tag -or $draft.target_commitish -cne $sha -or $draft.assets.Count -ne 4) { throw 'Draft identity mismatch' }
foreach ($file in $assets) {
    $match = @($draft.assets | Where-Object name -CEQ ([IO.Path]::GetFileName($file)))
    if ($match.Count -ne 1 -or $match[0].digest -ne ('sha256:' + (Get-FileHash $file).Hash)) { throw 'Draft asset mismatch' }
}
"Draft verified: $($draft.html_url). Review licenses, rebuild from source and confirm in GitHub Releases before publishing." | Add-Content -LiteralPath $env:GITHUB_STEP_SUMMARY
