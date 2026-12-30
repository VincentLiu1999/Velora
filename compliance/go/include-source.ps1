# Source distribution only. No downloaded file is executed.
[CmdletBinding()]
param([Parameter(Mandatory)][string] $Directory)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$root = (Resolve-Path -LiteralPath $Directory).Path
$suffix = Join-Path $root 'native/mihomo/vendor/golang.org/x/net/publicsuffix'
$out = Join-Path $root 'runtime-sources/publicsuffix'
$revision = '63cbc63d470d7b52c35266aa96c4c98c96ec499c'
if (![IO.File]::ReadAllText("$suffix/table.go").Contains("git revision $revision ") -or
    ![IO.File]::ReadAllText("$root/native/mihomo/vendor/modules.txt").Contains("# golang.org/x/net v0.35.0`n")) {
    throw 'Recheck public suffix list and generator provenance before packaging.'
}
[void][IO.Directory]::CreateDirectory($out)
function Include-File([string] $Path, [string] $ExpectedHash) {
    $name = [IO.Path]::GetFileName($Path)
    $file = Join-Path $out $name
    if (Test-Path -LiteralPath $file) { throw "Unexpected existing public suffix file: $name" }
    if ($env:VELORA_PSL_CACHE) {
        Copy-Item -LiteralPath (Join-Path $env:VELORA_PSL_CACHE $name) -Destination $file
    } else {
        Invoke-WebRequest "https://raw.githubusercontent.com/$Path" -OutFile $file -TimeoutSec 60 -MaximumRetryCount 2
    }
    if ((Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash -ne $ExpectedHash) {
        throw "Unexpected public suffix source: $name"
    }
}
Include-File "publicsuffix/list/$revision/public_suffix_list.dat" '4dd388d5006a37c0748f17e1088ecd05c821da88eff36963bcc36297d7dea96e'
Include-File "publicsuffix/list/$revision/LICENSE" '66a3107d5ad6a058aab753eaac2047ccb2ed0e39465dd0fe5844da3e300d5172'
Include-File 'golang/net/v0.35.0/publicsuffix/gen.go' 'f5957a46ed3840b5d3b2afa3fa7317aa3b44ff75e1a584bfb672419278f3b86a'
Copy-Item -LiteralPath "$root/native/mihomo/vendor/golang.org/x/net/LICENSE" -Destination "$out/LICENSE-generator"
