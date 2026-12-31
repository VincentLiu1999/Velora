# Run only on a disposable export, after cargo vendor --locked --versioned-dirs.
# Preserve package pins and require a new review if the graph or target changes.
#requires -Version 7.4
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string] $Source,
    [Parameter(Mandatory)] $Metadata
)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
Set-StrictMode -Version Latest

$Source = (Resolve-Path -LiteralPath $Source).Path
$vendor = Join-Path $Source 'vendor'
$config = Join-Path $Source '.cargo/offline.toml'
if ((Test-Path -LiteralPath (Join-Path $Source '.git')) -or !(Test-Path -LiteralPath $config) -or
    (Get-Item -LiteralPath $vendor -Force).LinkType -or (Get-Item -LiteralPath $Source -Force).LinkType) {
    throw 'Use only a disposable Git export with an offline vendor configuration.'
}

function Get-Graph {
    $scopes = @{}
    $edges = [ordered]@{ test='normal,build,dev'; build='normal,build'; runtime='normal,no-proc-macro' }
    foreach ($kind in $edges.Keys) {
        foreach ($default in $true,$false) {
            $flags = @()
            if (!$default) { $flags += '--no-default-features' }
            $tree = cargo --config .cargo/offline.toml tree --frozen --target x86_64-pc-windows-msvc `
                --prefix none --format '{p}' --edges $edges[$kind] @flags
            foreach ($entry in $tree) {
                if ($entry -cnotmatch '^([A-Za-z0-9_-]+) v([^ ]+)') { throw 'Unexpected Cargo tree entry.' }
                if ($Matches[1] -cne 'velora') { $scopes["$($Matches[1])-$($Matches[2])"] = $kind }
            }
        }
    }
    $scopes
}

$review = @{}
foreach ($item in (Get-Content -LiteralPath "$PSScriptRoot/graph.json" -Raw | ConvertFrom-Json)) {
    $review.Add("$($item.name)-$($item.version)", $item)
}
$packages = @($Metadata.packages | Where-Object { $_.id -ne $Metadata.resolve.root })
if ($packages.Count -ne $review.Count -or @(Get-ChildItem $vendor -Force).Count -ne $review.Count) {
    throw 'The Cargo package list requires a new Windows license review.'
}

Push-Location -LiteralPath $Source
try {
    $scopes = Get-Graph
    foreach ($crate in $packages) {
        $id = "$($crate.name)-$($crate.version)"
        $item = $review[$id]
        if (!$item -or $item.declared -cne $crate.license -or !$item.selected -or
            $item.scope -cne ($scopes[$id] ?? 'metadata')) {
            throw "Unreviewed license or target change for $id."
        }
        $root = Join-Path $vendor $id
        $checksum = Join-Path $root '.cargo-checksum.json'
        if ((Get-Item -LiteralPath $root -Force).LinkType -or
            [IO.Path]::GetDirectoryName([IO.Path]::GetFullPath($root)) -cne $vendor) { throw 'Invalid vendor folder.' }
        $manifest = Get-Content -LiteralPath $checksum -Raw | ConvertFrom-Json -AsHashtable
        if ($manifest.package -cne $item.checksum) { throw "Unreviewed Cargo archive for $id." }
        # Cargo resolves inactive targets even offline. Preserve normalized manifests
        # and notices, but do not redistribute unrelated SDK bindings or test DLLs.
        # For active crates omit only audited non-Windows/test payloads. In
        # particular, rustls-pki-types/src/data/*.der are compiled identifiers.
        $omit = '^(icon_CLion\.svg|sharedfontique/Inter-VariableFont\.ttf|src/unversioned/transport/testdata/(cert|key)\.pem|(tests|examples)/.*\.(pem|der|ttf|bin|gz|png))$'
        if ($item.scope -ne 'metadata' -and !($manifest.files.Keys -match $omit)) { continue }
        $files = [IO.Directory]::EnumerateFiles($root, '*', [IO.SearchOption]::AllDirectories)
        foreach ($path in @($files)) {
            $relative = [IO.Path]::GetRelativePath($root, $path).Replace('\','/')
            if ($item.scope -eq 'metadata') {
                if ($relative -in 'Cargo.toml', '.cargo-checksum.json' -or
                    $relative -match '(^|/)(licen[cs]es?|copying|copyright|notices?|authors|patents|unlicense|ofl|legal)([-_./ ]|$)' -and
                    $relative -notmatch '\.(rs|h|c|m|cpp)$') { continue }
            } elseif ($relative -notmatch $omit) { continue }
            if (!$path.StartsWith("$root\", [StringComparison]::Ordinal) -or !$manifest.files.Contains($relative)) {
                throw "Unexpected vendored file for $id."
            }
            [IO.File]::Delete($path)
            $manifest.files.Remove($relative)
        }
        if ($item.scope -eq 'metadata') {
            # Older manifests rely on implicit lib discovery. A zero-byte marker is
            # not an implementation. Get-Graph must never select it for compilation.
            [void][IO.Directory]::CreateDirectory((Join-Path $root 'src'))
            [IO.File]::WriteAllBytes((Join-Path $root 'src/lib.rs'), [byte[]]::new(0))
            $manifest.files['src/lib.rs'] = 'e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855'
        }
        [IO.File]::WriteAllText($checksum, (ConvertTo-Json -InputObject $manifest -Depth 4 -Compress))
    }
    # Verify both feature sets still resolve offline after reducing the archive.
    $after = Get-Graph
    if ($after.Count -ne $scopes.Count) { throw 'Filtered graph size changed.' }
    foreach ($id in $scopes.Keys) {
        if ($after[$id] -cne $scopes[$id]) { throw "Filtered target graph changed for $id." }
    }
    Write-Host "Windows review: $($scopes.Count) target/build packages, $($packages.Count - $scopes.Count) metadata-only packages."
} finally { Pop-Location }
