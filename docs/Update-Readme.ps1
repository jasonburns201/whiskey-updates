param([string]$LocalProject, [string]$NotesFile)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$utf8 = New-Object Text.UTF8Encoding($false)
function Load-Json($relative) {
    [IO.File]::ReadAllText((Join-Path $root $relative)) | ConvertFrom-Json
}
function Write-Text($path, $value) {
    [IO.File]::WriteAllText($path, ($value -replace "`r`n", "`n"), $utf8)
}
function Version-Bullets($markdown, $version) {
    $v = [regex]::Escape($version)
    $level = 0
    foreach ($line in ($markdown -split '\r?\n')) {
        if ($line -match '^(#{1,6})\s+(.+)$') {
            $depth = $Matches[1].Length
            $title = $Matches[2].Trim()
            if ($level -and ($depth -le $level -or $level -eq 1)) { if ($level -eq 1) { $level = 0 } else { break } }
            if (!$level -and $title -match "^(?:(?:what.s new(?: in)?|changes(?: in)?|release notes(?: for)?)\s+)?(?:Whiskey\s+)?\[?v?$v\]?(?:$|\s+[-:|].*)") { $level = $depth }
        } elseif ($level -and $line -match '^\s*[-*]\s+(.+)$') {
            "- " + $Matches[1].Trim()
        }
    }
}
$meta = Load-Json 'release/version.json'
$version = $meta.version
if ($version -notmatch '^\d+\.\d+\.\d+$') { throw 'Invalid release version.' }
$archive = "source/$version/Whiskey-$version-source.zip"
$notes = @()
if (Test-Path -LiteralPath (Join-Path $root $archive)) {
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $zip = [IO.Compression.ZipFile]::OpenRead((Join-Path $root $archive))
    try {
        foreach ($name in 'WHISKEY.md','README.md') {
            $entry = $zip.GetEntry($name)
            if (!$entry) { continue }
            $reader = New-Object IO.StreamReader($entry.Open())
            try { $md = $reader.ReadToEnd() } finally { $reader.Dispose() }
            if ($name -eq 'README.md' -and $md -notmatch '(?im)^#\s+Whiskey\b') { continue }
            $notes = @(Version-Bullets $md $version)
            if ($notes.Count) { break }
        }
    } finally { $zip.Dispose() }
}
if (!$notes.Count) { $notes = @(Version-Bullets ([IO.File]::ReadAllText((Join-Path $root 'CHANGELOG.md'))) $version) }
if (!$notes.Count) { $notes = @($meta.notes | Where-Object { $_ -and $_ -notmatch '^(?:Since|Previously in)\s+\d+\.\d+\.\d+\s*:' } | ForEach-Object { "- $_" }) }
if (!$notes.Count) { throw "No notes found for $version." }

$statsPath = Join-Path $PSScriptRoot 'testing-stats.json'
if ($LocalProject) {
    $results = Join-Path $LocalProject 'Whiskey/results'
    $versions = Join-Path $LocalProject 'Whiskey/versions'
    if ((Test-Path $results) -and (Test-Path $versions)) {
        $builds = @(Get-ChildItem -LiteralPath $versions -Directory | Where-Object {
            $_.Name -match '^\d+\.\d+\.\d+$' -and (Test-Path -LiteralPath (Join-Path $_.FullName 'version.json'))
        }).Count
        $samples = [long]0
        $captures = 0
        foreach ($csv in (Get-ChildItem -LiteralPath $results -Filter frames.csv -File -Recurse)) {
            $reader = [IO.File]::OpenText($csv.FullName)
            try {
                $header = $reader.ReadLine()
                if (!$header) { continue }
                $index = [array]::IndexOf($header.Split(','), 'frametime_ms')
                if ($index -lt 0) { continue }
                $count = 0
                while ($null -ne ($row = $reader.ReadLine())) {
                    $fields = $row.Split(',')
                    if ($index -lt $fields.Length -and $fields[$index] -match '^\d+(?:\.\d+)?$' -and [double]::Parse($fields[$index],[cultureinfo]::InvariantCulture) -gt 0) { $count++ }
                }
                if ($count) { $captures++; $samples += $count }
            } finally { $reader.Dispose() }
        }
        Write-Text $statsPath (([ordered]@{ builds=$builds; captures=$captures; frameSamples=$samples } | ConvertTo-Json) + "`n")
    }
}
$stats = Load-Json 'docs/testing-stats.json'
$runtime = Load-Json 'installer/runtime-base.json'
$shaders = @($runtime.members.psobject.Properties.Name | Where-Object { $_ -like 'shader-replace/*.dxil' }).Count
$sourceLink = if (Test-Path -LiteralPath (Join-Path $root $archive)) { " · [Source for $version]($archive)" } else { '' }
$release = "## What's new in $version`n`n" + ($notes -join "`n") + "`n`n[Earlier changes](CHANGELOG.md)$sourceLink"
$metrics = @"
## Development in numbers

| Versioned local builds | Frame-timing captures | Recorded frame times | Compiled shaders shipped |
| ---: | ---: | ---: | ---: |
| **$($stats.builds)** | **$($stats.captures)** | **$(([long]$stats.frameSamples).ToString('N0',[cultureinfo]::InvariantCulture))** | **$shaders** |

Build and timing totals come from the maintainer's saved work. Each capture contains positive frame-time measurements; multiple captures can belong to the same build. The shader count comes from the current Windows runtime package.
"@
$path = Join-Path $root 'README.md'
$text = [IO.File]::ReadAllText($path)
foreach ($section in 'release','stats') {
    $start = "<!-- whiskey:${section}:start -->"
    $end = "<!-- whiskey:${section}:end -->"
    $pattern = "(?s)$start.*?$end"
    if ([regex]::Matches($text,$pattern).Count -ne 1) { throw "Missing or duplicate $section section in README." }
    $body = if ($section -eq 'release') { $release } else { $metrics }
    $text = [regex]::Replace($text,$pattern,{ "$start`n$body`n$end" })
}
Write-Text $path $text
if ($NotesFile) { Write-Text $NotesFile (($notes -join "`n") + "`n") }
