# Inventory the code actually bundled, including tools and platform-specific
# packages. A filename match is evidence for review, not a license decision.
function Get-GoSources([string[]] $Lines) {
    foreach ($line in $Lines) {
        if (!$line.StartsWith('# ')) { continue }
        $parts = $line.Split(' ', [StringSplitOptions]::RemoveEmptyEntries)
        # A wildcard replace has a second, versionless footer in modules.txt.
        if ($parts[2] -eq '=>') { continue }
        if ($parts.Count -ne 3 -and !($parts.Count -eq 6 -and $parts[3] -eq '=>')) {
            throw 'Unsupported or local Go module replacement.'
        }
        foreach ($value in @($parts[1], $parts[2], $parts[-2], $parts[-1])) {
            if ($value -cnotmatch '^[A-Za-z0-9_+~-][A-Za-z0-9_.+~-]*(/[A-Za-z0-9_+~-][A-Za-z0-9_.+~-]*)*$') {
                throw 'Unexpected Go module name or version.'
            }
        }
        [ordered]@{
            name = $parts[1]; version = $parts[2]
            source = "$($parts[-2])@$($parts[-1])"
            directory = "native/mihomo/vendor/$($parts[1])"
        }
    }
}

function Copy-Notices([string] $Root, [string] $Destination, [string] $Prefix) {
    $files = [Collections.Generic.List[string]]::new()
    foreach ($path in [IO.Directory]::EnumerateFiles($Root, '*', [IO.SearchOption]::AllDirectories)) {
        $relative = $path.Substring($Root.Length + 1).Replace('\', '/')
        if ($relative -notmatch '(^|/)(licen[cs]es?|copying|copyright|notice[s]?|authors|attrib(utions?)?|patents|unlicense|third[-_]party|ofl|legal|exceptions?)([-_./ ]|$)' -or
            $relative -match '\.(rs|go|c|h|cpp|m)$') {
            continue
        }
        $target = Join-Path $Destination "$Prefix/$relative"
        [void][IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($target))
        [IO.File]::Copy($path, $target, $true)
        $files.Add("$Prefix/$relative")
    }
    $files.Sort([StringComparer]::Ordinal)
    $files.ToArray()
}

function Write-Inventory([string] $Source, [string] $Destination, $Metadata, [array] $Modules, [switch] $Release) {
    $graph = @{}
    $supplements = @{}
    $goReview = @{}
    if ($Release) {
        $review = Join-Path $Source 'compliance'
        Copy-Item -LiteralPath $review -Recurse -Force -Destination (Join-Path $Destination 'compliance')
        foreach ($item in (Get-Content -Raw -LiteralPath "$review/windows/graph.json" | ConvertFrom-Json)) {
            $graph.Add("$($item.name)-$($item.version)", $item)
        }
        foreach ($item in (Get-Content -Raw -LiteralPath "$review/rust/notices.json" | ConvertFrom-Json)) {
            $id = "$($item.name)-$($item.version)"
            if (!$graph.ContainsKey($id) -or $graph[$id].checksum -cne $item.checksum -or $graph[$id].selected -cne $item.license -or
                !$item.files.Count -or $item.source -cnotmatch '^https://github\.com/[^/]+/[^/]+/tree/[a-f0-9]{40}(/|$)') {
                throw "Review the Rust supplement for $id"
            }
            foreach ($relative in $item.files) {
                if ($relative -notmatch '^[a-zA-Z0-9_.\-/]+$' -or $relative -match '(^/|(^|/)\.\.(/|$))' -or
                    !(Test-Path -LiteralPath "$Destination/compliance/rust/$relative" -PathType Leaf)) { throw "Invalid notice for $id" }
            }
            $supplements.Add($id, $item)
        }
        foreach ($item in (Get-Content -Raw -LiteralPath "$review/go/modules.json" | ConvertFrom-Json).modules) {
            $goReview.Add($item.name, $item)
        }
        if ($goReview.Count -ne $Modules.Count) { throw 'Go inventory has changed since review' }
    }
    $rust = @(foreach ($crate in $Metadata.packages) {
        if ($crate.id -eq $Metadata.resolve.root) { continue }
        if ($crate.source -ne 'registry+https://github.com/rust-lang/crates.io-index') {
            throw "Review the source of $($crate.name) before bundling it."
        }
        $id = "$($crate.name)-$($crate.version)"
        $root = Join-Path $Source "vendor/$id"
        $notices = @(Copy-Notices $root $Destination "rust/$id")
        if ($crate.license_file) {
            $file = [IO.Path]::GetFullPath($crate.license_file, $root)
            $relative = [IO.Path]::GetRelativePath($root, $file).Replace('\', '/')
            if ($relative.StartsWith('..') -or [IO.Path]::IsPathRooted($relative)) {
                throw "License file outside the vendored crate: $id"
            }
            $target = "rust/$id/$relative"
            if ($target -notin $notices) {
                $out = Join-Path $Destination $target
                [void][IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($out))
                [IO.File]::Copy($file, $out)
                $notices += $target
            }
        }
        if ($supplements.ContainsKey($id)) {
            $notices += @($supplements[$id].files | ForEach-Object { "compliance/rust/$_" })
        }
        $scope = 'unreviewed'
        $selected = $null
        if ($Release) {
            $scope = $graph[$id].scope
            $selected = $graph[$id].selected
            if ($scope -notin 'runtime','build','test','metadata' -or !$selected -or $graph[$id].declared -cne $crate.license) {
                throw "Unreviewed crate: $id"
            }
        }
        [ordered]@{
            name = $crate.name; version = $crate.version
            source = "https://crates.io/crates/$($crate.name)/$($crate.version)"
            directory = "vendor/$id"; license = $crate.license; notices = $notices
            scope = $scope; selected = $selected
        }
    })
    foreach ($module in $Modules) {
        $root = Join-Path $Source $module.directory
        $module.scope = 'unreviewed'
        if ($Release) {
            $item = $goReview[$module.name]
            if (!$item -or $item.source -cne $module.source -or $item.version -cne $module.version -or
                $item.scope -notin 'windows','source-only','excluded' -or !$item.license) { throw "Unreviewed Go module: $($module.name)" }
            $module.scope = $item.scope
            $module.license = $item.license
            if ($item.scope -eq 'excluded') {
                if (Test-Path -LiteralPath $root) { throw "Excluded Go module present: $($module.name)" }
                $module.notices = @()
                $module.directory = $null
                continue
            }
        }
        $module.notices = @(Copy-Notices $root $Destination "go/$($module.name)")
        if ($Release) {
            foreach ($notice in $item.notices) {
                if ($notice -cnotin $module.notices) { throw "Missing reviewed Go notice: $notice" }
            }
        }
    }
    $missing = @($rust + $Modules | Where-Object { $_.scope -notin 'metadata','excluded' -and !$_.notices.Count } | ForEach-Object { $_.source })
    if ($Release -and ($missing.Count -or $graph.Count -ne $rust.Count)) { throw "Incomplete release notices: $missing" }
    $inventory = [ordered]@{
        reviewRequired = $true
        review = 'Verify the draft against compliance/ before publication. Metadata and excluded entries document resolution pins, not linked code. Keep associated notices and source headers. This inventory is not a legal determination.'
        supplements = $supplements.Count
        missingNoticeFiles = $missing
        rust = $rust; go = $Modules
    }
    $inventory | ConvertTo-Json -Depth 8 | Set-Content -LiteralPath (Join-Path $Destination 'DEPENDENCIES.json') -Encoding utf8NoBOM
    Write-Host "Inventory: $($rust.Count) Cargo pins, $($Modules.Count) Go pins, $($supplements.Count) supplements, $($missing.Count) distributed packages missing notices. See DEPENDENCIES.json."
}

function Copy-RuntimeSources([string]$Root, [string]$Destination) {
    # Reference sources, not the SDK's unrelated tools, test datasets or compiled objects.
    foreach ($path in [IO.Directory]::EnumerateFiles($Root, '*', [IO.SearchOption]::AllDirectories)) {
        $relative = [IO.Path]::GetRelativePath($Root, $path).Replace('\','/')
        if ($relative -match '(^cmd/|(^|/)(testdata|tests|benches|examples)/|_test\.go$|\.(exe|dll|syso|a|wasm|pem|zip|tar|tgz|o|lib|bin)$)') { continue }
        $target = Join-Path $Destination $relative
        [void][IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($target))
        [IO.File]::Copy($path, $target)
    }
}
