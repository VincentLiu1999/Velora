#requires -Version 7.4
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
. "$PSScriptRoot/source/notices.ps1"

$modules = @(Get-GoSources @(
    '# example.org/old v1.2.3 => example.org/new v2.3.4'
    '## explicit; go 1.20'
    'example.org/old/lib'
    '# example.org/unresolved v0.2.0'
    '# example.org/old => example.org/new v2.3.4'
))
if ($modules.Count -ne 2 -or $modules[0].source -ne 'example.org/new@v2.3.4') { throw 'Go replacement was not preserved.' }
foreach ($bad in '# foo v1.2.3 => ../local', '# foo/../bar v1.2.3', '# foo v1.2.3 => C:\local v1.2.4') {
    $rejected = $false
    try { Get-GoSources @($bad) | Out-Null } catch { $rejected = $true }
    if (!$rejected) { throw 'A local dependency could leak into the inventory.' }
}

$temp = [IO.Directory]::CreateTempSubdirectory('velora-test-').FullName
try {
    $source = Join-Path $temp 'source'
    $licenses = Join-Path $temp 'licenses'
    $crate = Join-Path $source 'vendor/sample-1.0.0'
    [void][IO.Directory]::CreateDirectory($crate)
    foreach ($module in $modules) { [void][IO.Directory]::CreateDirectory((Join-Path $source $module.directory)) }
    Set-Content -LiteralPath "$source/native/mihomo/vendor/example.org/old/NOTICE.txt" -Value 'Go notice'
    Set-Content -LiteralPath "$crate/terms.txt" -Value 'Non-standard license name'
    Set-Content -LiteralPath "$crate/LICENSE-MIT" -Value 'MIT notice'
    [void][IO.Directory]::CreateDirectory("$crate/docs")
    Set-Content -LiteralPath "$crate/docs/ATTRIBUTION.md" -Value 'Artwork credits'
    Set-Content -LiteralPath "$crate/copying.rs" -Value '// Not a license'
    $metadata = @{
        resolve = @{ root = 'app' }
        packages = @(
            @{ id = 'app' }
            @{ id = 'sample'; name = 'sample'; version = '1.0.0'; license = 'MIT'; license_file = 'terms.txt'; source = 'registry+https://github.com/rust-lang/crates.io-index' }
        )
    }
    Write-Inventory $source $licenses $metadata $modules
    $json = Get-Content -LiteralPath "$licenses/DEPENDENCIES.json" -Raw
    $result = $json | ConvertFrom-Json
    if (!$result.reviewRequired -or $result.missingNoticeFiles.Count -ne 1 -or
        $result.missingNoticeFiles[0] -ne 'example.org/unresolved@v0.2.0' -or
        $result.rust[0].notices.Count -ne 3 -or $result.go[0].notices.Count -ne 1 -or
        $result.rust[0].notices -cnotcontains 'rust/sample-1.0.0/docs/ATTRIBUTION.md' -or
        $json.Contains([IO.Path]::GetFileName($temp))) { throw 'Incorrect inventory or leaked local path.' }
    foreach ($file in $result.rust[0].notices + $result.go[0].notices) {
        if (!(Test-Path -LiteralPath (Join-Path $licenses $file) -PathType Leaf)) { throw 'Missing notice.' }
    }
    'Source inventory checks passed.'
} finally {
    if ([IO.Path]::GetDirectoryName($temp) -eq [IO.Path]::TrimEndingDirectorySeparator([IO.Path]::GetTempPath()) -and
        [IO.Path]::GetFileName($temp).StartsWith('velora-test-')) {
        [IO.Directory]::Delete($temp, $true)
    }
}
