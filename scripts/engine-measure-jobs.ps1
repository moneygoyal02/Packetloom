<#
.SYNOPSIS
    The measurements of the jobs of FFmpeg (Phase 9, subphase 9D; docs/phase-9-plan.md, section
    9): M1, M2 (S10), M3 and M4. The stand-in of the tests acts as yt-dlp, and as FFmpeg where
    the measure is the engine's own cost; the real FFmpeg of the live run (the fetched LGPL
    build, named with -Ffmpeg) makes the jobs of S10 and of the cancels. Nothing here reaches a
    network: the 512 MiB file comes from the test server on the loopback, and the media the
    jobs run on are made by hand with the real FFmpeg from its own test sources.

.DESCRIPTION
    Runs `packetloom-engine serve` on a data folder below `target\tmp`, names the stand-in as the
    user's own copy of yt-dlp (`tools.use_own`), and measures:

      M1  The worker's own cost: a remux of a 512 MiB file through the stand-in for FFmpeg,
          which writes its output step by step with a line of progress every half second over
          ten seconds; the engine's processor time and the growth of its private memory beside
          it (targets: at most 2 % of one core and 5 MB of growth).
      M2  S10: one download of 512 MiB from the test server alone, beside one remux (the real
          FFmpeg on a clip of ten minutes), and beside one transcode of sound (the real FFmpeg,
          an hour of a tone to mp3), in Economy, Balanced and Performance, three rounds each:
          the download's throughput against the download alone (the medians), the round trip
          of `downloads.get` over the engine's lines meanwhile against idle, FFmpeg's processor
          time against the cap of the mode (and the longest gap between two progress events of
          the job, against the stall limit of 120 s); then, in Balanced, two transcodes at once
          (the audit's note N3: two jobs each under a cap of 50 %).
      M3  Cancel: a transcode of the real FFmpeg cancelled ten times at random moments (the
          process gone within 500 ms, no temporary file left, the input intact).
      M4  The line: fifty remux jobs queued at once through the stand-in (the engine's memory
          under 5 MB of growth, the order kept, the events at most two a second a job).

    The results are written as `results.json` into the run's folder; the media files and the
    downloads are removed at the end.

.EXAMPLE
    powershell -ExecutionPolicy Bypass -File scripts\engine-measure-jobs.ps1 -SkipBuild -Ffmpeg target\tmp\live-jobs\data\tools\ffmpeg\9.1\ffmpeg.exe
#>
[CmdletBinding()]
param(
    # The run's folder. Below target\tmp without this.
    [string]$Folder,
    # The stand-in: the test program of the media manager's front door (`service-host`'s
    # `media` test), which acts as a tool under the tool's name. Found under target\debug
    # without this.
    [string]$StandIn,
    # The real FFmpeg of the live run (`ffmpeg.exe` of the fetched build, with `ffprobe.exe` and
    # the shared libraries beside it), for S10 and M3. Without it those two use the stand-in
    # told to burn processor time, and the media are not made.
    [string]$Ffmpeg,
    # The size of the download of M1 and of S10, in MiB.
    [int]$DownloadMiB = 512,
    # The measurements to make, of m1, m2, m3 and m4 (and n3, the two transcodes of M2 alone),
    # written with commas between them; all without this.
    [string]$Only = "m1,m2,m3,m4",
    # Where the media the real FFmpeg makes are kept between runs, so that they are made once.
    # Below target\tmp without this.
    [string]$MediaCache,
    # How many rounds of each variant S10 makes in each mode; the medians are compared.
    [int]$Rounds = 3,
    [int]$Cancels = 10,
    [int]$LineJobs = 50,
    [switch]$SkipBuild
)

. (Join-Path $PSScriptRoot "engine-common.ps1")
[System.Threading.Thread]::CurrentThread.CurrentCulture = [System.Globalization.CultureInfo]::InvariantCulture

$root = Get-RepositoryRoot
if (-not $Folder) {
    $Folder = Join-Path $root "target\tmp\measure-jobs"
}
if (-not $MediaCache) {
    $MediaCache = Join-Path $root "target\tmp\measure-jobs-media"
}
$wanted = @($Only.ToLowerInvariant().Split(",") | ForEach-Object { $_.Trim() } | Where-Object { $_ })
$engine = Join-Path $root "target\release\packetloom-engine.exe"
$server = Join-Path $root "target\release\examples\fault-server.exe"
if (-not $SkipBuild) {
    Invoke-Cargo @("build", "--release", "--package", "dlm-engine")
    Invoke-Cargo @("build", "--release", "--package", "test-support", "--example", "fault-server")
    Invoke-Cargo @("test", "--package", "service-host", "--test", "media", "--no-run")
}
foreach ($program in @($engine, $server)) {
    if (-not (Test-Path -LiteralPath $program)) {
        throw "$program has not been built"
    }
}
if (-not $StandIn) {
    $built = Get-ChildItem -LiteralPath (Join-Path $root "target\debug\build\service-host") -Recurse -Filter "media-*.exe" -ErrorAction SilentlyContinue |
        Sort-Object LastWriteTime -Descending | Select-Object -First 1
    if ($null -eq $built) {
        throw "the test program of service-host's media front door was not found under target\debug; run without -SkipBuild"
    }
    $StandIn = $built.FullName
}
if ($Ffmpeg -and -not (Test-Path -LiteralPath $Ffmpeg)) {
    throw "$Ffmpeg is not there"
}
$ffprobe = if ($Ffmpeg) { Join-Path (Split-Path -Parent $Ffmpeg) "ffprobe.exe" } else { "" }
if ($Ffmpeg -and -not (Test-Path -LiteralPath $ffprobe)) {
    throw "$ffprobe is not beside $Ffmpeg"
}

$fixtures = Join-Path $root "crates\media-manager\tests\fixtures\probe"
$mebibyte = 1024 * 1024
$bigBytes = [long]$DownloadMiB * $mebibyte
if (Test-Path -LiteralPath $Folder) {
    Remove-Item -LiteralPath $Folder -Recurse -Force
}
$bin = Join-Path $Folder "bin"
$data = Join-Path $Folder "data"
$files = Join-Path $Folder "files"
foreach ($place in @($bin, $data, $files)) {
    $null = New-Item -ItemType Directory -Force -Path $place
}
$ytDlp = Join-Path $bin "yt-dlp.exe"
$standInFfmpeg = Join-Path $bin "ffmpeg.exe"
$standInFfprobe = Join-Path $bin "ffprobe.exe"
foreach ($copy in @($ytDlp, $standInFfmpeg, $standInFfprobe)) {
    Copy-Item -LiteralPath $StandIn -Destination $copy
}
$saidVersion = (& $ytDlp --version 2>&1 | Out-String).Trim()
if ($saidVersion -ne "2026.12.12") {
    throw "the stand-in does not act as the tool: it said '$saidVersion'"
}
Copy-Item -LiteralPath (Join-Path $fixtures "video.json") -Destination (Join-Path $bin "probe.json")

$cores = [Environment]::ProcessorCount
$results = [ordered]@{
    started_at = (Get-Date).ToUniversalTime().ToString("yyyy-MM-ddTHH:mm:ssZ")
    engine = $engine
    stand_in = $StandIn
    real_ffmpeg = $(if ($Ffmpeg) { $Ffmpeg } else { "none: the stand-in burns processor time in its place" })
    download_mib = $DownloadMiB
    machine = [ordered]@{ processors = $cores }
}

function Write-Json {
    param([Parameter(Mandatory)][string]$Path, [Parameter(Mandatory)]$Value)
    [IO.File]::WriteAllText($Path, ($Value | ConvertTo-Json -Depth 10), (New-Object System.Text.UTF8Encoding($false)))
}

function Get-Median {
    param([double[]]$Values)
    $sorted = @($Values | Sort-Object)
    if ($sorted.Count -eq 0) { return 0 }
    $middle = [int][Math]::Floor($sorted.Count / 2)
    if ($sorted.Count % 2 -eq 1) { return [double]$sorted[$middle] }
    return ([double]$sorted[$middle - 1] + [double]$sorted[$middle]) / 2.0
}

function Get-PrivateBytes {
    param([Parameter(Mandatory)][System.Diagnostics.Process]$Process)
    $Process.Refresh()
    return [long]$Process.PrivateMemorySize64
}

function Get-Field {
    param($Object, [string]$Name)
    if ($null -ne $Object -and $null -ne $Object.PSObject.Properties[$Name]) { return $Object.$Name }
    return $null
}

# What the stand-in for FFmpeg is to do at its next start.
function Set-JobScript {
    param([Parameter(Mandatory)][string]$Script)
    [IO.File]::WriteAllText((Join-Path $bin "job.txt"), $Script, (New-Object System.Text.UTF8Encoding($false)))
}

# The processes of FFmpeg that run now: the real one's and the stand-in's, by name.
function Get-FfmpegProcesses {
    return @(Get-Process -Name "ffmpeg" -ErrorAction SilentlyContinue)
}

# The processor time every process of FFmpeg has used so far, summed: read while they run.
function Get-FfmpegCpuSeconds {
    $seconds = 0.0
    foreach ($process in @(Get-FfmpegProcesses)) {
        try { $seconds += $process.TotalProcessorTime.TotalSeconds } catch { }
    }
    return $seconds
}

function Wait-DownloadEnd {
    param([Parameter(Mandatory)]$Service, [Parameter(Mandatory)][long]$Id, [int]$TimeoutSeconds = 1800)
    $ending = @("completed", "failed", "stopped", "needs_attention")
    $watch = [Diagnostics.Stopwatch]::StartNew()
    while ($true) {
        $row = (Get-ServiceResult -Service $Service -Method "downloads.get" -Params @{ id = $Id }).download
        if ($ending -contains "$($row.state)" -or $watch.Elapsed.TotalSeconds -gt $TimeoutSeconds) {
            return $row
        }
        Start-Sleep -Milliseconds 100
    }
}

function Get-Job {
    param([Parameter(Mandatory)]$Service, [Parameter(Mandatory)][long]$Id)
    $listed = Get-ServiceResult -Service $Service -Method "media.jobs.list"
    return $listed.jobs | Where-Object { [long]$_.id -eq $Id } | Select-Object -First 1
}

function Wait-JobEnd {
    param([Parameter(Mandatory)]$Service, [Parameter(Mandatory)][long]$Id, [int]$TimeoutSeconds = 1800)
    $watch = [Diagnostics.Stopwatch]::StartNew()
    while ($true) {
        $job = Get-Job -Service $Service -Id $Id
        if ($null -ne $job -and @("completed", "failed", "cancelled") -contains "$($job.state)") {
            return $job
        }
        if ($watch.Elapsed.TotalSeconds -gt $TimeoutSeconds) { return $job }
        Start-Sleep -Milliseconds 100
    }
}

function Wait-JobRunning {
    param([Parameter(Mandatory)]$Service, [Parameter(Mandatory)][long]$Id, [int]$TimeoutSeconds = 60)
    $watch = [Diagnostics.Stopwatch]::StartNew()
    while ($true) {
        $job = Get-Job -Service $Service -Id $Id
        if ($null -ne $job -and @("running", "completed", "failed", "cancelled") -contains "$($job.state)") {
            return $job
        }
        if ($watch.Elapsed.TotalSeconds -gt $TimeoutSeconds) { throw "job $Id did not start within $TimeoutSeconds s" }
        Start-Sleep -Milliseconds 20
    }
}

# A file beside the stand-in, queued through it as the stand-in's own transfer of that file
# (`copy_of`), so that the engine has it on record as a completed download: the number.
function Add-FileAsDownload {
    param([Parameter(Mandatory)]$Service, [Parameter(Mandatory)][string]$Name, [string]$As = "")
    $as = if ($As) { $As } else { $Name }
    $address = "https://media.example/watch?v=$([Uri]::EscapeDataString($as))&copy_of=$([Uri]::EscapeDataString($Name))&step=4194304&ms=0"
    $null = Get-ServiceResult -Service $Service -Method "media.probe" -Params @{ url = $address }
    $queued = Get-ServiceResult -Service $Service -Method "media.enqueue" -Params @{ url = $address; folder = $files; format = "18"; file_name = $as }
    $row = Wait-DownloadEnd -Service $Service -Id ([long]$queued.id)
    if ($row.state -ne "completed") { throw "$Name was not taken up as a download: $($row.state) $($row.error)" }
    return [long]$queued.id
}

# The real FFmpeg started by hand, as the wrapper starts it, for the media of the measurements.
function Invoke-RealFfmpeg {
    param([Parameter(Mandatory)][string[]]$Arguments)
    $start = New-Object System.Diagnostics.ProcessStartInfo
    $start.FileName = $Ffmpeg
    $start.Arguments = (@($Arguments | ForEach-Object { ConvertTo-QuotedArgument $_ })) -join " "
    $start.WorkingDirectory = $bin
    $start.UseShellExecute = $false
    $start.CreateNoWindow = $true
    $start.RedirectStandardOutput = $true
    $start.RedirectStandardError = $true
    $start.EnvironmentVariables.Clear()
    $start.EnvironmentVariables["SYSTEMROOT"] = $env:SystemRoot
    $start.EnvironmentVariables["SystemDrive"] = $env:SystemDrive
    $start.EnvironmentVariables["PATH"] = (Split-Path -Parent $Ffmpeg)
    $start.EnvironmentVariables["TEMP"] = $bin
    $start.EnvironmentVariables["TMP"] = $bin
    $watch = [Diagnostics.Stopwatch]::StartNew()
    $process = [System.Diagnostics.Process]::Start($start)
    $output = $process.StandardOutput.ReadToEndAsync()
    $errors = $process.StandardError.ReadToEndAsync()
    $process.WaitForExit()
    return [pscustomobject]@{ code = $process.ExitCode; seconds = [Math]::Round($watch.Elapsed.TotalSeconds, 2); err = $errors.Result; out = $output.Result }
}

function Use-StandInFfmpeg {
    param([Parameter(Mandatory)]$Service)
    $null = Get-ServiceResult -Service $Service -Method "tools.use_own" -Params @{ tool = "ffmpeg"; path = $standInFfmpeg }
    $null = Get-ServiceResult -Service $Service -Method "tools.use_own" -Params @{ tool = "ffprobe"; path = $standInFfprobe }
}

function Use-RealFfmpeg {
    param([Parameter(Mandatory)]$Service)
    $null = Get-ServiceResult -Service $Service -Method "tools.use_own" -Params @{ tool = "ffmpeg"; path = $Ffmpeg }
    $null = Get-ServiceResult -Service $Service -Method "tools.use_own" -Params @{ tool = "ffprobe"; path = $ffprobe }
}

# The round trip of one `downloads.get`, in milliseconds, over the lines of `serve`.
function Measure-RoundTrip {
    param([Parameter(Mandatory)]$Service, [Parameter(Mandatory)][long]$Id)
    $watch = [Diagnostics.Stopwatch]::StartNew()
    $null = Get-ServiceResult -Service $Service -Method "downloads.get" -Params @{ id = $Id }
    return [double]$watch.Elapsed.TotalMilliseconds
}

$service = Start-EngineService -Path $engine -DataDir $data
$fault = $null
try {
    $hello = Send-ServiceHello -Service $service
    $results.engine_version = "$($hello.result.engine_version)"
    $own = Get-ServiceResult -Service $service -Method "tools.use_own" -Params @{ tool = "yt_dlp"; path = $ytDlp }
    $ytDlpTool = $own.tools | Where-Object { $_.tool -eq "yt_dlp" } | Select-Object -First 1
    if (-not $ytDlpTool.found -or $ytDlpTool.source -ne "own") {
        throw "the stand-in was not taken as the user's own copy: $($own | ConvertTo-Json -Compress -Depth 5)"
    }
    $null = Get-ServiceResult -Service $service -Method "settings.set" -Params @{ media = @{ acknowledged = $true }; engine = @{ download_folder = $files; mode = "performance" } }
    Use-StandInFfmpeg -Service $service

    # ---- The media of the measurements, made once by the real FFmpeg -------------------------
    if ($Ffmpeg -and (($wanted -contains "m2") -or ($wanted -contains "m3") -or ($wanted -contains "n3"))) {
        $null = New-Item -ItemType Directory -Force -Path $MediaCache
        $clipKept = Join-Path $MediaCache "clip.mp4"
        $toneKept = Join-Path $MediaCache "tone.m4a"
        $madeSeconds = @{ clip = 0; tone = 0 }
        if (-not (Test-Path -LiteralPath $clipKept) -or -not (Test-Path -LiteralPath $toneKept)) {
            Write-Host "making the media of the measurements with the real FFmpeg (kept in $MediaCache)"
            $made = Invoke-RealFfmpeg -Arguments @("-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "testsrc2=size=1280x720:rate=30", "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000", "-t", "600", "-c:v", "h264_qsv", "-global_quality", "23", "-c:a", "aac", "-b:a", "128k", "-shortest", $clipKept)
            if ($made.code -ne 0) {
                # Without Quick Sync the software encoder makes the clip.
                $made = Invoke-RealFfmpeg -Arguments @("-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "testsrc2=size=1280x720:rate=30", "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000", "-t", "600", "-c:v", "libopenh264", "-b:v", "3M", "-c:a", "aac", "-b:a", "128k", "-shortest", $clipKept)
            }
            if ($made.code -ne 0) { throw "the clip could not be made: $($made.err)" }
            $tone = Invoke-RealFfmpeg -Arguments @("-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000", "-t", "3600", "-c:a", "aac", "-b:a", "128k", $toneKept)
            if ($tone.code -ne 0) { throw "the tone could not be made: $($tone.err)" }
            $madeSeconds = @{ clip = $made.seconds; tone = $tone.seconds }
        }
        # Beside the stand-in as hard links, so that nothing is written twice.
        foreach ($medium in @("clip.mp4", "tone.m4a")) {
            $null = New-Item -ItemType HardLink -Path (Join-Path $bin $medium) -Target (Join-Path $MediaCache $medium)
        }
        $results.media = [ordered]@{
            clip = [ordered]@{ bytes = (Get-Item -LiteralPath $clipKept).Length; made_in_s = $madeSeconds.clip; what = "ten minutes of testsrc2 at 1280x720, 30 frames a second, H.264 with a sine tone as AAC" }
            tone = [ordered]@{ bytes = (Get-Item -LiteralPath $toneKept).Length; made_in_s = $madeSeconds.tone; what = "an hour of a sine tone as AAC at 128 kbit/s" }
        }
        Write-Host "  clip $($results.media.clip.bytes) bytes (made in $($madeSeconds.clip) s); tone $($results.media.tone.bytes) bytes (made in $($madeSeconds.tone) s)"
    }

    # ---- M1: the worker's own cost beside a remux of 512 MiB through the stand-in ------------
    if ($wanted -contains "m1") {
        Write-Host "M1: a remux of $bigBytes bytes through the stand-in, a line of progress every half second"
        $fault = Start-FaultServer -Path $server -Arguments @("--size", "$bigBytes", "--seed", "9100", "--threads", "8")
        $added = Get-ServiceResult -Service $service -Method "downloads.add" -Params @{ url = "$($fault.Info.url)"; options = @{ folder = $files; file_name = "big.mp4" } }
        $row = Wait-DownloadEnd -Service $service -Id ([long]$added.id)
        if ($row.state -ne "completed") { throw "the file of M1 did not arrive: $($row.state)" }
        $null = Stop-FaultServer -Server $fault
        $fault = $null
        Set-JobScript -Script "steps=20`nms=500`n"
        $before = Get-ProcessCounters -Process $service.Process
        $privateBefore = Get-PrivateBytes -Process $service.Process
        $privateMost = $privateBefore
        $watch = [Diagnostics.Stopwatch]::StartNew()
        $queued = Get-ServiceResult -Service $service -Method "media.convert" -Params @{ download = [long]$added.id; operation = "remux"; container = "mkv" }
        $job = $null
        while ($true) {
            $privateMost = [Math]::Max($privateMost, (Get-PrivateBytes -Process $service.Process))
            $job = Get-Job -Service $service -Id ([long]$queued.id)
            if ($null -ne $job -and @("completed", "failed", "cancelled") -contains "$($job.state)") { break }
            if ($watch.Elapsed.TotalSeconds -gt 600) { break }
            Start-Sleep -Milliseconds 100
        }
        $seconds = $watch.Elapsed.TotalSeconds
        $after = Get-ProcessCounters -Process $service.Process
        $privateAfter = Get-PrivateBytes -Process $service.Process
        $cpu = ($after.UserSeconds + $after.KernelSeconds) - ($before.UserSeconds + $before.KernelSeconds)
        $output = Join-Path $files "big.mkv"
        $results.m1 = [ordered]@{
            bytes = $bigBytes
            state = "$($job.state)"
            elapsed_s = [Math]::Round($seconds, 2)
            engine_cpu_s = [Math]::Round($cpu, 3)
            engine_cpu_percent_of_a_core = [Math]::Round(100.0 * $cpu / $seconds, 2)
            engine_private_before_mb = [Math]::Round($privateBefore / 1MB, 2)
            engine_private_most_mb = [Math]::Round($privateMost / 1MB, 2)
            engine_private_after_mb = [Math]::Round($privateAfter / 1MB, 2)
            engine_private_growth_mb = [Math]::Round(($privateMost - $privateBefore) / 1MB, 2)
            output_bytes = $(if (Test-Path -LiteralPath $output) { (Get-Item -LiteralPath $output).Length } else { -1 })
            targets = "at most 2 % of one core and 5 MB of growth"
        }
        Write-Host "  $($job.state) in $($results.m1.elapsed_s) s: engine cpu $($results.m1.engine_cpu_s) s ($($results.m1.engine_cpu_percent_of_a_core) % of a core), private memory grew $($results.m1.engine_private_growth_mb) MB"
        $null = Get-ServiceResult -Service $service -Method "downloads.remove" -Params @{ ids = @([long]$added.id); delete_file = $true }
        Remove-Item -LiteralPath $output -Force -ErrorAction SilentlyContinue
    }

    # ---- M4: fifty remux jobs queued at once through the stand-in ----------------------------
    if ($wanted -contains "m4") {
        Write-Host "M4: $LineJobs remux jobs queued at once through the stand-in"
        $null = Get-ServiceResult -Service $service -Method "settings.set" -Params @{ engine = @{ mode = "performance" } }
        $ids = @()
        for ($index = 1; $index -le $LineJobs; $index++) {
            $address = "https://media.example/watch?v=m4-$index&bytes=1048576&step=262144&ms=0"
            $null = Get-ServiceResult -Service $service -Method "media.probe" -Params @{ url = $address }
            $queued = Get-ServiceResult -Service $service -Method "media.enqueue" -Params @{ url = $address; folder = $files; format = "18"; file_name = "m4-$index.mp4" }
            $ids += [long]$queued.id
        }
        foreach ($id in $ids) {
            $row = Wait-DownloadEnd -Service $service -Id $id
            if ($row.state -ne "completed") { throw "a file of M4 did not arrive: $($row.state)" }
        }
        Set-JobScript -Script "steps=8`nms=250`n"
        $null = Get-ServiceResult -Service $service -Method "events.subscribe" -Params @{ topics = @("jobs") }
        $service.Events.Clear()
        $privateBefore = Get-PrivateBytes -Process $service.Process
        $privateMost = $privateBefore
        $watch = [Diagnostics.Stopwatch]::StartNew()
        $jobIds = @()
        $queueMs = @()
        foreach ($id in $ids) {
            $one = [Diagnostics.Stopwatch]::StartNew()
            $queued = Get-ServiceResult -Service $service -Method "media.convert" -Params @{ download = $id; operation = "remux"; container = "mkv" }
            $queueMs += [double]$one.Elapsed.TotalMilliseconds
            $jobIds += [long]$queued.id
        }
        $queuedAllMs = [int]$watch.ElapsedMilliseconds
        # The events as they come, until every job ended; the memory read meanwhile.
        $events = @()
        $ended = @{}
        while ($ended.Count -lt $jobIds.Count -and $watch.Elapsed.TotalSeconds -lt 900) {
            $privateMost = [Math]::Max($privateMost, (Get-PrivateBytes -Process $service.Process))
            $said = Read-ServiceLine -Service $service -TimeoutMilliseconds 200
            if ($null -ne $said -and $null -ne (Get-JsonField $said "event")) { $service.Events.Add($said) }
            while ($service.Events.Count -gt 0) {
                $event = $service.Events[0]
                $service.Events.RemoveAt(0)
                if ($event.event -ne "media.job.updated") { continue }
                $job = $event.data
                $events += [pscustomobject]@{ at = [double]$watch.Elapsed.TotalMilliseconds; id = [long]$job.id; state = "$($job.state)"; percent = (Get-Field $job "percent") }
                if (@("completed", "failed", "cancelled") -contains "$($job.state)") { $ended[[long]$job.id] = "$($job.state)" }
            }
        }
        $seconds = $watch.Elapsed.TotalSeconds
        $privateAfter = Get-PrivateBytes -Process $service.Process
        # The order: the jobs begin to run in the order they were queued.
        $started = @($events | Where-Object { $_.state -eq "running" } | Group-Object id | ForEach-Object { [pscustomobject]@{ id = [long]$_.Name; at = ($_.Group | Measure-Object at -Minimum).Minimum } } | Sort-Object at | ForEach-Object { $_.id })
        $orderKept = ($started -join ",") -eq ($jobIds -join ",")
        # The events of each job a second of its life: the running ones (the progress) against
        # the limit of two a second, and all of them.
        # The first running event is the change of state; those after it are the progress,
        # which the engine says at most every half second.
        $rates = @()
        foreach ($id in $jobIds) {
            $ofJob = @($events | Where-Object { $_.id -eq $id } | Sort-Object at)
            $running = @($ofJob | Where-Object { $_.state -eq "running" })
            if ($running.Count -lt 3) { continue }
            $progress = @($running | Select-Object -Skip 1)
            $span = ([double]$progress[-1].at - [double]$progress[0].at) / 1000.0
            $shortest = 1e9
            for ($index = 1; $index -lt $progress.Count; $index++) { $shortest = [Math]::Min($shortest, ([double]$progress[$index].at - [double]$progress[$index - 1].at) / 1000.0) }
            if ($span -le 0) { continue }
            $rates += [pscustomobject]@{ id = $id; progress_events = $progress.Count; progress_span_s = [Math]::Round($span, 2); progress_a_second = [Math]::Round(($progress.Count - 1) / $span, 2); shortest_gap_s = [Math]::Round($shortest, 3); all_events = $ofJob.Count }
        }
        $results.m4 = [ordered]@{
            jobs = $jobIds.Count
            queued_all_in_ms = $queuedAllMs
            queue_median_ms = [Math]::Round((Get-Median $queueMs), 2)
            ended = @{ completed = @($ended.Values | Where-Object { $_ -eq "completed" }).Count; failed = @($ended.Values | Where-Object { $_ -eq "failed" }).Count }
            elapsed_s = [Math]::Round($seconds, 2)
            events = $events.Count
            order_kept = $orderKept
            started_order_first_ten = @($started | Select-Object -First 10)
            progress_events_a_second_most = $(if ($rates.Count -gt 0) { ($rates | Measure-Object progress_a_second -Maximum).Maximum } else { 0 })
            progress_events_a_second_median = [Math]::Round((Get-Median @($rates | ForEach-Object { [double]$_.progress_a_second })), 2)
            shortest_gap_between_progress_events_s = $(if ($rates.Count -gt 0) { ($rates | Measure-Object shortest_gap_s -Minimum).Minimum } else { 0 })
            all_events_a_job_median = [Math]::Round((Get-Median @($rates | ForEach-Object { [double]$_.all_events })), 1)
            engine_private_before_mb = [Math]::Round($privateBefore / 1MB, 2)
            engine_private_most_mb = [Math]::Round($privateMost / 1MB, 2)
            engine_private_after_mb = [Math]::Round($privateAfter / 1MB, 2)
            engine_private_growth_mb = [Math]::Round(($privateMost - $privateBefore) / 1MB, 2)
            targets = "under 5 MB of growth; the order kept; the events at most two a second a job"
        }
        Write-Host "  $($results.m4.ended.completed) completed in $($results.m4.elapsed_s) s, queued in $queuedAllMs ms; order kept: $orderKept; progress events a second at most $($results.m4.progress_events_a_second_most) (shortest gap $($results.m4.shortest_gap_between_progress_events_s) s); memory grew $($results.m4.engine_private_growth_mb) MB"
        $null = Get-ServiceResult -Service $service -Method "events.unsubscribe" -Params @{ topics = @("jobs") }
        $null = Get-ServiceResult -Service $service -Method "downloads.remove" -Params @{ ids = $ids; delete_file = $true }
        Get-ChildItem -LiteralPath $files -Filter "m4-*" -ErrorAction SilentlyContinue | Remove-Item -Force
    }

    # ---- M3: a transcode cancelled ten times at random moments -------------------------------
    if ($wanted -contains "m3") {
        Write-Host "M3: a transcode cancelled $Cancels times at random moments"
        $null = Get-ServiceResult -Service $service -Method "settings.set" -Params @{ engine = @{ mode = "performance" } }
        $generator = New-Object System.Random(93)
        if ($Ffmpeg) {
            Use-RealFfmpeg -Service $service
            $toneId = Add-FileAsDownload -Service $service -Name "tone.m4a" -As "m3-tone.m4a"
            $input = Join-Path $files "m3-tone.m4a"
            $convert = @{ download = $toneId; operation = "convert"; audio_codec = "mp3"; quality = 128 }
            $output = Join-Path $files "m3-tone.mp3"
        } else {
            Use-StandInFfmpeg -Service $service
            Set-JobScript -Script "steps=40`nms=250`nbusy=1`n"
            $address = "https://media.example/watch?v=m3&bytes=4194304&step=262144&ms=0"
            $null = Get-ServiceResult -Service $service -Method "media.probe" -Params @{ url = $address }
            $queued = Get-ServiceResult -Service $service -Method "media.enqueue" -Params @{ url = $address; folder = $files; format = "18"; file_name = "m3.mp4" }
            $row = Wait-DownloadEnd -Service $service -Id ([long]$queued.id)
            $toneId = [long]$queued.id
            $input = Join-Path $files "m3.mp4"
            $convert = @{ download = $toneId; operation = "remux"; container = "mkv" }
            $output = Join-Path $files "m3.mkv"
        }
        $inputBytes = (Get-Item -LiteralPath $input).Length
        $inputDigest = (Get-FileHash -LiteralPath $input -Algorithm SHA256).Hash
        $cancelRounds = @()
        for ($round = 1; $round -le $Cancels; $round++) {
            $queued = Get-ServiceResult -Service $service -Method "media.convert" -Params $convert
            $null = Wait-JobRunning -Service $service -Id ([long]$queued.id)
            $moment = 300 + $generator.Next(0, 4000)
            Start-Sleep -Milliseconds $moment
            $alive = @(Get-FfmpegProcesses | ForEach-Object { $_.Id })
            $watch = [Diagnostics.Stopwatch]::StartNew()
            $answer = Get-ServiceResult -Service $service -Method "media.job.cancel" -Params @{ id = [long]$queued.id }
            $gone = -1
            while ($watch.Elapsed.TotalMilliseconds -lt 5000) {
                $left = @(Get-FfmpegProcesses | Where-Object { $alive -contains $_.Id })
                if ($left.Count -eq 0) { $gone = [int]$watch.ElapsedMilliseconds; break }
                Start-Sleep -Milliseconds 20
            }
            $job = Wait-JobEnd -Service $service -Id ([long]$queued.id) -TimeoutSeconds 30
            Start-Sleep -Milliseconds 200
            $temp = "$output.part"
            $cancelRounds += [pscustomobject][ordered]@{
                round = $round
                cancelled_after_ms = $moment
                ffmpeg_processes_at_the_cancel = $alive.Count
                process_gone_after_ms = $gone
                job_state = "$($job.state)"
                temp_left = (Test-Path -LiteralPath $temp)
                output_left = (Test-Path -LiteralPath $output)
                input_intact = ((Get-Item -LiteralPath $input).Length -eq $inputBytes -and (Get-FileHash -LiteralPath $input -Algorithm SHA256).Hash -eq $inputDigest)
            }
            Write-Host "  cancel $round after $moment ms: process gone after $gone ms, job $($job.state), temp left $($cancelRounds[-1].temp_left), input intact $($cancelRounds[-1].input_intact)"
        }
        $results.m3 = [ordered]@{
            cancels = @($cancelRounds)
            process_gone_after_ms_most = ($cancelRounds | Measure-Object process_gone_after_ms -Maximum).Maximum
            process_gone_after_ms_median = [Math]::Round((Get-Median @($cancelRounds | ForEach-Object { [double]$_.process_gone_after_ms })), 1)
            every_job_cancelled = @($cancelRounds | Where-Object { $_.job_state -ne "cancelled" }).Count -eq 0
            no_temp_left = @($cancelRounds | Where-Object { $_.temp_left }).Count -eq 0
            input_intact_every_time = @($cancelRounds | Where-Object { -not $_.input_intact }).Count -eq 0
            targets = "the process gone within 500 ms, no temporary file left, the inputs intact"
        }
        Write-Host "  processes gone within $($results.m3.process_gone_after_ms_most) ms at most; every job cancelled: $($results.m3.every_job_cancelled); no temp left: $($results.m3.no_temp_left); input intact: $($results.m3.input_intact_every_time)"
        $null = Get-ServiceResult -Service $service -Method "downloads.remove" -Params @{ ids = @($toneId); delete_file = $true }
    }

    # ---- M2 (S10): a download beside a remux, and beside a transcode, in each mode -----------
    if (($wanted -contains "m2") -or ($wanted -contains "n3")) {
        Write-Host "M2 (S10): a download of $bigBytes bytes alone, beside a remux and beside a transcode, in each mode, $Rounds round(s)"
        if ($Ffmpeg) {
            Use-RealFfmpeg -Service $service
            $clipId = Add-FileAsDownload -Service $service -Name "clip.mp4" -As "s10-clip.mp4"
            $toneId = Add-FileAsDownload -Service $service -Name "tone.m4a" -As "s10-tone.m4a"
            $toneTwoId = Add-FileAsDownload -Service $service -Name "tone.m4a" -As "s10-tone-2.m4a"
            $jobsOf = @{
                remux = @{ download = $clipId; operation = "remux"; container = "mkv" }
                transcode = @{ download = $toneId; operation = "convert"; audio_codec = "mp3"; quality = 128 }
                transcode_two = @{ download = $toneTwoId; operation = "convert"; audio_codec = "mp3"; quality = 128 }
            }
        } else {
            Use-StandInFfmpeg -Service $service
            $address = "https://media.example/watch?v=s10&bytes=67108864&step=1048576&ms=0"
            $null = Get-ServiceResult -Service $service -Method "media.probe" -Params @{ url = $address }
            $queued = Get-ServiceResult -Service $service -Method "media.enqueue" -Params @{ url = $address; folder = $files; format = "18"; file_name = "s10.mp4" }
            $null = Wait-DownloadEnd -Service $service -Id ([long]$queued.id)
            $clipId = [long]$queued.id
            $jobsOf = @{
                remux = @{ download = $clipId; operation = "remux"; container = "mkv" }
                transcode = @{ download = $clipId; operation = "convert"; audio_codec = "mp3"; quality = 128 }
                transcode_two = $null
            }
        }
        $fault = Start-FaultServer -Path $server -Arguments @("--size", "$bigBytes", "--seed", "9102", "--threads", "8")
        $plainUrl = "$($fault.Info.url)"
        $null = Get-ServiceResult -Service $service -Method "events.subscribe" -Params @{ topics = @("jobs") }
        $readings = @()
        $modes = @("economy", "balanced", "performance")
        $caps = @{ economy = 25; balanced = 50; performance = 100 }
        foreach ($mode in $(if ($wanted -contains "m2") { $modes } else { @() })) {
            $null = Get-ServiceResult -Service $service -Method "settings.set" -Params @{ engine = @{ mode = $mode } }
            Start-Sleep -Milliseconds 300
            # The round trip while nothing is at work, for the mode.
            $idle = @()
            for ($index = 0; $index -lt 20; $index++) { $idle += Measure-RoundTrip -Service $service -Id $clipId }
            $idleMedian = Get-Median $idle
            for ($round = 1; $round -le $Rounds; $round++) {
                foreach ($variant in @("solo", "remux", "transcode")) {
                    if (-not $Ffmpeg -and $variant -eq "transcode") {
                        Set-JobScript -Script "steps=40`nms=250`nbusy=1`n"
                    } elseif (-not $Ffmpeg) {
                        Set-JobScript -Script "steps=20`nms=500`n"
                    }
                    $service.Events.Clear()
                    $jobId = $null
                    $jobWatch = $null
                    if ($variant -ne "solo") {
                        $queued = Get-ServiceResult -Service $service -Method "media.convert" -Params $jobsOf[$variant]
                        $jobId = [long]$queued.id
                        $jobWatch = [Diagnostics.Stopwatch]::StartNew()
                        $null = Wait-JobRunning -Service $service -Id $jobId
                    }
                    $name = "s10-$mode-$round-$variant.bin"
                    $before = Get-ProcessCounters -Process $service.Process
                    $watch = [Diagnostics.Stopwatch]::StartNew()
                    $added = Get-ServiceResult -Service $service -Method "downloads.add" -Params @{ url = $plainUrl; options = @{ folder = $files; file_name = $name; again = $true } }
                    $trips = @()
                    $ffmpegCpu = 0.0
                    $eventTimes = @()
                    $row = $null
                    while ($true) {
                        $trips += Measure-RoundTrip -Service $service -Id ([long]$added.id)
                        $ffmpegCpu = [Math]::Max($ffmpegCpu, (Get-FfmpegCpuSeconds))
                        $said = Read-ServiceLine -Service $service -TimeoutMilliseconds 50
            if ($null -ne $said -and $null -ne (Get-JsonField $said "event")) { $service.Events.Add($said) }
                        while ($service.Events.Count -gt 0) {
                            $event = $service.Events[0]
                            $service.Events.RemoveAt(0)
                            if ($event.event -eq "media.job.updated" -and $null -ne $jobId -and [long]$event.data.id -eq $jobId) {
                                $eventTimes += [double]$watch.Elapsed.TotalMilliseconds
                            }
                        }
                        $row = (Get-ServiceResult -Service $service -Method "downloads.get" -Params @{ id = [long]$added.id }).download
                        if (@("completed", "failed", "stopped", "needs_attention") -contains "$($row.state)") { break }
                        if ($watch.Elapsed.TotalSeconds -gt 900) { break }
                        Start-Sleep -Milliseconds 50
                    }
                    $downloadSeconds = $watch.Elapsed.TotalSeconds
                    $after = Get-ProcessCounters -Process $service.Process
                    $engineCpu = ($after.UserSeconds + $after.KernelSeconds) - ($before.UserSeconds + $before.KernelSeconds)
                    # The job runs on after the download: followed to its end, its processor time
                    # read while it runs, its events timed.
                    $jobState = ""
                    $jobSeconds = 0
                    if ($null -ne $jobId) {
                        while ($true) {
                            $ffmpegCpu = [Math]::Max($ffmpegCpu, (Get-FfmpegCpuSeconds))
                            $said = Read-ServiceLine -Service $service -TimeoutMilliseconds 50
            if ($null -ne $said -and $null -ne (Get-JsonField $said "event")) { $service.Events.Add($said) }
                            while ($service.Events.Count -gt 0) {
                                $event = $service.Events[0]
                                $service.Events.RemoveAt(0)
                                if ($event.event -eq "media.job.updated" -and [long]$event.data.id -eq $jobId) {
                                    $eventTimes += [double]$watch.Elapsed.TotalMilliseconds
                                }
                            }
                            $job = Get-Job -Service $service -Id $jobId
                            if ($null -ne $job -and @("completed", "failed", "cancelled") -contains "$($job.state)") { $jobState = "$($job.state)"; break }
                            if ($jobWatch.Elapsed.TotalSeconds -gt 900) { break }
                            Start-Sleep -Milliseconds 50
                        }
                        $jobSeconds = $jobWatch.Elapsed.TotalSeconds
                    }
                    $gaps = @()
                    for ($index = 1; $index -lt $eventTimes.Count; $index++) { $gaps += ($eventTimes[$index] - $eventTimes[$index - 1]) }
                    $reading = [ordered]@{
                        mode = $mode
                        round = $round
                        variant = $variant
                        download_state = "$($row.state)"
                        download_s = [Math]::Round($downloadSeconds, 3)
                        throughput_mib_s = [Math]::Round($bigBytes / $mebibyte / $downloadSeconds, 1)
                        round_trip_median_ms = [Math]::Round((Get-Median $trips), 2)
                        round_trip_most_ms = [Math]::Round(($trips | Measure-Object -Maximum).Maximum, 2)
                        round_trip_idle_median_ms = [Math]::Round($idleMedian, 2)
                        engine_cpu_s = [Math]::Round($engineCpu, 3)
                        job_state = $jobState
                        job_s = [Math]::Round($jobSeconds, 2)
                        ffmpeg_cpu_s = [Math]::Round($ffmpegCpu, 3)
                        ffmpeg_share_of_the_machine_percent = $(if ($jobSeconds -gt 0) { [Math]::Round(100.0 * $ffmpegCpu / $jobSeconds / $cores, 2) } else { 0 })
                        cap_of_the_mode_percent = $caps[$mode]
                        job_events = $eventTimes.Count
                        longest_gap_between_events_s = $(if ($gaps.Count -gt 0) { [Math]::Round(($gaps | Measure-Object -Maximum).Maximum / 1000.0, 2) } else { 0 })
                    }
                    $readings += [pscustomobject]$reading
                    Write-Host "  $mode round $round $variant`: download $($reading.download_s) s ($($reading.throughput_mib_s) MiB/s), round trip $($reading.round_trip_median_ms) ms (idle $($reading.round_trip_idle_median_ms)), job $jobState in $($reading.job_s) s with ffmpeg cpu $($reading.ffmpeg_cpu_s) s ($($reading.ffmpeg_share_of_the_machine_percent) % of the machine, cap $($caps[$mode]) %), longest gap $($reading.longest_gap_between_events_s) s"
                    $null = Get-ServiceResult -Service $service -Method "downloads.remove" -Params @{ ids = @([long]$added.id); delete_file = $true }
                    Remove-Item -LiteralPath (Join-Path $files $name) -Force -ErrorAction SilentlyContinue
                    Get-ChildItem -LiteralPath $files -Filter "s10-*.mkv" -ErrorAction SilentlyContinue | Remove-Item -Force
                    Get-ChildItem -LiteralPath $files -Filter "s10-*.mp3" -ErrorAction SilentlyContinue | Remove-Item -Force
                }
            }
        }
        # N3: two transcodes at once in Balanced, each under its own cap of 50 %.
        $n3 = $null
        if ($null -ne $jobsOf.transcode_two) {
            $null = Get-ServiceResult -Service $service -Method "settings.set" -Params @{ engine = @{ mode = "balanced" } }
            Start-Sleep -Milliseconds 300
            $first = Get-ServiceResult -Service $service -Method "media.convert" -Params $jobsOf.transcode
            $second = Get-ServiceResult -Service $service -Method "media.convert" -Params $jobsOf.transcode_two
            $watch = [Diagnostics.Stopwatch]::StartNew()
            $ffmpegCpu = 0.0
            $most = 0
            while ($true) {
                $processes = @(Get-FfmpegProcesses)
                $most = [Math]::Max($most, $processes.Count)
                $ffmpegCpu = [Math]::Max($ffmpegCpu, (Get-FfmpegCpuSeconds))
                $one = Get-Job -Service $service -Id ([long]$first.id)
                $two = Get-Job -Service $service -Id ([long]$second.id)
                $done = @(@($one, $two) | Where-Object { $null -ne $_ -and @("completed", "failed", "cancelled") -contains "$($_.state)" })
                if ($done.Count -eq 2 -or $watch.Elapsed.TotalSeconds -gt 900) { break }
                Start-Sleep -Milliseconds 100
            }
            $n3 = [ordered]@{
                mode = "balanced"
                jobs = 2
                processes_at_once_most = $most
                elapsed_s = [Math]::Round($watch.Elapsed.TotalSeconds, 2)
                ffmpeg_cpu_s_both = [Math]::Round($ffmpegCpu, 3)
                combined_share_of_the_machine_percent = [Math]::Round(100.0 * $ffmpegCpu / $watch.Elapsed.TotalSeconds / $cores, 2)
                note = "each job is under its own cap of 50 % of the machine: two at once may take the whole of it (the audit's note N3)"
            }
            Write-Host "  N3: two transcodes at once in Balanced: $($n3.processes_at_once_most) processes at most, ffmpeg cpu $($n3.ffmpeg_cpu_s_both) s in $($n3.elapsed_s) s ($($n3.combined_share_of_the_machine_percent) % of the machine)"
            Get-ChildItem -LiteralPath $files -Filter "s10-*.mp3" -ErrorAction SilentlyContinue | Remove-Item -Force
        }
        $null = Get-ServiceResult -Service $service -Method "events.unsubscribe" -Params @{ topics = @("jobs") }
        $null = Stop-FaultServer -Server $fault
        $fault = $null
        $summary = @()
        foreach ($mode in $modes) {
            $solo = Get-Median @($readings | Where-Object { $_.mode -eq $mode -and $_.variant -eq "solo" } | ForEach-Object { [double]$_.throughput_mib_s })
            foreach ($variant in @("remux", "transcode")) {
                $of = @($readings | Where-Object { $_.mode -eq $mode -and $_.variant -eq $variant })
                $beside = Get-Median @($of | ForEach-Object { [double]$_.throughput_mib_s })
                $summary += [ordered]@{
                    mode = $mode
                    variant = $variant
                    solo_throughput_median_mib_s = [Math]::Round($solo, 1)
                    beside_throughput_median_mib_s = [Math]::Round($beside, 1)
                    delta_percent = $(if ($solo -gt 0) { [Math]::Round(100.0 * ($beside - $solo) / $solo, 1) } else { 0 })
                    round_trip_median_ms = [Math]::Round((Get-Median @($of | ForEach-Object { [double]$_.round_trip_median_ms })), 2)
                    round_trip_idle_median_ms = [Math]::Round((Get-Median @($of | ForEach-Object { [double]$_.round_trip_idle_median_ms })), 2)
                    ffmpeg_share_of_the_machine_median_percent = [Math]::Round((Get-Median @($of | ForEach-Object { [double]$_.ffmpeg_share_of_the_machine_percent })), 2)
                    cap_of_the_mode_percent = $caps[$mode]
                    longest_gap_between_events_s = $(if ($of.Count -gt 0) { ($of | Measure-Object longest_gap_between_events_s -Maximum).Maximum } else { 0 })
                }
            }
        }
        $results.m2 = [ordered]@{
            bytes = $bigBytes
            rounds = $Rounds
            readings = @($readings)
            summary = @($summary)
            n3 = $n3
            targets = "the download within 10 % of alone in Balanced and Performance; the round trip within 2 ms of idle; FFmpeg's share under the cap; no gap near the stall limit of 120 s"
        }
        $null = Get-ServiceResult -Service $service -Method "downloads.remove" -Params @{ ids = @(@($clipId) + @($(if ($null -ne $toneId) { $toneId })) + @($(if ($null -ne $toneTwoId) { $toneTwoId })) | Where-Object { $null -ne $_ }); delete_file = $true }
    }

    $ending = Stop-EngineService -Service $service
    $results.engine_exit = $ending.ExitCode
} catch {
    $results.failure = "$_ (line $($_.InvocationInfo.ScriptLineNumber))"
    Write-Host "FAILED: $_ (line $($_.InvocationInfo.ScriptLineNumber))"
    if (-not $service.Process.HasExited) {
        Stop-EngineServiceByForce -Service $service
    }
} finally {
    if ($null -ne $fault) { $null = Stop-FaultServer -Server $fault }
}
Remove-Item -LiteralPath $files -Recurse -Force -ErrorAction SilentlyContinue
foreach ($medium in @("clip.mp4", "tone.m4a")) {
    Remove-Item -LiteralPath (Join-Path $bin $medium) -Force -ErrorAction SilentlyContinue
}
$results.ended_at = (Get-Date).ToUniversalTime().ToString("yyyy-MM-ddTHH:mm:ssZ")
Write-Json -Path (Join-Path $Folder "results.json") -Value $results
Write-Host "results: $(Join-Path $Folder 'results.json')"
if ($results.Contains("failure")) { exit 1 }
