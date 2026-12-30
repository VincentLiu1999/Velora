# Shared, network-free checks for both the unprivileged builder and the draft job.
function Get-ReleaseNames([string]$Version) {
    if ($Version -cnotmatch '\A(0|[1-9][0-9]*)(\.(0|[1-9][0-9]*)){2}\z') { throw 'Invalid release version' }
    $prefix = "Velora-v$Version"
    @("$prefix-windows-x86_64.exe", "$prefix-source.zip", "$prefix-licenses.zip")
}

function Get-ReleaseHashes([string]$Directory, [string]$Version) {
    foreach ($name in (Get-ReleaseNames $Version)) {
        $file = Get-Item -LiteralPath (Join-Path $Directory $name) -Force -ErrorAction Stop
        if ($file.LinkType -or $file.PSIsContainer -or $file.Length -le 0 -or $file.Length -ge 2GB) { throw "Invalid asset: $name" }
        $digest = (Get-FileHash -LiteralPath $file.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
        "$digest  $name"
    }
}

function Assert-ReleaseAssets([string]$Directory, [string]$Version, [string]$Commit) {
    $expected = @(Get-ReleaseNames $Version) + 'SHA256SUMS.txt'
    $items = @(Get-ChildItem -LiteralPath $Directory -Force -ErrorAction Stop)
    if ($items.Count -ne $expected.Count -or ($items | Where-Object { $_.LinkType -or $_.PSIsContainer -or $_.Name -cnotin $expected })) {
        throw 'Unexpected release files'
    }
    $manifest = [IO.File]::ReadAllLines((Join-Path $Directory 'SHA256SUMS.txt'))
    $hashes = @(Get-ReleaseHashes $Directory $Version)
    if (($hashes -join "`n") -cne ($manifest -join "`n")) { throw 'Release checksum mismatch' }
    foreach ($archive in $expected[1..2]) {
        $zip = [IO.Compression.ZipFile]::OpenRead((Join-Path $Directory $archive))
        try {
            $entries = $zip.Entries.FullName
            if ($entries -match '(^/|\\|:|(^|/)\.\.(/|$)|(^|/)\.git/)' -or !$zip.GetEntry('LICENSE') -or !$zip.GetEntry('THIRD_PARTY_NOTICES.md')) {
                throw "Unsafe or incomplete archive: $archive"
            }
            $reader = [IO.StreamReader]::new($zip.GetEntry('RELEASE.json').Open())
            try { $info = $reader.ReadToEnd() | ConvertFrom-Json } finally { $reader.Dispose() }
            if ($info.commit -cne $Commit -or $info.version -cne $Version) { throw 'Archive does not match the release' }
            if ($archive -eq $expected[1]) {
                foreach ($path in 'BUILD-OFFLINE.md','Cargo.lock','native/mihomo/go.mod','native/mihomo/vendor/modules.txt','src/main.rs','build.rs') {
                    if (!$zip.GetEntry($path)) { throw "Missing source: $path" }
                }
                if (!($entries -like 'vendor/*/Cargo.toml')) { throw 'Missing vendored crates' }
            } else {
                foreach ($path in 'DEPENDENCIES.json','compliance/rust/notices.json','compliance/go/modules.json','compliance/windows/graph.json','publicsuffix/LICENSE') {
                    if (!$zip.GetEntry($path)) { throw "Missing license evidence: $path" }
                }
                $reader = [IO.StreamReader]::new($zip.GetEntry('DEPENDENCIES.json').Open())
                try { $inventory = $reader.ReadToEnd() | ConvertFrom-Json } finally { $reader.Dispose() }
                if (!$inventory.rust.Count -or !$inventory.go.Count -or $inventory.missingNoticeFiles.Count) { throw 'Incomplete license inventory' }
                foreach ($component in ($inventory.rust + $inventory.go)) {
                    if ($component.scope -notin 'metadata','excluded' -and !$component.notices.Count) { throw 'No license for distributed component' }
                    foreach ($notice in $component.notices) {
                        if (!$zip.GetEntry($notice)) { throw "Missing license file: $notice" }
                    }
                }
            }
        } finally { $zip.Dispose() }
    }
}
