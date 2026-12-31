$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
Set-StrictMode -Version Latest
. "$PSScriptRoot/release-assets.ps1"
function Assert-Rejected([scriptblock]$Case) {
    try { & $Case } catch { return }
    throw 'Expected release validation to reject this input'
}
$dir = [IO.Directory]::CreateTempSubdirectory('velora-test-').FullName
try {
    $env:GITHUB_OUTPUT = Join-Path $dir 'outputs'
    $review = Join-Path $dir 'review'
    [void][IO.Directory]::CreateDirectory($review)
    Set-Content -LiteralPath "$review/tags.txt" -Value 'offline'
    Set-Content -LiteralPath "$review/modules.json" -Value '{"modules":[{"name":"github.com/metacubex/mihomo","version":"v1.0.0","scope":"windows","source":"github.com/metacubex/mihomo@v1.0.0"},{"name":"example.org/old","version":"v1.0.0","scope":"windows","source":"example.org/new@v2.0.0"}]}'
    $build = @('dep github.com/metacubex/mihomo v1.0.0','dep example.org/old v1.0.0','=> example.org/new v2.0.0','build -tags=offline')
    Assert-CoreModules $build $review
    Assert-Rejected { Assert-CoreModules ($build -replace 'new','unknown') $review }
    Assert-Rejected { Assert-CoreModules ($build -notmatch '^=>') $review }
    Assert-Rejected { Assert-CoreModules ($build -notmatch '^build') $review }
    [IO.Directory]::Delete($review, $true)
    $env:GITHUB_SHA = $env:BEFORE = git rev-parse HEAD
    $env:CREATE_DRAFT = 'false'
    $env:GITHUB_EVENT_NAME = 'push'
    & "$PSScriptRoot/release-plan.ps1"
    if (Test-Path $env:GITHUB_OUTPUT) { throw 'No-op version change triggered a draft' }
    $env:GITHUB_EVENT_NAME = 'workflow_dispatch'
    & "$PSScriptRoot/release-plan.ps1"
    if (!(Test-Path $env:GITHUB_OUTPUT)) { throw 'Manual package not scheduled' }
    Remove-Item -LiteralPath $env:GITHUB_OUTPUT
    foreach ($bad in 'v1.0.0','0.2.0-beta','1.02.3','../0.1.2',"1.2.3`n") { Assert-Rejected { Get-ReleaseNames $bad } }
    $version = '0.4.0'
    $files = @(Get-ReleaseNames $version)
    [IO.File]::WriteAllText((Join-Path $dir $files[0]), 'test exe')
    foreach ($i in 1,2) {
        $zip = [IO.Compression.ZipFile]::Open((Join-Path $dir $files[$i]), 'Create')
        try {
            $writer = [IO.StreamWriter]::new($zip.CreateEntry('RELEASE.json').Open())
            try { $writer.Write((@{commit=$env:GITHUB_SHA;version=$version} | ConvertTo-Json)) } finally { $writer.Dispose() }
            $writer = [IO.StreamWriter]::new($zip.CreateEntry('DEPENDENCIES.json').Open())
            try { $writer.Write('{"rust":[{"scope":"runtime","notices":["LICENSE"]}],"go":[{"scope":"windows","notices":["LICENSE"]}],"missingNoticeFiles":[]}') } finally { $writer.Dispose() }
            foreach ($path in 'LICENSE','THIRD_PARTY_NOTICES.md','BUILD-OFFLINE.md','Cargo.lock','build.rs','src/main.rs','native/mihomo/go.mod','native/mihomo/vendor/modules.txt','vendor/example/Cargo.toml',
                'compliance/rust/notices.json','compliance/go/modules.json','compliance/windows/graph.json','compliance/go/REVIEW.md','compliance/go/NOTICES.md','compliance/windows/REVIEW.md',
                'runtime-sources/publicsuffix/public_suffix_list.dat','runtime-sources/publicsuffix/gen.go','publicsuffix/LICENSE','publicsuffix/LICENSE-generator','COPYRIGHT-library.html','go/LICENSE','go/PATENTS') {
                $stream = $zip.CreateEntry($path).Open()
                try { $stream.WriteByte(1) } finally { $stream.Dispose() }
            }
        } finally { $zip.Dispose() }
    }
    Get-ReleaseHashes $dir $version | Set-Content -LiteralPath (Join-Path $dir 'SHA256SUMS.txt')
    Assert-ReleaseAssets $dir $version $env:GITHUB_SHA
    Assert-Rejected { Assert-ReleaseAssets $dir $version 'other' }
    # Exercise publishing logic with a local CLI double only. No repository token is used.
    $env:GITHUB_REPOSITORY = 'VincentLiu1999/Velora'
    $env:GITHUB_REF = 'refs/heads/main'
    $env:GITHUB_RUN_ID = '123456789'
    $env:GITHUB_STEP_SUMMARY = Join-Path $dir 'summary'
    $fixture = @{ created = 0; existing = $false }
    # Keep the draft fixture independent of the real tag after publication.
    function git {
        if (($args -join ' ') -ceq 'tag --list v0.4.0') { return }
        if (($args -join ' ') -ceq 'rev-parse HEAD') { return $env:GITHUB_SHA }
        throw 'Unexpected Git command in draft fixture'
    }
    function gh {
        switch ("$($args[0]) $($args[1])") {
            'api --paginate' {
                if ($args[-1] -ceq '.[].tag_name') { if ($fixture.existing) { "v$version" }; return }
                if ($args[-1] -cne ('.[] | select(.draft == true and .tag_name == "v' + $version + '") | .id')) { throw 'Unexpected draft lookup' }
                if ($fixture.created) { '123' }
                if ($fixture.existing) { '456' }
                return
            }
            'release create' {
                if ($args -cnotcontains '--draft' -or $args -cnotcontains '--prerelease' -or $args -cnotcontains $env:GITHUB_SHA) { throw 'Draft safety flags missing' }
                foreach ($phrase in 'actions/runs/123456789)', 'Unsigned', '未签名', 'Auto-update is off by default', '自动更新默认关闭', 'Juju ratelimit', 'Independent JPEG Group', $files[1], $files[2]) {
                    if (!$args[-1].Contains($phrase)) { throw 'Missing preview notes or attribution' }
                }
                $fixture.created++
                return
            }
            'api repos/VincentLiu1999/Velora/releases/123' {
                $items = @(Get-ChildItem -LiteralPath $dir | ForEach-Object { @{ name=$_.Name; digest='sha256:'+(Get-FileHash $_.FullName).Hash } })
                return (@{draft=$true; prerelease=$true; tag_name="v$version"; target_commitish=$env:GITHUB_SHA; assets=$items; html_url='fixture'} | ConvertTo-Json -Depth 5)
            }
            default { throw 'Unexpected release command' }
        }
    }
    Assert-Rejected { Get-DraftId $env:GITHUB_REPOSITORY "v$version" }
    & "$PSScriptRoot/draft-release.ps1" -Version $version -Directory $dir
    if ($fixture.created -ne 1) { throw 'Expected one draft' }
    Remove-Item -LiteralPath $env:GITHUB_STEP_SUMMARY
    $fixture.existing = $true
    Assert-Rejected { Get-DraftId $env:GITHUB_REPOSITORY "v$version" }
    Assert-Rejected { & "$PSScriptRoot/draft-release.ps1" -Version $version -Directory $dir }
    if ($fixture.created -ne 1) { throw 'Duplicate draft creation' }
    [IO.File]::AppendAllText((Join-Path $dir $files[0]), 'changed')
    Assert-Rejected { Assert-ReleaseAssets $dir $version $env:GITHUB_SHA }
    $zip = [IO.Compression.ZipFile]::Open((Join-Path $dir $files[1]), 'Update')
    try { $null = $zip.CreateEntry('vendor/sample/tests/unused.pem') } finally { $zip.Dispose() }
    Get-ReleaseHashes $dir $version | Set-Content -LiteralPath (Join-Path $dir 'SHA256SUMS.txt')
    Assert-Rejected { Assert-ReleaseAssets $dir $version $env:GITHUB_SHA }
    Write-Host 'Release planning and integrity checks passed.'
} finally {
    if ([IO.Path]::GetDirectoryName($dir) -eq [IO.Path]::TrimEndingDirectorySeparator([IO.Path]::GetTempPath()) -and [IO.Path]::GetFileName($dir).StartsWith('velora-test-')) {
        Remove-Item -LiteralPath $dir -Recurse -Force
    }
}
