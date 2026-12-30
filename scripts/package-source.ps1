#requires -Version 7.4
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string] $OutputDirectory,
    [Parameter(Mandatory)][ValidatePattern('^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$')][string] $Version
)

$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
Set-StrictMode -Version Latest
. "$PSScriptRoot/source/notices.ps1"

if (![IO.Path]::IsPathFullyQualified($OutputDirectory)) { throw 'Use an absolute output directory.' }
$commit = git rev-parse --verify 'HEAD^{commit}'
$name = "Velora-v$Version"
foreach ($kind in 'source', 'licenses') {
    if (Test-Path -LiteralPath (Join-Path $OutputDirectory "$name-$kind.zip")) { throw "Existing $kind archive." }
}

# Always export the revision, never a developer checkout, a cache or a .git directory.
$temp = [IO.Directory]::CreateTempSubdirectory('velora-').FullName
$source = Join-Path $temp 'source'
$licenses = Join-Path $temp 'licenses'
$previousWork = $env:GOWORK
$previousToolchain = $env:GOTOOLCHAIN
try {
    $export = Join-Path $temp 'project.zip'
    git archive --format=zip -o $export $commit
    [IO.Compression.ZipFile]::ExtractToDirectory($export, $source)
    [void][IO.Directory]::CreateDirectory($licenses)
    $env:GOWORK = 'off'
    $env:GOTOOLCHAIN = 'local'
    Push-Location -LiteralPath $source
    try {
        $manifest = cargo metadata --locked --no-deps --format-version 1 | ConvertFrom-Json -AsHashtable
        if ($manifest.packages.Count -ne 1 -or $manifest.packages[0].name -ne 'velora' -or $manifest.packages[0].version -cne $Version) {
            throw 'Archive version must equal the committed Velora package version.'
        }
        $pins = @('Cargo.lock', 'native/mihomo/go.mod', 'native/mihomo/go.sum')
        $before = (Get-FileHash -LiteralPath $pins).Hash -join ','
        cargo vendor --locked --versioned-dirs --quiet vendor
        @'
[source.crates-io]
replace-with = "vendored-sources"
[source.vendored-sources]
directory = "vendor"
'@ | Set-Content -LiteralPath '.cargo/offline.toml' -Encoding utf8NoBOM
        $metadata = cargo --config .cargo/offline.toml metadata --frozen --format-version 1 | ConvertFrom-Json -AsHashtable
        & "$source/compliance/windows/filter-vendor.ps1" -Source $source -Metadata $metadata
        & "$source/compliance/go/prepare.ps1" -Directory (Resolve-Path 'native/mihomo').Path
        if (((Get-FileHash -LiteralPath $pins).Hash -join ',') -ne $before) { throw 'Vendoring changed locked inputs.' }
        $modules = @(Get-GoSources (Get-Content -LiteralPath 'native/mihomo/vendor/modules.txt'))
        $core = @($modules | Where-Object name -eq 'github.com/metacubex/mihomo')
        if ($core.Count -ne 1) { throw 'Expected exactly one vendored Mihomo module.' }
        $identity = [ordered]@{
            commit = $commit; version = $Version; target = 'x86_64-pc-windows-msvc'
            rustc = (rustc --version); cargo = (cargo --version); go = (go env GOVERSION)
            mihomo = $core[0].version
        }
        $identity | ConvertTo-Json | Set-Content -LiteralPath 'RELEASE.json' -Encoding utf8NoBOM
        Copy-Item -LiteralPath LICENSE, THIRD_PARTY_NOTICES.md, RELEASE.json -Destination $licenses
        Write-Inventory $source $licenses $metadata $modules -Release

        # Include sources of linked standard libraries, not executables or entire SDK installations.
        $rust = rustc --print sysroot
        $goRoot = go env GOROOT
        $runtime = Join-Path $source 'runtime-sources'
        [void][IO.Directory]::CreateDirectory($runtime)
        Copy-RuntimeSources "$rust/lib/rustlib/src/rust/library" "$runtime/rust-library"
        Copy-RuntimeSources "$goRoot/src" "$runtime/go-src"
        & "$source/compliance/go/include-source.ps1" -Directory $source
        Copy-Notices "$runtime/publicsuffix" $licenses 'publicsuffix' | Out-Null
        Copy-Item -LiteralPath "$rust/share/doc/rust/COPYRIGHT-library.html" -Destination $licenses
        Copy-Item -LiteralPath "$rust/share/doc/rust/licenses" -Recurse -Destination "$licenses/rust-toolchain"
        Copy-Item -LiteralPath "$goRoot/LICENSE", "$goRoot/PATENTS" -Destination "$licenses/go"
        Copy-Item -LiteralPath "$goRoot/LICENSE", "$goRoot/PATENTS" -Destination "$runtime/go-src"
        Copy-Item -LiteralPath "$rust/share/doc/rust/COPYRIGHT-library.html" -Destination "$runtime/rust-library"
        Copy-Item -LiteralPath "$rust/share/doc/rust/licenses" -Recurse -Destination "$runtime/rust-library/licenses"
        Copy-Notices "$runtime/go-src" $licenses 'go-runtime' | Out-Null
        Copy-Item -LiteralPath "$PSScriptRoot/source/BUILD-OFFLINE.md" -Destination $source
    } finally { Pop-Location }

    foreach ($kind in 'source', 'licenses') {
        $archive = Join-Path $temp "$name-$kind.zip"
        [IO.Compression.ZipFile]::CreateFromDirectory((Join-Path $temp $kind), $archive, [IO.Compression.CompressionLevel]::Fastest, $false)
        if ((Get-Item -LiteralPath $archive).Length -ge 2GB) { throw "$kind archive exceeds the release asset limit." }
    }
    [void][IO.Directory]::CreateDirectory($OutputDirectory)
    foreach ($kind in 'source', 'licenses') {
        [IO.File]::Copy((Join-Path $temp "$name-$kind.zip"), (Join-Path $OutputDirectory "$name-$kind.zip"))
    }
} finally {
    $env:GOWORK = $previousWork
    $env:GOTOOLCHAIN = $previousToolchain
    if ([IO.Path]::GetDirectoryName($temp) -eq [IO.Path]::TrimEndingDirectorySeparator([IO.Path]::GetTempPath()) -and
        [IO.Path]::GetFileName($temp).StartsWith('velora-')) {
        [IO.Directory]::Delete($temp, $true)
    }
}
