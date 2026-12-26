param([string]$Project,[string]$Root,[string]$Version)
$ErrorActionPreference = 'Stop'
$ci = [cultureinfo]::InvariantCulture
function Num($value, $digits = 1) {
    if ($null -eq $value) { return 'n/a' }
    ([double]$value).ToString("N$digits",$ci)
}
function MedianFps($summary) {
    if ($summary.frametime_p50_ms -gt 0) { Num (1000 / $summary.frametime_p50_ms) } else { 'n/a' }
}
$sha = [Security.Cryptography.SHA256]::Create()
$stream = [IO.File]::OpenRead((Join-Path $Root 'release/vodka.exe'))
try { $hash = [BitConverter]::ToString($sha.ComputeHash($stream)).Replace('-','') }
finally { $stream.Dispose(); $sha.Dispose() }
$results = Join-Path $Project 'Whiskey/results'
$runs = @(foreach ($file in Get-ChildItem $results -Recurse -Filter run.json -File) {
    try { $run = [IO.File]::ReadAllText($file.FullName) | ConvertFrom-Json } catch { continue }
    if ($run.status -eq 'complete' -and $run.build.executable_sha256 -eq $hash -and $run.summary.samples -gt 0) {
        [pscustomobject]@{run=$run;dir=$file.Directory; time=[datetimeoffset]$run.finished_utc}
    }
})
$selected = $runs | Sort-Object time -Descending | Select-Object -First 1
$logs = Join-Path $Project 'Whiskey/logs'
$pcLogs = @(Get-ChildItem $logs -File -Filter 'pc-*.txt' -ErrorAction SilentlyContinue | Sort-Object Name -Descending)
$cpuPrefix = ''
foreach ($log in $pcLogs) {
    $header = @(Get-Content -LiteralPath $log.FullName -TotalCount 4)
    if ($header.Count -lt 3 -or !$header[0].StartsWith("Whiskey $Version PC log,")) { continue }
    if ($header[2] -match '^Processor: (.+), (\d+) threads\s*$') {
        $cpuPrefix = "$($Matches[1]) ($($Matches[2]) threads), "
        break
    }
}
$lines = New-Object 'System.Collections.Generic.List[string]'
$lines.Add("# Whiskey $Version benchmark")
$lines.Add('')
if ($selected) {
    $run = $selected.run; $s = $run.summary
    $lines.Add("Latest completed **$($run.track.name)** run matching the released runtime's SHA-256. Finished $($selected.time.UtcDateTime.ToString('yyyy-MM-dd HH:mm')) UTC.")
    $lines.Add('')
    $low = 'n/a'
    $csv = Get-ChildItem $selected.dir.FullName -Recurse -Filter frames.csv -File | Select-Object -First 1
    if ($csv) {
        $times = @(Import-Csv $csv.FullName | Where-Object { $_.swap_chain -eq $s.swap_chain -and $_.frametime_ms -match '^\d+(\.\d+)?$' } | ForEach-Object { [double]::Parse($_.frametime_ms,$ci) } | Where-Object {$_ -gt 0} | Sort-Object -Descending)
        if ($times.Count -eq $s.samples) {
            $slow = $times | Select-Object -First ([Math]::Ceiling($times.Count * 0.01)) | Measure-Object -Average
            $low = Num (1000 / $slow.Average)
        }
    }
    $lines.Add('| Average FPS | Median FPS | 1% low FPS | P95 frame time | P99 frame time |')
    $lines.Add('| ---: | ---: | ---: | ---: | ---: |')
    $lines.Add("| **$(Num $s.fps_mean)** | **$(MedianFps $s)** | **$low** | $(Num $s.frametime_p95_ms) ms | $(Num $s.frametime_p99_ms) ms |")
    $lines.Add('')
    $vrfile = Get-ChildItem $selected.dir.FullName -Recurse -Filter vram-observed.json -File | Select-Object -First 1
    if ($vrfile) {
        $v = [IO.File]::ReadAllText($vrfile.FullName) | ConvertFrom-Json
        $lines.Add("**Test settings:** ${cpuPrefix}$($v.gpu), $($v.resolution), $($v.console), $($v.upscaler) $($v.upscalerMode), frame generation $($v.frameGeneration).")
    }
    $lines.Add('<!-- overview:end -->')
    $lines.Add('')
    $lines.Add("Across $(Num $s.samples 0) timed frames: median frame time **$(Num $s.frametime_p50_ms) ms**. Equal-weight average of pass FPS: **$(Num $s.fps_mean_of_passes) FPS**. Median FPS is 1,000 divided by median frame time in milliseconds. The 1% low uses 1,000 divided by the mean frame time of the slowest 1% of frames, rounded up to a whole frame.")
    $lines.Add('')
    $lines.Add('| Pass / route | Frames | Average FPS | Median FPS | P50 ms | P95 ms | P99 ms |')
    $lines.Add('| --- | ---: | ---: | ---: | ---: | ---: | ---: |')
    foreach ($pass in $run.passes) {
        $ps = $pass.summary
        if ($ps.samples -gt 0) { $lines.Add("| $($pass.index). $($pass.part) | $(Num $ps.samples 0) | $(Num $ps.fps_mean) | $(MedianFps $ps) | $(Num $ps.frametime_p50_ms) | $(Num $ps.frametime_p95_ms) | $(Num $ps.frametime_p99_ms) |") }
    }
    if ($vrfile) {
        $lines.Add('');$lines.Add("**Benchmark VRAM:** median $(Num $v.medianUsedMb 0) MB, peak $(Num $v.peakUsedMb 0) MB, median budget $(Num $v.medianBudgetMb 0) MB. Over-target samples: $(Num $v.overTargetSamples 0) of $(Num $v.totalSamples 0).")
    }
} else {
    $lines.Add('No completed benchmark matching this release binary was found in the saved results.')
    $lines.Add('<!-- overview:end -->')
}

foreach ($f in $pcLogs) {
    $text = [IO.File]::ReadAllText($f.FullName)
    $match = [regex]::Match($text, ('(?m)^Whiskey ' + [regex]::Escape($Version) + ' PC log, started ([0-9-]+ [0-9:]+)'))
    if (!$match.Success -or $text -notmatch '(?m)^Recorded (\d+) minutes?, one measurement every (\d+) seconds?') { continue }
    $duration=$Matches[1];$interval=$Matches[2]
    if ($text -notmatch '(?m)^Game: ([\d.]+) fps on average, ([\d.]+) in the slowest 5 seconds\. (\d+) stutters longer than 100 ms \(([\d.]+) a minute\), the longest ([\d.]+) ms') { continue }
    $lines.Add('');$lines.Add('## Latest completed PC session for this version');$lines.Add('')
    $lines.Add("Separate session, started $($match.Groups[1].Value) (local log time). Recorded $duration minutes at $interval-second intervals.")
    $lines.Add('');$lines.Add('| PC log metric | Measurement |');$lines.Add('| --- | --- |')
    $lines.Add("| Average / slowest five-second window | $($Matches[1]) / $($Matches[2]) FPS |")
    $lines.Add("| Stutters over 100 ms | $($Matches[3]) ($($Matches[4])/min), longest $($Matches[5]) ms |")
    if ($text -match '(?m)^Processor \(([^)]+)\): ([\d.]+)% busy\. The game used ([\d.]+)%, everything else ([\d.]+)%') {
        $lines.Add("| CPU | $($Matches[1]), $($Matches[2])% busy ($($Matches[3])% game, $($Matches[4])% other) |")
    }
    if ($text -match '(?m)^Graphics card \(([^)]+)\): ([\d.]+)% busy, up to ([\d.]+) [^\r\n]*?C and ([\d.]+) of ([\d.]+) W\. Its memory: ([\d.]+) of ([\d.]+) GB') {
        $lines.Add("| GPU | $($Matches[1]), $($Matches[2])% busy, peak $($Matches[3]) °C and $($Matches[4]) W (limit $($Matches[5]) W) |")
        $lines.Add("| Peak GPU memory | $($Matches[6]) of $($Matches[7]) GB |")
    }
    if ($text -match '(?m)^Memory: at least ([\d.]+) of ([\d.]+) GB stayed free\. The game used up to ([\d.]+) GB') {
        $lines.Add("| System memory | $($Matches[3]) GB peak game usage, $($Matches[1]) GB minimum free of $($Matches[2]) GB |")
    }
    $disks=[regex]::Matches($text,'[A-Z]: (\d+)% busy \(at most (\d+)%\), slowest read (\d+) ms')
    $i=0; foreach($disk in $disks){$i++; $lines.Add("| Disk $i | $($disk.Groups[1].Value)% busy, peak $($disk.Groups[2].Value)%, slowest read $($disk.Groups[3].Value) ms |")}
    $bound=[regex]::Match($text,'(?m)^What held the game back: ([^\r\n]+)')
    if($bound.Success){
        $parts=@([regex]::Matches($bound.Groups[1].Value,'(?i)(processor|graphics card|disk|memory) \(([\d.]+)% of the time\)')|ForEach-Object {"$($_.Groups[1].Value) $($_.Groups[2].Value)%"})
        if($parts.Count){$lines.Add("| Bottleneck estimate from logger | $($parts -join ', ') |")}
    }
    break
}
[IO.File]::WriteAllText((Join-Path $Root 'docs/BENCHMARK.md'),($lines -join "`n")+"`n",(New-Object Text.UTF8Encoding($false)))
