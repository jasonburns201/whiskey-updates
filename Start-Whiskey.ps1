param([switch]$CheckOnly)
$ErrorActionPreference = 'Stop'
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
$run = Join-Path $PSScriptRoot 'run'
$lock = $null
$stage = $null
try {
    $repo = (Get-Content (Join-Path $PSScriptRoot 'github-repository.txt') -Raw).Trim()
    if ($repo -notmatch '^[A-Za-z0-9-]+/[A-Za-z0-9_.-]+$' -or $repo -match '/\.+$') { throw 'Invalid GitHub repository.' }
    $lock = [IO.File]::Open((Join-Path $PSScriptRoot '.live-update.lock'),'OpenOrCreate','ReadWrite','None')
    $latest = Invoke-RestMethod "https://api.github.com/repos/$repo/releases/latest" -Headers @{'User-Agent'='Whiskey-Updater'} -TimeoutSec 30
    if ($latest.tag_name -notmatch '^live-[0-9]+-[0-9]+$') { throw 'The latest release is missing its live update tag.' }
    $url = "https://github.com/$repo/releases/download/$($latest.tag_name)"
    $info = Invoke-RestMethod "$url/live.json" -TimeoutSec 30
    # The release channel ships executable updates for this runtime shader set.
    if ($info.shaders -ne '2e23df24e840') { throw 'This release requires a new runtime installation.' }
    $stage = (New-Item -ItemType Directory (Join-Path $run ([guid]::NewGuid().ToString()))).FullName
    $changes = @()
    foreach ($name in 'Whiskey.exe','vodka.exe') {
        $expected = $info.hashes.$name
        if ($expected -notmatch '^[0-9a-f]{64}$') { throw "Missing SHA-256 for $name." }
        $dest = Join-Path $run $name
        if ((Test-Path $dest) -and (Get-FileHash $dest).Hash -eq $expected) { continue }
        $file = Join-Path $stage $name
        Write-Host "Downloading Whiskey $($info.version): $name"
        Invoke-WebRequest "$url/$name" -UseBasicParsing -OutFile $file -TimeoutSec 600
        if ((Get-FileHash $file).Hash -ne $expected) { throw "Download verification failed for $name." }
        $changes += $name
    }
    if ($changes.Count) {
        foreach ($p in Get-Process Whiskey,vodka -ErrorAction SilentlyContinue) {
            if ($p.Path -and (Split-Path $p.Path) -eq $run) { throw 'Close Whiskey and the game, then reopen Whiskey to finish the update.' }
        }
    }
    foreach ($name in $changes) {
        $file = Join-Path $stage $name
        $dest = Join-Path $run $name
        if (Test-Path $dest) { [IO.File]::Replace($file,$dest,"$file.previous") } else { [IO.File]::Move($file,$dest) }
    }
    if (!$CheckOnly) {
        $env:WHISKEY_CHECKED_LAUNCH = '1'
        Start-Process -FilePath (Join-Path $run 'Whiskey.exe') -WorkingDirectory $run
    }
} catch {
    Write-Host "Whiskey could not start. $($_.Exception.Message)" -ForegroundColor Red
    if (!$CheckOnly) { [void](Read-Host 'Press Enter to close') }
    exit 1
} finally {
    if ($stage) {
        foreach ($name in 'Whiskey.exe','vodka.exe','Whiskey.exe.previous','vodka.exe.previous') {
            Remove-Item -LiteralPath (Join-Path $stage $name) -ErrorAction SilentlyContinue
        }
        [IO.Directory]::Delete($stage)
    }
    if ($lock) { $lock.Dispose() }
}
