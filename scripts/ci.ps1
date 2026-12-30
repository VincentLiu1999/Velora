#requires -Version 7.3
# Run the same checks on a checkout, a dependency update or a release candidate.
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

    # Warm the cache for the Windows build and tests without editing module pins.
    go -C native/mihomo list -mod=readonly -deps -test ./... | Out-Null
    go -C native/mihomo mod verify
    go -C native/mihomo vet -mod=readonly ./...
    go -C native/mihomo test -mod=readonly -count=1 ./...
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
