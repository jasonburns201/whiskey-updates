[CmdletBinding()]
param([string]$Version, [switch]$CheckOnly)
$ErrorActionPreference = 'Stop'
$repo = $PSScriptRoot
$gta = Split-Path -Parent $repo
$versions = Join-Path $gta 'Whiskey\versions'

function Read-JsonFile($path) {
    Get-Content -Raw -LiteralPath $path | ConvertFrom-Json
}
function Get-Sha256($path) {
    $hash = [Security.Cryptography.SHA256]::Create()
    $stream = [IO.File]::OpenRead($path)
    try { [BitConverter]::ToString($hash.ComputeHash($stream)).Replace('-', '') }
    finally { $stream.Dispose(); $hash.Dispose() }
}
function Invoke-Git {
    & git -C $repo @args
    if ($LASTEXITCODE) { throw "Git failed. Resolve the error above and run the publisher again." }
}
if (!$Version) {
    $Version = Get-ChildItem -LiteralPath $versions -Directory |
        Where-Object Name -match '^\d+\.\d+\.\d+$' |
        Sort-Object { [version]$_.Name } -Descending |
        Select-Object -First 1 -ExpandProperty Name
}
if ($Version -notmatch '^\d+\.\d+\.\d+$') { throw 'No numbered build found in Whiskey\versions.' }
$build = Join-Path $versions $Version
$meta = Read-JsonFile (Join-Path $build 'version.json')
$base = Read-JsonFile (Join-Path $repo 'installer\runtime-base.json')
if ($meta.version -ne $Version -or $meta.shaders -ne $base.shaders) { throw 'Build metadata or runtime shader set does not match.' }
if ((Invoke-Git branch --show-current) -ne 'main') { throw 'Switch the Whiskey GitHub checkout to main first.' }
$origin = Invoke-Git remote get-url origin
if (!$CheckOnly) { Invoke-Git pull --ff-only origin main }
$previous = Read-JsonFile (Join-Path $repo 'release\version.json')
if ([version]$Version -lt [version]$previous.version) { throw "The selected build is older than $($previous.version)." }

$payload = [ordered]@{}
foreach ($name in 'Whiskey.exe','vodka.exe','version.json') {
    $payload["release/$name"] = Join-Path $build $name
}
foreach ($name in 'Whiskey.exe','vodka.exe') {
    $stream = [IO.File]::OpenRead($payload["release/$name"])
    try { if ($stream.ReadByte() -ne 77 -or $stream.ReadByte() -ne 90) { throw "Invalid executable: $name" } }
    finally { $stream.Dispose() }
}
$sourceDest = "source/$Version/Whiskey-$Version-source.zip"
$builderDest = "source/$Version/Build-Whiskey.ps1"
foreach ($folder in 'Whiskey newest','Whiskey\updates') {
    $source = Join-Path $gta $folder
    $manifest = Join-Path $source 'next.json'
    if (!(Test-Path -LiteralPath $manifest)) { continue }
    $next = Read-JsonFile $manifest
    if ($next.version -ne $Version -or $next.id -ne $meta.id) { continue }
    foreach ($name in 'source.zip','Build-Whiskey.ps1') {
        if ((Get-Sha256 (Join-Path $source $name)) -ne $next.files.$name) {
            throw "The checksum for $folder\$name does not match its manifest."
        }
    }
    $payload[$sourceDest] = Join-Path $source 'source.zip'
    $payload[$builderDest] = Join-Path $source 'Build-Whiskey.ps1'
    break
}
if (!$payload.Contains($sourceDest) -and (!((Test-Path -LiteralPath (Join-Path $repo $sourceDest))) -or $previous.id -ne $meta.id)) {
    throw "No matching source package found for Whiskey $Version. Check Whiskey newest\next.json."
}
$changed = @(
    foreach ($path in $payload.Keys) {
        $target = Join-Path $repo $path
        if (!(Test-Path -LiteralPath $target) -or (Get-Sha256 $target) -ne (Get-Sha256 $payload[$path])) { $path }
    }
)
Write-Host "Whiskey $Version   $origin"
if ($changed.Count) { $changed | ForEach-Object { Write-Host "  $_" } }
else { Write-Host 'The release files already match this build.' }
if ($CheckOnly) { return }
foreach ($path in $changed) {
    $target = Join-Path $repo $path
    [void][IO.Directory]::CreateDirectory((Split-Path -Parent $target))
    Copy-Item -LiteralPath $payload[$path] -Destination $target -Force
}
& (Join-Path $repo 'docs\Update-Readme.ps1') -LocalProject $gta
$paths = @($payload.Keys) + @('README.md','docs/testing-stats.json','docs/BENCHMARK.md')
Invoke-Git add -- @paths
& git -C $repo diff --cached --quiet -- @paths
if ($LASTEXITCODE -eq 1) { Invoke-Git commit --only -m "Publish Whiskey $Version" -- @paths }
elseif ($LASTEXITCODE) { throw 'Unable to check the staged release.' }
Invoke-Git push -u origin main
Write-Host "Push complete. GitHub Actions publishes a release when the release files change."
