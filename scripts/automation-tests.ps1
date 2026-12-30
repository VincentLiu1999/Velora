$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
Set-StrictMode -Version Latest
foreach ($file in (Get-ChildItem $PSScriptRoot -Recurse -Filter '*.ps1')) {
    $errors = $null
    $null = [Management.Automation.Language.Parser]::ParseFile($file.FullName, [ref]$null, [ref]$errors)
    if ($errors.Count) { throw ($errors -join "`n") }
}
foreach ($suite in 'test-mihomo-update.ps1','test-source.ps1','test-release.ps1') {
    pwsh -NoProfile -File (Join-Path $PSScriptRoot $suite)
}
