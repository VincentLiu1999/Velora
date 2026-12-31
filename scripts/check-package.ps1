#requires -Version 7.4
[CmdletBinding()]
param([Parameter(Mandatory)][string]$Version, [Parameter(Mandatory)][string]$Directory, [switch]$SmokeTest)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
Set-StrictMode -Version Latest
. "$PSScriptRoot/release-assets.ps1"
$commit = git rev-parse HEAD
$Directory = (Resolve-Path -LiteralPath $Directory).Path
Assert-ReleaseAssets $Directory $Version $commit
$files = @(Get-ReleaseNames $Version)
$scratch = [IO.Directory]::CreateTempSubdirectory('velora-check-').FullName
try {
    if ($SmokeTest) {
        # Exercise the actual artifact only on a fresh, hosted Windows runner.
        if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_OS -ne 'Windows' -or $env:VELORA_RUNNER_ENVIRONMENT -ne 'github-hosted') {
            throw 'Run the automated smoke test only on a GitHub-hosted Windows runner.'
        }
        $app = Start-Process -FilePath (Join-Path $Directory $files[0]) -WorkingDirectory $scratch -PassThru `
            -Environment @{LOCALAPPDATA = $scratch}
        try {
            $deadline = [DateTime]::UtcNow.AddSeconds(30)
            do {
                if ($app.WaitForExit(250)) { throw 'The release executable exited during startup.' }
                $app.Refresh()
            } while (!$app.MainWindowHandle -and [DateTime]::UtcNow -lt $deadline)
            if (!$app.MainWindowHandle -or !$app.WaitForInputIdle(30000)) { throw 'The release executable did not initialize.' }
            if (!$app.Responding -or !$app.CloseMainWindow() -or !$app.WaitForExit(15000) -or $app.ExitCode -ne 0) {
                throw 'The release executable did not exit cleanly.'
            }
        } finally {
            if (!$app.HasExited) { $app.Kill() }
            $app.Dispose()
        }
    }
    $source = Join-Path $scratch 'src'
    [IO.Compression.ZipFile]::ExtractToDirectory((Join-Path $Directory $files[1]), $source)
    $env:CARGO_HOME = Join-Path $scratch 'cargo-home'
    $env:GOMODCACHE = Join-Path $scratch 'go-modules'
    $env:GOCACHE = Join-Path $scratch 'go-build'
    $env:CARGO_TARGET_DIR = Join-Path $scratch 'build'
    $env:VELORA_GO_VENDOR = '1'
    $env:GOPROXY = 'off'
    $env:GOWORK = 'off'
    $env:GOTOOLCHAIN = 'local'
    $env:CGO_ENABLED = '1'
    $env:CC = 'x86_64-w64-mingw32-clang'
    $env:CARGO_NET_OFFLINE = 'true'
    Push-Location -LiteralPath $source
    try {
        $tags = [IO.File]::ReadAllText("$source/compliance/go/tags.txt").Trim()
        go -C native/mihomo test -mod=vendor "-tags=$tags" -count=1 ./...
        cargo --config .cargo/offline.toml test --frozen --release --no-default-features --quiet
        cargo --config .cargo/offline.toml test --frozen --release --quiet
        cargo --config .cargo/offline.toml build --frozen --release --quiet
        $module = go version -m "$env:CARGO_TARGET_DIR/release/velora.exe"
        Assert-CoreModules $module "$source/compliance/go"
        Write-Host "Verified offline rebuild of $Version from $commit."
    } finally { Pop-Location }
} finally {
    if ([IO.Path]::GetDirectoryName($scratch) -eq [IO.Path]::TrimEndingDirectorySeparator([IO.Path]::GetTempPath()) -and
        [IO.Path]::GetFileName($scratch).StartsWith('velora-check-')) { [IO.Directory]::Delete($scratch, $true) }
}
