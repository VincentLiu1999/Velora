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
        if ($relative -notmatch '(^|/)(licen[cs]es?|copying|copyright|notice[s]?|authors|patents|unlicense|third[-_]party|ofl|legal|exceptions?)([-_./ ]|$)') {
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

function Write-Inventory([string] $Source, [string] $Destination, $Metadata, [array] $Modules) {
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
        [ordered]@{
            name = $crate.name; version = $crate.version
            source = "https://crates.io/crates/$($crate.name)/$($crate.version)"
            directory = "vendor/$id"; license = $crate.license; notices = $notices
        }
    })
    foreach ($module in $Modules) {
        $root = Join-Path $Source $module.directory
        $module.notices = @(Copy-Notices $root $Destination "go/$($module.name)")
    }
    $missing = @($rust + $Modules | Where-Object { !$_.notices.Count } | ForEach-Object { $_.source })
    $inventory = [ordered]@{
        reviewRequired = $true
        review = 'Review all notices, source headers, replacements, generated code, toolchain support libraries and artwork before publishing. Go modules do not declare SPDX terms in modules.txt. This is an inventory, not a legal determination.'
        missingNoticeFiles = $missing
        rust = $rust; go = $Modules
    }
    $inventory | ConvertTo-Json -Depth 8 | Set-Content -LiteralPath (Join-Path $Destination 'DEPENDENCIES.json') -Encoding utf8NoBOM
    Write-Host "Review required: $($rust.Count) Cargo packages, $($Modules.Count) Go modules, $($missing.Count) without detected notice files. See DEPENDENCIES.json."
}
