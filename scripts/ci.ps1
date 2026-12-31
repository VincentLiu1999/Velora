#requires -Version 7.4
# Run the same checks on a checkout, a dependency update or a release candidate.
param([switch]$CheckLocalProxy)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true

Push-Location (Split-Path -Parent $PSScriptRoot)
try {
    $env:CGO_ENABLED = '1'
    $env:CC ??= 'x86_64-w64-mingw32-clang'
    $env:GOTOOLCHAIN = 'local'
    $env:GOWORK = 'off'
    $locks = Get-FileHash -LiteralPath 'Cargo.lock', 'native/mihomo/go.mod', 'native/mihomo/go.sum'

    cargo fmt --all --check
    foreach ($file in Get-ChildItem native/mihomo -File -Filter '*.go') {
        # Accept Windows line endings while enforcing gofmt's formatting.
        $formatted = (gofmt $file.FullName) -join "`n"
        if ($formatted + "`n" -cne [IO.File]::ReadAllText($file.FullName).Replace("`r`n", "`n")) {
            throw "Run gofmt on $($file.Name)."
        }
    }

    # Exercise the same restricted source set as the linked release.
    $module = [IO.Directory]::CreateTempSubdirectory('velora-ci-').FullName
    try {
        Copy-Item native/mihomo/go.mod,native/mihomo/go.sum,native/mihomo/*.go -Destination $module
        & ./compliance/go/prepare.ps1 -Directory $module
        go -C native/mihomo mod verify
        $tags = [IO.File]::ReadAllText((Resolve-Path 'compliance/go/tags.txt')).Trim()
        go -C $module vet -mod=vendor "-tags=$tags" ./...
        go -C $module test -mod=vendor "-tags=$tags" -count=1 ./...
        if ($CheckLocalProxy) {
            go -C $module vet -mod=vendor "-tags=$tags,velora_forward" ./...
            go -C $module test -mod=vendor "-tags=$tags,velora_forward" -timeout 90s -count=1 ./...
        }
    } finally {
        if ([IO.Path]::GetDirectoryName($module) -eq [IO.Path]::TrimEndingDirectorySeparator([IO.Path]::GetTempPath()) -and
            [IO.Path]::GetFileName($module).StartsWith('velora-ci-')) { [IO.Directory]::Delete($module, $true) }
    }
    if ($CheckLocalProxy) {
        cargo clippy --locked --release --features local-proxy --all-targets -- -D warnings
        cargo test --locked --release --features local-proxy
    }
    cargo clippy --locked --release --all-targets -- -D warnings
    cargo clippy --locked --release --all-targets --no-default-features -- -D warnings
    cargo test --locked --release --no-default-features
    cargo test --locked --release
    cargo build --locked --release
    & ./scripts/automation-tests.ps1

    foreach ($lock in $locks) {
        if ((Get-FileHash -LiteralPath $lock.Path).Hash -ne $lock.Hash) {
            throw "Verification changed $($lock.Path). Check the committed dependency pins."
        }
    }
} finally {
    Pop-Location
}
