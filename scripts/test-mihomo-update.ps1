# Offline tests: the GitHub API is replaced before any proposal logic runs.
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot/update-mihomo.ps1"

function Assert-True([bool]$Condition, [string]$Message) {
    if (!$Condition) { throw $Message }
}

foreach ($bad in 'v1.9.0', 'v1.9.9', 'v1.10.0-rc1', 'v1.10.0+build', 'v01.10.0', 'V2.0.0',
        'v2.0.0/../../', "v2.0.0`nref=main", 'v2.0.0; id', 'alpha') {
    $release = @{ tag_name = $bad; draft = $false; prerelease = $false }
    Assert-True (!(Test-NewStableRelease $release 'v1.9.9')) 'Unsafe or non-increasing tag accepted.'
}
$release = @{ tag_name = 'v1.10.0'; draft = $false; prerelease = $false }
Assert-True (Test-NewStableRelease $release 'v1.9.9') 'Versions must be compared numerically.'
foreach ($flag in 'draft','prerelease') {
    $release[$flag] = $true
    Assert-True (!(Test-NewStableRelease $release 'v1.9.9')) 'Draft or preview accepted.'
    $release[$flag] = $false
}
Assert-True (!(Test-NewStableRelease @{tag_name='v9.0.0'} 'v1.0.0')) 'Missing release flags accepted.'
Assert-True ((Get-Pin "require (`n`t$module v1.10.0`n)") -ceq 'v1.10.0') 'Grouped pin missing.'
foreach ($bad in '', "require $module v1.0.0-rc.1", "require $module v1.0.0`nrequire $module v2.0.0") {
    $failed = $false
    try { $null = Get-Pin $bad } catch { $failed = $true }
    Assert-True $failed 'Ambiguous or unsupported module pin accepted.'
}

$pin = Get-Pin ([IO.File]::ReadAllText((Resolve-Path 'native/mihomo/go.mod')))
$tag = 'v999.12.34'
$revision = 'a' * 40
$docs = Get-UpdatedDocuments $pin $tag $revision
Assert-True ($docs['THIRD_PARTY_NOTICES.md'].Contains("/blob/$revision/LICENSE")) 'License permalink was not updated.'
Assert-True ($docs['docs/core-integration.md'].Contains("$tag, $revision")) 'Source pin was not updated.'
Assert-True ($docs['docs/core-integration.md'].Contains("/blob/$tag/LICENSE")) 'License tag was not updated.'
Assert-True (($docs['README.md'].Split("Mihomo $tag").Count - 1) -ge 2) 'Missing bilingual version update.'

# Only in-memory data is passed to this double. A new route fails the test.
$mock = @{ mode = 'allowed'; writes = [Collections.Generic.List[string]]::new() }
function Invoke-Api([string]$Uri, $Body) {
    if ($Uri.StartsWith("$api/pulls?")) {
        if ($mock.mode -eq 'existing') { return @(@{html_url='existing'}) }
        return @()
    }
    if ($Uri.StartsWith("$api/issues?")) {
        if ($mock.mode -eq 'tracked') { return @(@{title="Review Mihomo $tag update";html_url='issue'}) }
        return @()
    }
    if ($Uri -eq "$api/git/ref/heads/main") { return @{object=@{sha=$env:GITHUB_SHA}} }
    if ($Uri -eq "$api/git/commits/$env:GITHUB_SHA") { return @{tree=@{sha='base'}} }
    $mock.writes.Add($Uri)
    switch ($Uri) {
        "$api/git/trees" {
            $actual = ($Body.tree.path | Sort-Object) -join ','
            Assert-True ($actual -ceq 'docs/core-integration.md,native/mihomo/go.mod,native/mihomo/go.sum,README.md,THIRD_PARTY_NOTICES.md') 'Unexpected file in proposal.'
            return @{sha='tree'}
        }
        "$api/git/commits" {
            Assert-True ($Body.author.email -like '*@users.noreply.github.com') 'A private author address would be exposed.'
            return @{sha='candidate'}
        }
        "$api/git/refs" {
            Assert-True ($Body.ref -ceq "refs/heads/automation/mihomo-$tag") 'Wrong branch target.'
            return
        }
        "$api/pulls" {
            if ($mock.mode -eq 'denied') {
                throw [Microsoft.PowerShell.Commands.HttpResponseException]::new('Denied', [Net.Http.HttpResponseMessage]::new(403))
            }
            Assert-True ($Body.base -ceq 'main' -and $Body.head -ceq "automation/mihomo-$tag") 'Unexpected PR target.'
            return @{html_url='test-pr'}
        }
        "$api/issues" { return @{html_url='test-issue'} }
        default { throw 'Unexpected GitHub request.' }
    }
}

$env:CHECK_RESULT = 'success'
$env:CANDIDATE_MOD = [Convert]::ToBase64String([Text.Encoding]::UTF8.GetBytes("require $module $tag`n"))
$env:CANDIDATE_SUM = [Convert]::ToBase64String([Text.Encoding]::UTF8.GetBytes("$module $tag h1:fixture`n"))
foreach ($mode in 'allowed','denied','existing','failed','tracked') {
    $mock.mode = $mode
    $mock.writes.Clear()
    if ($mode -in 'failed','tracked') { $env:CHECK_RESULT = 'failure' }
    New-Proposal $pin $tag $revision *> $null
    switch ($mode) {
        'allowed' { Assert-True ($mock.writes[-1] -eq "$api/pulls") 'No proposal created.' }
        'denied' { Assert-True ($mock.writes[-1] -eq "$api/issues") 'Missing issue fallback.' }
        'failed' { Assert-True ($mock.writes.Count -eq 1 -and $mock.writes[0] -eq "$api/issues") 'Failed check proposed a branch.' }
        default { Assert-True ($mock.writes.Count -eq 0) "Duplicate write in fixture: $mode" }
    }
}
Write-Host 'Mihomo stable-release and proposal fixtures passed.'
