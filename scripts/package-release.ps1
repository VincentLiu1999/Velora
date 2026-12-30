[CmdletBinding()]
param([Parameter(Mandatory)][string]$Version, [Parameter(Mandatory)][string]$OutputDirectory)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
Set-StrictMode -Version Latest
. "$PSScriptRoot/release-assets.ps1"
$names = @(Get-ReleaseNames $Version)
$destination = [IO.Path]::GetFullPath($OutputDirectory)
if (Test-Path -LiteralPath $destination) { throw 'Choose a fresh output directory' }
if (git status --porcelain) { throw 'Use a clean checkout' }
$commit = git rev-parse HEAD
$manifest = cargo metadata --no-deps --locked --format-version 1 | ConvertFrom-Json -AsHashtable
if ($manifest.packages[0].version -cne $Version -or $manifest.packages[0].license -cne 'GPL-3.0-only') { throw 'Unexpected package metadata' }

# Pass flags without shell splitting, even when the checkout contains spaces.
$root = (Get-Location).Path
$cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $env:USERPROFILE '.cargo' }
$flags = @("--remap-path-prefix=$root=/velora", "--remap-path-prefix=$cargoHome=/cargo", "--remap-path-prefix=$env:USERPROFILE=/user")
if ($env:RUSTUP_HOME) { $flags += "--remap-path-prefix=$env:RUSTUP_HOME=/rustup" }
$env:CARGO_ENCODED_RUSTFLAGS = $flags -join [char]31
& "$PSScriptRoot/ci.ps1"
if ($LASTEXITCODE) { throw 'Release checks failed' }
$exe = (Resolve-Path 'target/release/velora.exe').Path
$bytes = [IO.File]::ReadAllBytes($exe)
foreach ($encoding in [Text.Encoding]::ASCII, [Text.Encoding]::Unicode) {
    $text = $encoding.GetString($bytes).Replace('\', '/')
    foreach ($path in @($root, $env:USERPROFILE, $cargoHome, $env:RUSTUP_HOME, $env:RUNNER_TEMP) | Where-Object { $_ }) {
        if ($text.Contains($path.Replace('\','/'), [StringComparison]::OrdinalIgnoreCase)) { throw 'Local build path found in binary' }
    }
}
$text = $bytes = $null
$signature = Get-AuthenticodeSignature -LiteralPath $exe
if ($signature.Status -ne 'NotSigned') { throw 'Unexpected signing status; review the release notes' }
$module = go version -m $exe
if (!($module -match 'dep\s+github.com/metacubex/mihomo\s+v[0-9]+\.[0-9]+\.[0-9]+\s')) { throw 'Missing embedded core' }
if ($module -match 'dep\s+github.com/(rasky/go-lzo|easytier/easytier/easytier-go|metacubex/(naiveproxy-go|zerotier-go))\s') {
    throw 'Excluded Go component linked into release binary'
}
$review = (Get-Content -Raw -LiteralPath 'compliance/go/modules.json' | ConvertFrom-Json).modules
$linked = @($module | ForEach-Object { if ($_ -match '^\s*dep\s+(\S+)\s+(\S+)') { "$($Matches[1])@$($Matches[2])" } })
$expected = @($review | Where-Object scope -eq 'windows' | ForEach-Object { "$($_.name)@$($_.version)" })
if (Compare-Object $expected $linked) { throw 'Recheck linked Windows Go dependency versions' }
if ((git rev-parse HEAD) -cne $commit -or (git status --porcelain)) { throw 'Build modified the checkout' }
& "$PSScriptRoot/package-source.ps1" -Version $Version -OutputDirectory $destination
if ($LASTEXITCODE) { throw 'Source packaging failed' }
Copy-Item -LiteralPath $exe -Destination (Join-Path $destination $names[0])
$lines = @(Get-ReleaseHashes $destination $Version)
[IO.File]::WriteAllText((Join-Path $destination 'SHA256SUMS.txt'), ($lines -join "`n") + "`n")
Assert-ReleaseAssets $destination $Version $commit
