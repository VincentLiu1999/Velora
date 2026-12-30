$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
Set-StrictMode -Version Latest
. "$PSScriptRoot/release-assets.ps1"
function Get-AppVersion([string]$Revision) {
    if ($Revision -cnotmatch '\A[0-9a-f]{40}\z' -or $Revision -match '^0+$') { throw 'Missing base revision' }
    $manifest = (git show "${Revision}:Cargo.toml") -join "`n"
    $section = [regex]::Match($manifest, '(?ms)^\[package\]\s*\n(.*?)(?:^\[|\z)').Groups[1].Value
    $version = [regex]::Match($section, '(?m)^version\s*=\s*"([^"]+)"').Groups[1].Value
    $null = Get-ReleaseNames $version
    $version
}
$current = Get-AppVersion $env:GITHUB_SHA
$previous = if ($env:GITHUB_EVENT_NAME -eq 'push') { Get-AppVersion $env:BEFORE }
if ($previous -and $previous -eq $current) { Write-Host 'No application version change.'; return }
if ($previous -and [version]$current -lt [version]$previous) { throw 'Version decreased' }
if ($env:CREATE_DRAFT -eq 'true' -and (git tag --list "v$current")) { throw 'Never reuse an existing release tag' }
"version=$current" | Add-Content -LiteralPath $env:GITHUB_OUTPUT
