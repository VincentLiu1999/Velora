# Prepare an isolated module copy for Windows x64. Do not patch the Go cache.
[CmdletBinding()]
param([Parameter(Mandatory)][string] $Directory)

$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
Set-StrictMode -Version Latest

$root = (Resolve-Path -LiteralPath $Directory).Path
$vendor = Join-Path $root 'vendor'
if (![IO.Path]::IsPathFullyQualified($Directory) -or !(Test-Path -LiteralPath (Join-Path $root 'go.mod')) -or
    (go -C $root list -mod=readonly -m) -cne 'velora.local/mihomo') { throw 'Expected an isolated Velora module' }
if ((Test-Path -LiteralPath $vendor) -and (Get-Item -LiteralPath $vendor -Force).LinkType) { throw 'Unexpected vendor link' }
go -C $root mod vendor

# Only edit a freshly generated vendor directory and only these fixed paths.
$excluded = @(
    'github.com/easytier/easytier/easytier-go',
    'github.com/metacubex/naiveproxy-go',
    'github.com/metacubex/zerotier-go',
    'github.com/rasky/go-lzo',
    'github.com/metacubex/mihomo/transport/openvpn',
    'github.com/metacubex/mihomo/component/easytier',
    'github.com/metacubex/mihomo/listener/hysteria2_realm',
    'github.com/metacubex/sing-tun/internal/wintun/memmod'
)
$wintun = 'github.com/metacubex/sing-tun/internal/wintun'
foreach ($path in ($excluded + $wintun)) {
    $expected = [IO.Path]::GetFullPath($path, $vendor)
    $item = Get-Item -LiteralPath $expected -Force
    if (!$item.PSIsContainer -or $item.LinkType -or $item.FullName -cne $expected -or
        !$item.FullName.StartsWith($vendor + [IO.Path]::DirectorySeparatorChar)) { throw 'Unexpected vendored path' }
    [IO.Directory]::Delete($expected, $true)
}
[void][IO.Directory]::CreateDirectory((Join-Path $vendor $wintun))
Copy-Item -LiteralPath "$PSScriptRoot/disabled_windows.go.in" -Destination "$vendor/$wintun/disabled_windows.go"
Copy-Item -LiteralPath "$PSScriptRoot/openvpn.go.in" -Destination "$vendor/github.com/metacubex/mihomo/adapter/outbound/openvpn.go" -Force
Copy-Item -LiteralPath "$PSScriptRoot/hysteria2_realm.go.in" -Destination "$vendor/github.com/metacubex/mihomo/listener/inbound/hysteria2_realm.go" -Force

# Retain explicit requirement headers and replacement metadata for consistency
# with the locked go.mod, but never advertise omitted packages to the compiler.
$list = Join-Path $vendor 'modules.txt'
$pattern = '^(' + (($excluded | ForEach-Object { [regex]::Escape($_) }) -join '|') + ')(/|$)'
$packages = [IO.File]::ReadAllLines($list) -cnotmatch $pattern
[IO.File]::WriteAllText($list, ($packages -join "`n") + "`n")
if (Get-ChildItem -LiteralPath $vendor -File -Recurse -Force | Where-Object Extension -in '.dll','.wasm','.exe','.sys','.syso') {
    throw 'Unreviewed binary in Go vendor tree'
}
$tags = [IO.File]::ReadAllText("$PSScriptRoot/tags.txt").Trim()
go -C $root list -deps -test -mod=vendor "-tags=$tags" ./... | Out-Null
