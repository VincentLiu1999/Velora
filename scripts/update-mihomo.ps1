#requires -Version 7.3
# Run without arguments for a read-only check against the official release API.
[CmdletBinding()]
param([ValidateSet('Check', 'Detect', 'Prepare', 'Propose')][string]$Task = 'Check')

$ErrorActionPreference = 'Stop'
$repository = 'VincentLiu1999/Velora'
$module = 'github.com/metacubex/mihomo'
$api = "https://api.github.com/repos/$repository"
$upstream = 'https://api.github.com/repos/MetaCubeX/mihomo'
$tagPattern = '\Av(0|[1-9][0-9]{0,8})\.(0|[1-9][0-9]{0,8})\.(0|[1-9][0-9]{0,8})\z'

function Get-Pin([string]$Manifest) {
    $pins = [regex]::Matches($Manifest, '(?m)^\s*(?:require\s+)?github\.com/metacubex/mihomo\s+(\S+)')
    if ($pins.Count -ne 1 -or $pins[0].Groups[1].Value -cnotmatch $tagPattern) {
        throw 'Expected exactly one stable Mihomo version in go.mod.'
    }
    $pins[0].Groups[1].Value
}

function Test-NewStableRelease($Release, [string]$Old) {
    if ($Release.draft -isnot [bool] -or $Release.prerelease -isnot [bool] -or
        $Release.draft -or $Release.prerelease -or $Release.tag_name -isnot [string] -or
        $Release.tag_name -cnotmatch $tagPattern) { return $false }
    [version]$Release.tag_name.Substring(1) -gt [version]$Old.Substring(1)
}

function Get-UpdatedDocuments([string]$Old, [string]$Tag, [string]$Revision) {
    $docs = @{}
    foreach ($path in @('README.md', 'docs/core-integration.md', 'THIRD_PARTY_NOTICES.md')) {
        $docs[$path] = [IO.File]::ReadAllText((Resolve-Path $path)).Replace("`r`n", "`n")
    }
    $escaped = [regex]::Escape($Old)
    $notice = $docs['THIRD_PARTY_NOTICES.md']
    if ($notice -cnotmatch "\[MetaCubeX/mihomo $escaped\]\(https://github\.com/MetaCubeX/mihomo/tree/([0-9a-f]{40})\)") {
        throw 'Review the Mihomo notice before updating its source identity.'
    }
    $previous = $Matches[1]
    $row = "(?m)^\| \[Mihomo\].*?\| $escaped, $previous \|.*$"
    if ($docs['docs/core-integration.md'] -cnotmatch $row -or
        [regex]::Matches($docs['README.md'], "Mihomo $escaped(?![0-9])").Count -lt 2) {
        throw 'The current integration decision or bilingual README no longer matches go.mod.'
    }
    # Keep old test records, release history and unrelated component versions intact.
    $docs['docs/core-integration.md'] = $docs['docs/core-integration.md'] -creplace $row, {
        $_.Value.Replace($previous, $Revision).Replace($Old, $Tag)
    }
    $docs['THIRD_PARTY_NOTICES.md'] = $notice.Replace("MetaCubeX/mihomo $Old]", "MetaCubeX/mihomo $Tag]").Replace($previous, $Revision)
    $docs['README.md'] = $docs['README.md'] -creplace "Mihomo $escaped(?![0-9])", "Mihomo $Tag"
    $docs
}

function Invoke-Api([string]$Uri, $Body) {
    $params = @{ Uri = $Uri; TimeoutSec = 30; MaximumRedirection = 0 }
    if ($env:GH_TOKEN) { $params.Headers = @{ Authorization = "Bearer $env:GH_TOKEN" } }
    if ($Body) {
        $params.Method = 'Post'
        $params.ContentType = 'application/json; charset=utf-8'
        $params.Body = ConvertTo-Json -InputObject $Body -Depth 7 -Compress
    }
    Invoke-RestMethod @params
}

function Find-Proposal([string]$Tag) {
    # A closed PR is a maintainer decision. Do not reopen it on the next schedule.
    $prs = Invoke-Api "$api/pulls?head=VincentLiu1999:automation/mihomo-$Tag&base=main&state=all&per_page=1"
    foreach ($pr in $prs) { return $pr.html_url }
}

function Find-UpdateIssue([string]$Tag) {
    for ($page = 1; ; $page++) {
        $issues = Invoke-Api "$api/issues?creator=github-actions%5Bbot%5D&state=all&per_page=100&page=$page"
        foreach ($issue in $issues) {
            if (!$issue.pull_request -and $issue.title -ceq "Review Mihomo $Tag update") { return $issue.html_url }
        }
        if ($issues.Count -lt 100) { return }
    }
}

function Report-Update([string]$Tag, [string]$Message) {
    Write-Warning $Message
    $url = Find-UpdateIssue $Tag
    if (!$url) {
        $issue = Invoke-Api "$api/issues" @{
            title = "Review Mihomo $Tag update"
            body = "$Message`n`n[Workflow run](https://github.com/$repository/actions/runs/$env:GITHUB_RUN_ID)"
        }
        $url = $issue.html_url
    }
    Write-Host "Tracking issue: $url"
}

function Prepare-Update([string]$Old, [string]$Tag, [string]$Revision) {
    $PSNativeCommandUseErrorActionPreference = $true
    $env:GOWORK = 'off'
    $env:GOTOOLCHAIN = 'local'
    $env:GOPROXY = 'https://proxy.golang.org'
    $env:GOSUMDB = 'sum.golang.org'
    $info = Invoke-RestMethod "$env:GOPROXY/$module/@v/$Tag.info" -TimeoutSec 30
    if ($info.Version -cne $Tag -or $info.Origin.Hash -cne $Revision -or
        $info.Origin.URL -ne "https://$module" -or $info.Origin.Ref -cne "refs/tags/$Tag") {
        throw 'Go proxy source identity differs from the official GitHub tag.'
    }
    go -C native/mihomo mod edit "-require=$module@$Tag"
    go -C native/mihomo mod tidy
    go -C native/mihomo mod verify
    $resolved = go -C native/mihomo list -mod=readonly -m -json $module | ConvertFrom-Json
    if ($resolved.Version -cne $Tag -or $resolved.Replace -or !$resolved.Sum) {
        throw 'Resolved Mihomo module does not match the pinned release.'
    }
    $local = go -C native/mihomo mod edit -json | ConvertFrom-Json
    $remote = go -C native/mihomo mod edit -json $resolved.GoMod | ConvertFrom-Json
    if (($local.Replace | ConvertTo-Json -Compress) -cne ($remote.Replace | ConvertTo-Json -Compress)) {
        throw 'Upstream replacement directives changed; manual review required.'
    }
    $docs = Get-UpdatedDocuments $Old $Tag $Revision
    foreach ($path in $docs.Keys) {
        [IO.File]::WriteAllText((Resolve-Path $path), $docs[$path])
    }
    foreach ($ext in 'mod', 'sum') {
        $bytes = [IO.File]::ReadAllBytes((Resolve-Path "native/mihomo/go.$ext"))
        if ($bytes.Length -gt 90000) { throw 'Module file exceeds the bounded job output size.' }
        "$ext=$([Convert]::ToBase64String($bytes))" >> $env:GITHUB_OUTPUT
    }
}

function New-Proposal([string]$Old, [string]$Tag, [string]$Revision) {
    if (Find-Proposal $Tag) { return }
    if ($env:CHECK_RESULT -ne 'success') {
        Report-Update $Tag 'Candidate preparation or Windows CI failed. No pull request was created. Review the failure and rerun manually.'
        return
    }
    $base = Invoke-Api "$api/git/ref/heads/main"
    if ($base.object.sha -cne $env:GITHUB_SHA) { throw 'main moved during CI. Check again against the new base.' }
    $files = Get-UpdatedDocuments $Old $Tag $Revision
    $files['native/mihomo/go.mod'] = [Text.Encoding]::UTF8.GetString([Convert]::FromBase64String($env:CANDIDATE_MOD))
    $files['native/mihomo/go.sum'] = [Text.Encoding]::UTF8.GetString([Convert]::FromBase64String($env:CANDIDATE_SUM))
    if ((Get-Pin $files['native/mihomo/go.mod']) -cne $Tag -or
        !$files['native/mihomo/go.sum'].Contains("$module $Tag h1:")) { throw 'Unexpected candidate module data.' }

    # No candidate checkout, patch application, script execution or main updates here.
    $entries = foreach ($path in $files.Keys) {
        @{ path = $path; mode = '100644'; type = 'blob'; content = $files[$path] }
    }
    $branch = "automation/mihomo-$Tag"
    $baseCommit = Invoke-Api "$api/git/commits/$env:GITHUB_SHA"
    $tree = Invoke-Api "$api/git/trees" @{ base_tree = $baseCommit.tree.sha; tree = $entries }
    $title = "chore(deps): update Mihomo to $Tag"
    $bot = @{ name = 'github-actions[bot]'; email = '41898282+github-actions[bot]@users.noreply.github.com' }
    $commit = Invoke-Api "$api/git/commits" @{
        message = $title; tree = $tree.sha; parents = @($env:GITHUB_SHA); author = $bot; committer = $bot
    }
    $compare = "https://github.com/$repository/compare/main...$branch"
    try {
        $null = Invoke-Api "$api/git/refs" @{ ref = "refs/heads/$branch"; sha = $commit.sha }
    } catch {
        if ($_.Exception.Response.StatusCode -ne 422) { throw }
        Report-Update $Tag "Could not create the proposal branch. Check [the comparison]($compare) manually. No existing branch was changed."
        return
    }
    try {
        $pr = Invoke-Api "$api/pulls" @{
            head = $branch; base = 'main'; title = $title
            body = "Update $Old to [Mihomo $Tag](https://github.com/MetaCubeX/mihomo/releases/tag/$Tag) at $Revision.`n`n[Windows checks](https://github.com/$repository/actions/runs/$env:GITHUB_RUN_ID) passed. Review source, dependencies, notices and compatibility before merging."
        }
        Write-Host "Review $($pr.html_url)"
    } catch {
        if ([int]$_.Exception.Response.StatusCode -notin 403,422) { throw }
        if (Find-Proposal $Tag) { return }
        Report-Update $Tag "GitHub declined automated PR creation. [Open the tested update as a manual pull request]($compare). Review dependencies, licenses and compatibility before merging."
    }
}

if ($MyInvocation.InvocationName -eq '.') { return }
$old = Get-Pin ([IO.File]::ReadAllText((Resolve-Path 'native/mihomo/go.mod')))
if ($Task -ne 'Check' -and ($env:GITHUB_REPOSITORY -cne $repository -or $env:GITHUB_REF -cne 'refs/heads/main' -or
    $env:GITHUB_EVENT_NAME -notin 'schedule','workflow_dispatch' -or !$env:GITHUB_OUTPUT)) {
    throw 'Only run mutation steps in the official main-branch update workflow.'
}
if ($Task -in 'Check','Detect') {
    $release = Invoke-Api "$upstream/releases/latest"
    if (!(Test-NewStableRelease $release $old)) { Write-Host "No newer stable release than $old."; return }
    $tag = $release.tag_name
    $revision = (Invoke-Api "$upstream/commits/$tag").sha
    if ($revision -cnotmatch '\A[0-9a-f]{40}\z') { throw 'Invalid GitHub commit ID.' }
    Write-Host "Mihomo update available: $old -> $tag ($revision)"
    if ($Task -eq 'Check') { return }
    if ((Find-Proposal $tag) -or ($env:GITHUB_EVENT_NAME -eq 'schedule' -and (Find-UpdateIssue $tag))) {
        Write-Host 'A proposal or tracking issue already exists.'
        return
    }
    "tag=$tag" >> $env:GITHUB_OUTPUT
    "revision=$revision" >> $env:GITHUB_OUTPUT
    return
}
$tag = $env:MIHOMO_TAG
$revision = $env:MIHOMO_REVISION
if ($tag -cnotmatch $tagPattern -or $revision -cnotmatch '\A[0-9a-f]{40}\z' -or
    [version]$tag.Substring(1) -le [version]$old.Substring(1)) { throw 'Invalid update candidate.' }
if ($Task -eq 'Prepare') { Prepare-Update $old $tag $revision }
else { New-Proposal $old $tag $revision }
