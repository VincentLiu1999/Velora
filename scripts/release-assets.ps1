# Asset checks are network-free. Only the trusted release jobs call Get-DraftId.
function Get-DraftId([string]$Repository, [string]$Tag) {
    # Look up unpublished releases explicitly, even after the annotated tag exists.
    if ($Tag -cnotmatch '^v[0-9]+\.[0-9]+\.[0-9]+$') { throw 'Invalid draft tag' }
    $query = '.[] | select(.draft == true and .tag_name == "' + $Tag + '") | .id'
    $ids = @(gh api --paginate "repos/$Repository/releases?per_page=100" --jq $query)
    if ($ids.Count -ne 1 -or $ids[0] -notmatch '^[0-9]+$') { throw 'Expected exactly one matching draft' }
    $ids[0]
}

function Get-ReleaseNames([string]$Version) {
    if ($Version -cnotmatch '\A(0|[1-9][0-9]*)(\.(0|[1-9][0-9]*)){2}\z') { throw 'Invalid release version' }
    $prefix = "Velora-v$Version"
    @("$prefix-windows-x86_64.exe", "$prefix-source.zip", "$prefix-licenses.zip")
}

function Assert-CoreModules([string[]]$BuildInfo, [string]$ReviewDirectory) {
    $review = (Get-Content -Raw -LiteralPath "$ReviewDirectory/modules.json" | ConvertFrom-Json).modules
    $tags = [IO.File]::ReadAllText("$ReviewDirectory/tags.txt").Trim()
    $expected = @($review | Where-Object scope -eq 'windows' | ForEach-Object { "$($_.name)@$($_.version) => $($_.source)" })
    $linked = @(for ($i = 0; $i -lt $BuildInfo.Count; $i++) {
        if ($BuildInfo[$i] -cmatch '^\s*dep\s+(\S+)\s+(\S+)') {
            $pin = $source = "$($Matches[1])@$($Matches[2])"
            if ($i + 1 -lt $BuildInfo.Count -and $BuildInfo[$i + 1] -cmatch '^\s*=>\s+(\S+)\s+(\S+)') {
                $source = "$($Matches[1])@$($Matches[2])"
                $i++
            }
            "$pin => $source"
        } elseif ($BuildInfo[$i] -match '^\s*(dep|=>)\s') { throw 'Unversioned Go dependency or replacement' }
    })
    if (!($linked -cmatch '^github\.com/metacubex/mihomo@v[0-9]+\.[0-9]+\.[0-9]+ => ') -or
        !($BuildInfo -cmatch ('^\s*build\s+-tags=' + [regex]::Escape($tags) + '\s*$')) -or
        (Compare-Object $expected $linked -CaseSensitive)) { throw 'Recheck linked Go modules, replacements and tags' }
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
            foreach ($path in 'compliance/go/REVIEW.md','compliance/go/NOTICES.md','compliance/windows/REVIEW.md','compliance/go/modules.json','compliance/windows/graph.json','compliance/rust/notices.json') {
                if (!$zip.GetEntry($path) -or !$zip.GetEntry($path).Length) { throw "Missing review: $path" }
            }
            if ($archive -eq $expected[1]) {
                foreach ($path in 'BUILD-OFFLINE.md','Cargo.lock','native/mihomo/go.mod','native/mihomo/vendor/modules.txt','src/main.rs','build.rs','runtime-sources/publicsuffix/public_suffix_list.dat','runtime-sources/publicsuffix/gen.go') {
                    if (!$zip.GetEntry($path)) { throw "Missing source: $path" }
                }
                if ($entries -match '(?i)\.(dll|exe|sys|syso|wasm|pem|ttf)$|^native/mihomo/vendor/github.com/(rasky/go-lzo|easytier/easytier/easytier-go|metacubex/(naiveproxy-go|zerotier-go))/') { throw 'Unreviewed source payload' }
                if (!($entries -like 'vendor/*/Cargo.toml')) { throw 'Missing vendored crates' }
            } else {
                foreach ($path in 'DEPENDENCIES.json','publicsuffix/LICENSE','publicsuffix/LICENSE-generator','COPYRIGHT-library.html','go/LICENSE','go/PATENTS') {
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
