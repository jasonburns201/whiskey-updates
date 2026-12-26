# Builds Whiskey (VODKA 0.9.1's source, our changes, and fixes from Vodka Continued) as a separate program for this PC.
# Your installed Vodka, AmericasLauncher and the game are only read, never changed.
#   source                      : source.zip here (plain code, no programs in it); unpacked to D:\Whiskey\src
#   build files                 : D:\Whiskey\target   (or here, if D: has no room)
#   finished program            : this folder\run\vodka.exe  (the file keeps that name so your NVIDIA settings for it still count)
#   its own launcher            : this folder\run\Whiskey.exe, with a shortcut here and on the desktop
#   its own shader cache        : this folder\cache  (filled from yours at the first test)
# VODKA is by skuza and contributors, GPL-3.0-or-later. Who made what: WHISKEY.md inside source.zip.  Dec 25 2026.
#   -Train : builds the slow counting version in run-train\ instead, for one training run.
#   -Launcher : builds only the launcher.
#   -Tests : also runs VODKA's own tests on the parts that changed.
#   -FromLauncher : started by Whiskey's own Update button. What runs now is not replaced here; the launcher does that itself
#                   with the finished version in versions\, and shows the lines that start with ##.
#   -Push : builds the new version into versions\ only, and then offers it: Whiskey's Update button installs it in seconds.
#           What runs now stays as it is, and Whiskey may stay open.
param([switch]$NoPause, [switch]$Tests, [switch]$Train, [switch]$Launcher, [switch]$FromLauncher, [switch]$Push)
$ErrorActionPreference = 'Stop'
# Where things are is looked up: beside this file, then where they were the last time, and only then it asks.
function Find-Folder([string[]]$near, [string]$note, [scriptblock]$right, [string]$ask) {
    $book = Join-Path $env:APPDATA "app.whiskey.local\$note"
    $last = $(if (Test-Path -LiteralPath $book) { ([IO.File]::ReadAllText($book)).Trim() } else { '' })
    $hit = @($near) + $last | Where-Object { $_ -and (Test-Path -LiteralPath $_) -and (& $right $_) } | Select-Object -First 1
    if (-not $hit -and $ask -and [Environment]::UserInteractive) {
        Add-Type -AssemblyName System.Windows.Forms
        $d = New-Object Windows.Forms.FolderBrowserDialog; $d.Description = $ask
        while (-not $hit -and $d.ShowDialog() -eq 'OK') { if (& $right $d.SelectedPath) { $hit = $d.SelectedPath } else { $d.Description = "That is not it. $ask" } }
    }
    if ($hit -and $hit -ne $last) { try { [void](New-Item -ItemType Directory -Force (Split-Path -Parent $book)); [IO.File]::WriteAllText($book, $hit) } catch { } }
    return $hit
}
# The newest code sits in "Whiskey newest", beside the Whiskey folder, until its test is done, and then in Whiskey\updates;
# there this script and its source are the new ones.
$mine   = Split-Path -Parent $MyInvocation.MyCommand.Path
$here   = $(switch (Split-Path -Leaf $mine) { { $_ -in 'updates', 'testing' } { Split-Path -Parent $mine; break } 'Whiskey newest' {
    # (A Whiskey folder has a program in run\, or versions that were built.)
    Find-Folder @((Join-Path (Split-Path -Parent $mine) 'Whiskey')) 'whiskey-folder.txt' { param($d) (Test-Path -LiteralPath (Join-Path $d 'run\vodka.exe')) -or (Test-Path -LiteralPath (Join-Path $d 'versions')) } $(if ($FromLauncher) { '' } else { 'Where is your Whiskey folder? (The one with "run" and "versions" in it.)' }); break } default { $mine } })
if (-not $here) { Write-Host 'The Whiskey folder was not found, so nothing was built.' -ForegroundColor Yellow; if (-not $NoPause) { [void](Read-Host 'Press Enter to close') }; exit 1 }
# The test looks here for the newest code if it is not beside the Whiskey folder.
try { [void](New-Item -ItemType Directory -Force (Join-Path $env:APPDATA 'app.whiskey.local')); [IO.File]::WriteAllText((Join-Path $env:APPDATA 'app.whiskey.local\whiskey-folder.txt'), $here); if ((Split-Path -Leaf $mine) -eq 'Whiskey newest') { [IO.File]::WriteAllText((Join-Path $env:APPDATA 'app.whiskey.local\newest-folder.txt'), $mine) } } catch { }
$zip    = Join-Path $mine 'source.zip'
$whiskey = '1.0.4'
$source_id = '3f487a925aa4'
$shader_id = '2e23df24e840'
$al     = Join-Path $env:LOCALAPPDATA 'AmericasLauncher\sources\vodka\target\release'
$inst   = Join-Path $env:LOCALAPPDATA 'vodka'
$log    = Join-Path $here 'build.log'
$run    = Join-Path $here $(if ($Train) { 'run-train' } else { 'run' })
$out    = if ($Train) { 'target-train' } else { 'target' }
$cache  = Join-Path $here 'cache'
$own_home = Join-Path $env:APPDATA 'app.whiskey.local'
$clock  = [Diagnostics.Stopwatch]::StartNew()
# The programs in run\ are only replaced by a build of your own; otherwise the launcher does it.
$replace = -not $FromLauncher -and -not $Push
function Say([string]$t, [string]$c = 'Gray') {
    $line = '{0:HH:mm:ss}  {1}' -f (Get-Date), $t
    Write-Host $line -ForegroundColor $c; Add-Content -LiteralPath $log -Value $line -Encoding UTF8
}
# Whiskey's launcher keeps its settings and results in its own folder in AppData, as Vodka does. (Until Dec 25 they were in
# run\ here, but the benchmark refuses to keep results inside the game's folder.) Only moved, nothing is deleted.
function Move-Home {
    $app = Join-Path $here 'run'
    [void](New-Item -ItemType Directory -Force $own_home)
    foreach ($n in 'launcher-config.json', 'benchmarks', 'benchmark-tools', 'benchmark-mods', 'saves-backup', 'whiskey-portable.txt') {
        $from = Join-Path $app $n; $to = Join-Path $own_home $n
        if (-not (Test-Path -LiteralPath $from)) { continue }
        if ($n -eq 'whiskey-portable.txt' -or (Test-Path -LiteralPath $to)) { $to = Join-Path $here ('moved\{0:yyyyMMdd-HHmmss}-{1}' -f (Get-Date), $n); [void](New-Item -ItemType Directory -Force (Split-Path -Parent $to)) }
        Move-Item -LiteralPath $from $to
    }
}
function Finish([int]$code) { if (-not $NoPause -and -not $FromLauncher) { [void](Read-Host 'Press Enter to close') }; exit $code }
# How far it is, for the launcher's progress bar.
$script:shown = ''
function Step([int]$percent, [string]$text) {
    if ($FromLauncher -and "$percent$text" -ne $script:shown) { $script:shown = "$percent$text"; [Console]::Out.WriteLine("##$percent|$text"); [Console]::Out.Flush() }
}
function FreeGB([string]$path) { [math]::Round((New-Object IO.DriveInfo ([IO.Path]::GetPathRoot($path))).AvailableFreeSpace / 1GB, 1) }
function TextHash([string]$file) {
    $text = [IO.File]::ReadAllText($file) -replace "`r", ''
    -join ([Security.Cryptography.SHA256]::Create().ComputeHash((New-Object Text.UTF8Encoding $false).GetBytes($text)) | ForEach-Object { $_.ToString('x2') })
}
function Robo([string]$from, [string]$to, [string[]]$more) {
    & robocopy $from $to @more /R:1 /W:1 /NFL /NDL /NJH /NJS /NP | Out-Null
    if ($LASTEXITCODE -ge 8) { throw "Copying $from failed (robocopy $LASTEXITCODE)." }
}
$unpack = @'
using System; using System.IO; using System.IO.Compression; using System.Collections.Generic;
public static class WhiskeyUnpack {
    // Brings `to` in line with the zip; leaves `to\\target` alone. Returns: files, written, removed.
    public static int[] Run(string zip, string to) {
        int all = 0, wrote = 0, gone = 0; to = Path.GetFullPath(to); Directory.CreateDirectory(to);
        var have = new Dictionary<string, bool>(StringComparer.OrdinalIgnoreCase);
        using (var z = ZipFile.OpenRead(zip)) foreach (var e in z.Entries) {
            if (e.FullName.EndsWith("/")) continue;
            string p = Path.GetFullPath(Path.Combine(to, e.FullName.Replace('/', '\\')));
            if (!p.StartsWith(to + "\\", StringComparison.OrdinalIgnoreCase)) throw new IOException("Bad name in source.zip: " + e.FullName);
            have[p] = true; all++;
            byte[] now; using (var m = new MemoryStream()) { using (var s = e.Open()) s.CopyTo(m); now = m.ToArray(); }
            if (File.Exists(p)) { byte[] old = File.ReadAllBytes(p); bool same = old.Length == now.Length; for (int i = 0; same && i < now.Length; i++) same = old[i] == now[i]; if (same) continue; }
            Directory.CreateDirectory(Path.GetDirectoryName(p)); File.WriteAllBytes(p, now); wrote++;
        }
        string built = Path.Combine(to, "target") + "\\";
        foreach (string f in Directory.GetFiles(to, "*", SearchOption.AllDirectories)) if (!f.StartsWith(built, StringComparison.OrdinalIgnoreCase) && !have.ContainsKey(f)) { File.Delete(f); gone++; }
        return new int[] { all, wrote, gone };
    }
}
'@
# Runs cargo hidden, with its text in a file, and shows the newest line now and then.
# (The bar moves with the time the same step took before; it waits near the end of the step if this takes longer.)
$took = Join-Path $here 'build-times.json'
function Cargo([string]$arguments, [string]$out, [string]$name = 'other', [int]$from = 0, [int]$to = 0, [double]$usual = 10, [string]$text = 'Working...') {
    $times = $(if (Test-Path -LiteralPath $took) { Get-Content -LiteralPath $took -Raw | ConvertFrom-Json } else { New-Object psobject })
    if ($times.$name) { $usual = [double]$times.$name }
    $begun = [Diagnostics.Stopwatch]::StartNew()
    $p = Start-Process cmd.exe -ArgumentList ('/d /s /c "cargo {0} > "{1}" 2>&1"' -f $arguments, $out) -WorkingDirectory $copy -WindowStyle Hidden -PassThru
    $null = $p.Handle
    $next = 0
    while (-not $p.WaitForExit(2000)) {
        Step ([int]($from + ($to - $from) * [math]::Min(0.95, $begun.Elapsed.TotalMinutes / $usual))) $text
        if ($clock.Elapsed.TotalSeconds -ge $next) {
            $next = $clock.Elapsed.TotalSeconds + 60
            $last = Get-Content -LiteralPath $out -Tail 1 -ErrorAction SilentlyContinue
            Write-Host ('   {0,3:N0} min  {1}' -f $clock.Elapsed.TotalMinutes, $last) -ForegroundColor DarkGray
            # How the compiler is doing, for Claude: processor time and memory of each one, once a minute.
            $c = @(Get-Process rustc, link -ErrorAction SilentlyContinue | ForEach-Object { '{0} {1:N0} s {2:N1} GB' -f $_.ProcessName, $_.CPU, ($_.WorkingSet64 / 1GB) }) -join ', '
            Add-Content -LiteralPath (Join-Path $here 'build-minutes.log') -Value ('{0:HH:mm:ss}  {1:N0} min  {2}' -f (Get-Date), $clock.Elapsed.TotalMinutes, $c) -Encoding UTF8 -ErrorAction SilentlyContinue
        }
    }
    # Only a real build counts; when nothing changed the step takes seconds.
    if ($p.ExitCode -eq 0 -and $begun.Elapsed.TotalMinutes -gt 1) {
        $times | Add-Member -NotePropertyName $name -NotePropertyValue ([math]::Round($begun.Elapsed.TotalMinutes, 1)) -Force
        $times | ConvertTo-Json | Set-Content -LiteralPath $took -Encoding ASCII
    }
    return $p.ExitCode
}
# Every finished version stays in versions\ (about 60 MB each), so the launcher can go back to it in a moment. Nothing is deleted.
function Keep-Version([string]$core, [string]$launcher) {
    $all = Join-Path $here 'versions'; $stamp = '{0:yyyyMMdd-HHmmss}' -f (Get-Date)
    $new = Join-Path $all "new-$stamp"; $to = Join-Path $all $whiskey
    # The very same version is there already: leave it.
    $about = Join-Path $to 'version.json'
    if ((Test-Path -LiteralPath $about) -and ([IO.File]::ReadAllText($about) | ConvertFrom-Json).id -eq $source_id) {
        $same = $true
        foreach ($pair in @($core, 'vodka.exe'), @($launcher, 'Whiskey.exe')) { $old = Join-Path $to $pair[1]; if (-not (Test-Path -LiteralPath $old) -or (Get-FileHash -LiteralPath $old).Hash -ne (Get-FileHash -LiteralPath $pair[0]).Hash) { $same = $false } }
        if ($same) { return }
    }
    [void](New-Item -ItemType Directory -Force $new)
    Copy-Item -LiteralPath $core (Join-Path $new 'vodka.exe')
    Copy-Item -LiteralPath $launcher (Join-Path $new 'Whiskey.exe')
    $said = @()
    foreach ($about in 'updates\next.json', 'updates\update.json' | ForEach-Object { Join-Path $here $_ } | ForEach-Object { $_ } -End { Join-Path $mine 'next.json' } | Where-Object { Test-Path -LiteralPath $_ }) { $u = [IO.File]::ReadAllText($about) | ConvertFrom-Json; if ($u.version -eq $whiskey) { $said = @($u.notes) } }
    [ordered]@{ version = $whiskey; id = $source_id; shaders = $shader_id; notes = $said; built = ('{0:yyyy-MM-dd HH:mm}' -f (Get-Date)); tuned = [bool]$tuned } |
        ConvertTo-Json | Set-Content -LiteralPath (Join-Path $new 'version.json') -Encoding UTF8
    if (Test-Path -LiteralPath $to) { Move-Item -LiteralPath $to (Join-Path $all "older-$whiskey-$stamp") }
    # (The virus scanner may still be reading the new files for a moment.)
    foreach ($try in 1..20) { try { Move-Item -LiteralPath $new $to -ErrorAction Stop; return } catch { if ($try -eq 20) { throw }; Start-Sleep -Milliseconds 500 } }
}

try {
    # Two builds at once would only get in each other's way. (Only ours count: their command names this folder's log.)
    $left = @(Get-CimInstance Win32_Process -Filter "Name='cmd.exe'" | Where-Object { $_.CommandLine -like '*cargo *' -and $_.CommandLine -like "*$here\cargo-*.log*" })
    foreach ($p in $left) {
        if (Get-Process -Id $p.ParentProcessId -ErrorAction SilentlyContinue | Where-Object ProcessName -like 'powershell*') {
            Write-Host 'Whiskey is already being built in another window. Wait until that one says ALL DONE.' -ForegroundColor Yellow
            if ($FromLauncher) { [Console]::Out.WriteLine('##error|Whiskey is already being built in another window.') }
            Finish 1
        }
        & taskkill.exe /PID $p.ProcessId /T /F 2>&1 | Out-Null
    }
    if ($left.Count) { Start-Sleep 8 }
    Set-Content -LiteralPath $log -Value 'Building Whiskey' -Encoding UTF8
    if ($left.Count) { Say 'Stopped an earlier build whose window was closed.' Yellow }
    if (Get-Process vodka, larp, game_scarlett_master -ErrorAction SilentlyContinue) { Say 'The game is running. Close it, then run this again.' Yellow; if ($FromLauncher) { [Console]::Out.WriteLine('##error|The game is running. Close it, then update again.') }; Finish 1 }
    # 1 - Build Whiskey.cmd closes the launcher's window first; the game is not running at this point.
    if (($Launcher -or $NoPause) -and $replace) { foreach ($p in @(Get-Process Whiskey -ErrorAction SilentlyContinue)) { [void]$p.CloseMainWindow(); if (-not $p.WaitForExit(8000)) { Stop-Process -Id $p.Id -Force; [void]$p.WaitForExit(3000) } } }
    if ($replace -and (Get-Process Whiskey -ErrorAction SilentlyContinue)) { Say 'The Whiskey launcher is open. Close it, then run this again.' Yellow; Finish 1 }
    # Everything started from here gives way to your other programs.
    (Get-Process -Id $PID).PriorityClass = 'BelowNormal'

    # 1. The source must be exactly the one that was packed.
    if ((Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash -ne '92556E2D0DD85DF715EECABD825241585FA03125E88ECE4410B4A498A5C2E302') { throw 'source.zip is not the one this was made for (still copying?). Tell Claude.' }

    # A pushed version only swaps the two programs. One that needs other shaders has to be built and installed at once.
    if ($Push) {
        $now = @('vodka.exe', 'Whiskey.exe' | ForEach-Object { Join-Path $here "run\$_" })
        if (@($now | Where-Object { -not (Test-Path -LiteralPath $_) }).Count) { throw 'Whiskey is not built yet. Run "1 - Build Whiskey" first.' }
        # Which of the kept versions is installed now: both programs must be the same.
        $hash = ($now | ForEach-Object { (Get-FileHash -LiteralPath $_).Hash }) -join ' '; $needs = $null; $has = $null
        foreach ($v in @(Get-ChildItem -LiteralPath (Join-Path $here 'versions') -Directory -ErrorAction SilentlyContinue)) {
            $its = @('vodka.exe', 'Whiskey.exe', 'version.json' | ForEach-Object { Join-Path $v.FullName $_ })
            if (@($its | Where-Object { -not (Test-Path -LiteralPath $_) }).Count) { continue }
            if ((($its[0..1] | ForEach-Object { (Get-FileHash -LiteralPath $_).Hash }) -join ' ') -eq $hash) { $kept = [IO.File]::ReadAllText($its[2]) | ConvertFrom-Json; $needs = $kept.shaders; $has = $kept.id }
        }
        if ($has -eq $source_id) { throw "Whiskey $whiskey is installed already. There is nothing new to push." }
        if ($needs -ne $shader_id) { throw 'This version also brings new shaders, so it cannot be pushed. Close Whiskey and run "1 - Build Whiskey" instead.' }
        Say "Building Whiskey $whiskey to push it. What you have now stays as it is." Cyan
    }

    # The testing folder this code was in before (Dec 25, for an hour) is put away.
    if ((Split-Path -Leaf $mine) -eq 'Whiskey newest' -and (Test-Path -LiteralPath (Join-Path $here 'testing'))) {
        try { [void](New-Item -ItemType Directory -Force (Join-Path $here 'old')); Move-Item -LiteralPath (Join-Path $here 'testing') (Join-Path $here ('old\testing-{0:yyyyMMdd-HHmmss}' -f (Get-Date))) -ErrorAction Stop } catch { Say 'The old testing folder is in use and stays.' }
    }

    # 2. Room.
    foreach ($d in 'C:\', 'D:\') { if (Test-Path $d) { Say ("{0} {1} GB free" -f $d, (FreeGB $d)) } }
    $work = $null
    foreach ($cand in 'D:\Whiskey', (Join-Path $here 'build')) {
        if ((Test-Path ([IO.Path]::GetPathRoot($cand))) -and ((FreeGB $cand) -ge 12 -or (Test-Path (Join-Path $cand "$out\release\vodka.exe")))) { $work = $cand; break }
    }
    if (-not $work) { throw 'The build needs 12 GB free on D: or C:.' }
    Say "Building in $work" Cyan

    Step 1 'Unpacking the update...'
    # 3. Unpack the source. (Only files that changed are written, so parts that did not change are not built again.)
    $copy = Join-Path $work 'src'
    Add-Type -AssemblyName System.IO.Compression, System.IO.Compression.FileSystem
    Add-Type -ReferencedAssemblies ([IO.Compression.ZipArchive].Assembly.Location), ([IO.Compression.ZipFile].Assembly.Location) -TypeDefinition $unpack
    $n = [WhiskeyUnpack]::Run($zip, $copy)
    Say ("Source unpacked: {0} files, {1} new or changed, {2} old ones removed." -f $n[0], $n[1], $n[2])
    # The replacement shaders are the same as in your Vodka 0.9.1, already compiled there. (Other versions: compiled here.)
    $ready = Join-Path $copy 'target\shader-replace'
    $same = (Get-Content -LiteralPath (Join-Path $inst 'CHANGELOG.md') -TotalCount 6 -ErrorAction SilentlyContinue) -match '^## 0\.9\.1 '
    if ($same -and -not (Test-Path $ready)) {
        Robo (Join-Path $inst 'shader-replace') $ready @('/E')
        Get-ChildItem -LiteralPath $ready -Recurse -File | ForEach-Object { $_.IsReadOnly = $false; $_.LastWriteTime = Get-Date }
        Say 'Finished replacement shaders taken from your Vodka 0.9.1.'
    }

    # 4. Build, with the same options as the launcher.
    $env:PATH = (Join-Path $env:USERPROFILE '.cargo\bin') + ';' + $env:PATH
    # (Given one by one, so that a folder name with a space in it stays whole.)
    # Made for the processor in this PC. (Another PC would need its own build.)
    $cpu = [string](Get-CimInstance Win32_Processor | Select-Object -First 1).Name
    $tune = $(if ($cpu -match 'Ryzen \d 3[1-9]\d\d') { 'znver2' } else { 'x86-64-v3' })
    Say "Made for: $cpu ($tune)"
    $flags = @('-C', "target-cpu=$tune")
    $notes = Join-Path $work 'train'
    # (An update brings its own notes; they take the older ones' place at the end.)
    $tuned = @((Join-Path $mine 'whiskey.profdata'), (Join-Path $here 'whiskey.profdata')) | Where-Object { Test-Path -LiteralPath $_ } | Select-Object -First 1
    $what = 'build --release --locked -p larp'
    if ($Train) {
        [void](New-Item -ItemType Directory -Force $notes)
        $flags += @('-C', "profile-generate=$notes"); $what += ' --features pgo-flush'
        Say 'This is the counting version: slow on purpose, only for one training run.' Cyan
    } elseif ($tuned) {
        # (Named by its contents: with other notes everything is built again.)
        $kept = Join-Path $work ('whiskey-{0}.profdata' -f (Get-FileHash -LiteralPath $tuned -Algorithm SHA256).Hash.Substring(0, 12).ToLower())
        # (Copied once: with a newer date on it, the compiler would build everything again.)
        if (-not (Test-Path -LiteralPath $kept) -or (Get-Item -LiteralPath $kept).Length -ne (Get-Item -LiteralPath $tuned).Length) { Copy-Item -LiteralPath $tuned $kept -Force }
        # (The limit keeps the compiler from merging hot code into functions too big to finish.)
        $flags += @('-C', "profile-use=$kept", '-C', 'llvm-args=-hot-callsite-threshold=750')
        # Joined piece by piece on all threads: as one piece, tuned, the last step did not finish in 40 minutes.
        $what = 'rustc --release --locked -p larp --bin vodka -- -C lto=thin'
        Say 'Tuned with what the training run saw.' Cyan
    } else { Say 'Not tuned yet (no training notes).' }
    $env:RUSTFLAGS = $null
    $env:CARGO_ENCODED_RUSTFLAGS = $flags -join [string][char]31
    $env:CARGO_TARGET_DIR = Join-Path $work $out
    $env:VODKA_BUILD_ID = '3f487a925aa4-20261225204149'
    if (-not $Launcher) {
    Say 'Building the game part. If it did not change this takes seconds, otherwise 10 to 20 minutes. You can keep using the PC, but not the game.' Cyan
    $code = Cargo $what (Join-Path $here 'cargo-build.log') $(if ($Train) { 'train' } elseif ($tuned) { 'tuned' } else { 'game' }) 3 82 $(if ($tuned) { 20 } else { 12 }) $(if ($tuned) { 'Building the tuned game part. The last piece takes long...' } else { 'Building the game part...' })
    if ($code -ne 0) { throw "The build failed (cargo $code). Tell Claude: cargo-build.log has the reason." }
    Say ('Built after {0:N0} minutes.' -f $clock.Elapsed.TotalMinutes) Green
    if ($tuned -and -not $Train) {
        # The training notes only count if the functions still carry the names they had then. (0.2.6 and 0.2.7 lost their tuning that way, unseen.)
        $fits = 'not checked'
        try {
            $ascii = [Text.Encoding]::GetEncoding(28591)
            $name = [regex]::Match($ascii.GetString([IO.File]::ReadAllBytes($kept)), 'Cs[0-9A-Za-z]+_8larp_gpu').Value
            if ($name) { $fits = $(if ($ascii.GetString([IO.File]::ReadAllBytes((Join-Path $work "$out\release\vodka.pdb"))).Contains($name)) { 'yes' } else { 'NO' }) }
        } catch { }
        Say "The tuning fits this version: $fits." $(if ($fits -eq 'yes') { 'Green' } else { 'Yellow' })
        if ($fits -eq 'NO') { Say 'It works, but slower than it could. Tell Claude: it needs a new training run.' Yellow }
    }

    # 5. The program with its own add-ons. What is there stays; only missing files are taken from an installed Vodka or
    #    AmericasLauncher, to save the download. Without those Whiskey fetches them itself (Get everything ready).
    [void](New-Item -ItemType Directory -Force $run)
    if (-not $Push) {
    foreach ($d in 'D3D12', 'dlss', 'dlss-int8', 'dlss-nr-compat', 'fsr', 'streamline', 'xess', 'mfg') { $from = @((Join-Path $inst $d), (Join-Path $al $d)) | Where-Object { Test-Path $_ } | Select-Object -First 1; if ($from) { Robo $from (Join-Path $run $d) @('/E', '/XC', '/XN', '/XO') } }
    foreach ($f in 'SDL3.dll', 'sdl3-license.txt', 'bindings.ini') { if (Test-Path -LiteralPath (Join-Path $run $f)) { continue }; $from = @((Join-Path $inst $f), (Join-Path $al $f)) | Where-Object { Test-Path $_ } | Select-Object -First 1; if ($from) { Copy-Item $from $run -Force } }
    $shaders = @((Join-Path $work "$out\release\shader-replace"), (Join-Path $copy 'target\shader-replace')) | Where-Object { Test-Path $_ } | Select-Object -First 1
    if (-not $shaders) { throw 'The build made no replacement shaders. Tell Claude.' }
    Robo $shaders (Join-Path $run 'shader-replace') @('/E')
    if ($replace) { Copy-Item (Join-Path $work "$out\release\vodka.exe") $run -Force }
    $pdb = Join-Path $work "$out\release\vodka.pdb"; if (Test-Path $pdb) { Copy-Item $pdb $run -Force }
    }
    Copy-Item (Join-Path $copy 'LICENSE') $run -Force
    Copy-Item (Join-Path $copy 'WHISKEY.md') $run -Force
    Say 'The game part is ready.' Green

    }
    if ($Train) {
        # The build tools counted themselves too: only the game's own notes may stay.
        Get-ChildItem -LiteralPath $notes -Filter '*.profraw' | Remove-Item -Force
        Set-Content -LiteralPath (Join-Path $here 'train-path.txt') -Value $notes -Encoding ASCII -NoNewline
        Say ('ALL DONE after {0:N0} minutes. The counting version is ready for its training run.' -f $clock.Elapsed.TotalMinutes) Green
        Finish 0
    }

    # 6. Its own shader cache folder; Test-Whiskey.ps1 fills it at the first test.
    [void](New-Item -ItemType Directory -Force $cache)
    Set-Content -LiteralPath (Join-Path $here 'cache-path.txt') -Value $cache -Encoding ASCII -NoNewline

    # 6b. The launcher. Its window is ready in source.zip; only the program around it is built here.
    Say 'Building the launcher (3 to 10 minutes) ...' Cyan
    $env:CARGO_ENCODED_RUSTFLAGS = @('-C', 'target-cpu=x86-64-v3') -join [string][char]31
    $env:CARGO_TARGET_DIR = Join-Path $work 'target-launcher'
    $code = Cargo 'build --release --locked --manifest-path launcher\src-tauri\Cargo.toml' (Join-Path $here 'cargo-launcher.log') 'launcher' 83 97 4 'Building the launcher...'
    if ($code -ne 0) { throw "The launcher could not be built (cargo $code). Tell Claude: cargo-launcher.log has the reason. The game itself is built." }
    $app = Join-Path $run 'Whiskey.exe'
    $built = Join-Path $env:CARGO_TARGET_DIR 'release\larp-launcher.exe'
    if ($replace) { Copy-Item $built $app -Force }
    Copy-Item (Join-Path $copy 'LICENSE') (Join-Path $run 'License.txt') -Force
    Copy-Item (Join-Path $copy 'WHISKEY.md') (Join-Path $run 'Credits.txt') -Force
    # It keeps its settings, logs and benchmarks in its own folder, apart from Vodka's.
    Move-Home
    $settings = Join-Path $own_home 'launcher-config.json'; $theirs = Join-Path $env:APPDATA 'app.skuza.vodka'
    if (-not (Test-Path $settings) -and (Test-Path (Join-Path $theirs 'launcher-config.json'))) {
        # The first time it starts with the settings you have in Vodka: game folder, saves, picture. Vodka's own file is only read.
        $c = [IO.File]::ReadAllText((Join-Path $theirs 'launcher-config.json')) | ConvertFrom-Json
        $c.paths.larpExe = Join-Path $run 'vodka.exe'; $c.paths.cacheDir = $cache
        [IO.File]::WriteAllText($settings, ($c | ConvertTo-Json -Depth 12), (New-Object Text.UTF8Encoding $false))
        Say 'Your Vodka settings are taken over into Whiskey (once).'
    }
    $tool = Join-Path $theirs 'benchmark-tools'
    if ((Test-Path $tool) -and -not (Test-Path (Join-Path $own_home 'benchmark-tools'))) { Robo $tool (Join-Path $own_home 'benchmark-tools') @('/E') }
    $shell = New-Object -ComObject WScript.Shell
    foreach ($place in $here, [Environment]::GetFolderPath('Desktop')) {
        $link = $shell.CreateShortcut((Join-Path $place 'Whiskey.lnk')); $link.TargetPath = $app; $link.WorkingDirectory = $run; $link.Description = 'Whiskey launcher'; $link.Save()
    }
    Say 'Launcher ready: "Whiskey" in this folder and on your desktop.' Green

    Step 98 'Finishing...'
    Keep-Version $(if ($Launcher) { Join-Path $run 'vodka.exe' } else { Join-Path $work "$out\release\vodka.exe" }) $built
    # The numbered files and scripts of the update take the place of the older ones.
    if ($mine -ne $here) { foreach ($f in Get-ChildItem -LiteralPath $mine -File | Where-Object Name -notin 'update.json', 'next.json', '8 - Build the training version.cmd', '9 - Training run.cmd', 'Update Whiskey.cmd', 'update.json.new', 'Play Whiskey.cmd') { Copy-Item -LiteralPath $f.FullName $here -Force } }

    # 6c. Offer it. (Written beside it first, so that Whiskey never reads half a file.)
    if ($Push) {
        $said = @(); $about = Join-Path $here "versions\$whiskey\version.json"
        if (Test-Path -LiteralPath $about) { $said = @(([IO.File]::ReadAllText($about) | ConvertFrom-Json).notes) }
        $offer = Join-Path $here 'updates\update.json'
        [ordered]@{ version = $whiskey; id = $source_id; shaders = $shader_id; minutes = 0; notes = $said; files = @{} } | ConvertTo-Json | Set-Content -LiteralPath "$offer.new" -Encoding UTF8
        Move-Item -LiteralPath "$offer.new" $offer -Force
        Say "Whiskey $whiskey is pushed." Green
    }

    # 7. Vodka's own tests of the part we changed.
    if ($Tests) {
        Say "Running Vodka's own tests on the part we changed (10 to 15 minutes) ..." Cyan
        $tests = Join-Path $here 'cargo-test.log'
        $code = Cargo 'test --release --locked -p larp-gpu -p larp-hle --lib -- list::thin pipeline::manifest frame:: queue:: dstorage watch:: submitzones:: copyboost:: heapfeed:: lateupload:: shadow:: heaps:: refill:: mips:: staging:: pager:: texevents:: poolheap:: abtest:: gamefirst:: cache_gc::' $tests
        $sum = (Select-String -LiteralPath $tests -Pattern '^test result:.*' | Select-Object -Last 2 | ForEach-Object { $_.Line }) -join ' | '
        if ($code -eq 0) { Say "Tests passed. $sum" Green } else { Say "Some tests did not pass (cargo $code). $sum" Yellow }
    }
    Say ($(if ($Push) { 'ALL DONE after {0:N0} minutes. Press Update in Whiskey whenever you like: it takes seconds.' } else { 'ALL DONE after {0:N0} minutes. Whiskey is built. Tell Claude.' }) -f $clock.Elapsed.TotalMinutes) Green
    Finish 0
} catch {
    Say "STOPPED: $($_.Exception.Message)" Red
    if ($FromLauncher) { [Console]::Out.WriteLine('##error|' + ($_.Exception.Message -replace '\s+', ' ')); [Console]::Out.Flush() }
    Finish 1
}
