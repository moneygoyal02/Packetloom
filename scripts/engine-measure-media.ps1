<#
.SYNOPSIS
    The measurements of the media manager with the stand-in for yt-dlp (Phase 8, subphase 8H;
    docs/phase-8-plan.md, section 9): M1, M2, M3 and M5. Nothing here reaches a network: the
    stand-in answers from fixtures beside it, and the one file of M5 comes from the test server
    on the loopback.

.DESCRIPTION
    Runs `packetloom-engine serve` on a data folder below `target\tmp`, names the stand-in as
    the user's own copy of yt-dlp (`tools.use_own`), and measures:

      M1  `media.probe` fifty times with the stand-in answering at once, the median of the
          whole, against the stand-in started by hand fifty times: the engine's own cost is the
          difference of the medians (target: at most 50 ms).
      M2  A delegated transfer of 512 MiB through the stand-in, which writes the file in steps
          of a mebibyte with a line of progress for each, at the tool's rate: the engine's
          processor time per GiB and the growth of its private memory (targets: at most 5 % of
          a core, at most 5 MB).
      M3  A playlist of 1,000 items imported from a fixture, the first page of its items, and
          the line queuing 50 of them: the times and the engine's memory (targets: the import
          under 2 s beyond the tool's own run, a page under 200 ms, the line's memory under
          10 MB).
      M5  A plain file of 512 MiB from the test server, once as an ordinary download and once
          queued through `media.enqueue` as a native transfer: the engine's processor time per
          GiB and the elapsed time of each (targets: within 10 % and 5 % of each other).

    The results are written as `results.json` into the run's folder. The files of the
    transfers are removed at the end.

.EXAMPLE
    powershell -ExecutionPolicy Bypass -File scripts\engine-measure-media.ps1 -SkipBuild
#>
[CmdletBinding()]
param(
    # The run's folder. Below target\tmp without this.
    [string]$Folder,
    # The stand-in: the test program of the media manager's front door (`service-host`'s
    # `media` test), which acts as the tool under the tool's name. Found under target\debug
    # without this.
    [string]$StandIn,
    # Scales the sizes of M2 and M5 (1.0 is 512 MiB) for a quick run of the script itself.
    [double]$Scale = 1.0,
    [int]$Probes = 50,
    # The measurements to make, of m1, m2, m3 and m5, written with commas between them; all
    # without this.
    [string]$Only = "m1,m2,m3,m5",
    # How many times each of M5's two transfers is made, the two taking turns; the medians are
    # compared.
    [int]$Rounds = 1,
    [switch]$SkipBuild
)

. (Join-Path $PSScriptRoot "engine-common.ps1")
[System.Threading.Thread]::CurrentThread.CurrentCulture = [System.Globalization.CultureInfo]::InvariantCulture

$root = Get-RepositoryRoot
if (-not $Folder) {
    $Folder = Join-Path $root "target\tmp\measure-media"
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

$fixtures = Join-Path $root "crates\media-manager\tests\fixtures\probe"
$mebibyte = 1024 * 1024
$bigBytes = [long](512 * $mebibyte * $Scale)
if (Test-Path -LiteralPath $Folder) {
    Remove-Item -LiteralPath $Folder -Recurse -Force
}
$bin = Join-Path $Folder "bin"
$data = Join-Path $Folder "data"
$files = Join-Path $Folder "files"
foreach ($place in @($bin, $data, $files)) {
    $null = New-Item -ItemType Directory -Force -Path $place
}
$tool = Join-Path $bin "yt-dlp.exe"
Copy-Item -LiteralPath $StandIn -Destination $tool
$saidVersion = (& $tool --version 2>&1 | Out-String).Trim()
if ($saidVersion -ne "2026.12.12") {
    throw "the stand-in does not act as the tool: it said '$saidVersion'"
}
Copy-Item -LiteralPath (Join-Path $fixtures "video.json") -Destination (Join-Path $bin "probe.json")

$results = [ordered]@{
    started_at = (Get-Date).ToUniversalTime().ToString("yyyy-MM-ddTHH:mm:ssZ")
    engine = $engine
    stand_in = $StandIn
    scale = $Scale
    machine = [ordered]@{
        processors = [Environment]::ProcessorCount
    }
}
$machineAtFirst = Get-MachineReading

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

# The stand-in started by hand as the wrapper starts it, timed: the tool's own run.
function Measure-ToolByHand {
    param([Parameter(Mandatory)][string[]]$Arguments)
    $start = New-Object System.Diagnostics.ProcessStartInfo
    $start.FileName = $tool
    $start.Arguments = (@($Arguments | ForEach-Object { ConvertTo-QuotedArgument $_ })) -join " "
    $start.WorkingDirectory = $bin
    $start.UseShellExecute = $false
    $start.CreateNoWindow = $true
    $start.RedirectStandardOutput = $true
    $start.RedirectStandardError = $true
    $watch = [Diagnostics.Stopwatch]::StartNew()
    $process = [System.Diagnostics.Process]::Start($start)
    $output = $process.StandardOutput.ReadToEndAsync()
    $errors = $process.StandardError.ReadToEndAsync()
    $process.WaitForExit()
    $null = $output.Result
    $null = $errors.Result
    return [double]$watch.Elapsed.TotalMilliseconds
}

# A download followed by asking after it twice a second until it ends.
function Wait-DownloadEnd {
    param([Parameter(Mandatory)]$Service, [Parameter(Mandatory)][long]$Id, [int]$TimeoutSeconds = 1800)
    $ending = @("completed", "failed", "stopped", "needs_attention")
    $watch = [Diagnostics.Stopwatch]::StartNew()
    while ($true) {
        $row = (Get-ServiceResult -Service $Service -Method "downloads.get" -Params @{ id = $Id }).download
        if ($ending -contains "$($row.state)" -or $watch.Elapsed.TotalSeconds -gt $TimeoutSeconds) {
            return $row
        }
        Start-Sleep -Milliseconds 500
    }
}

$fixedFlags = @("--ignore-config", "--no-plugin-dirs", "--no-remote-components", "--no-cache-dir", "--color", "never", "--encoding", "utf-8", "--no-overwrites", "--socket-timeout", "30", "--retries", "3")

$service = Start-EngineService -Path $engine -DataDir $data
$fault = $null
try {
    $hello = Send-ServiceHello -Service $service
    $results.engine_version = "$($hello.result.engine_version)"
    $own = Get-ServiceResult -Service $service -Method "tools.use_own" -Params @{ tool = "yt_dlp"; path = $tool }
    $ytDlp = $own.tools | Where-Object { $_.tool -eq "yt_dlp" } | Select-Object -First 1
    if (-not $ytDlp.found -or $ytDlp.source -ne "own") {
        throw "the stand-in was not taken as the user's own copy: $($own | ConvertTo-Json -Compress -Depth 5)"
    }
    $null = Get-ServiceResult -Service $service -Method "settings.set" -Params @{ media = @{ acknowledged = $true }; engine = @{ download_folder = $files } }

    # ---- M1: the probe's time, the stand-in answering at once -------------------------------
    if ($wanted -contains "m1") {
    Write-Host "M1: $Probes probes through the engine, and the stand-in by hand"
    $throughEngine = @()
    for ($index = 1; $index -le $Probes; $index++) {
        $watch = [Diagnostics.Stopwatch]::StartNew()
        $answer = Get-ServiceResult -Service $service -Method "media.probe" -Params @{ url = "https://media.example/watch?v=m1-$index" }
        $throughEngine += [double]$watch.Elapsed.TotalMilliseconds
        if ($answer.kind -ne "single") { throw "the probe answered $($answer.kind)" }
    }
    $byHand = @()
    for ($index = 1; $index -le $Probes; $index++) {
        $byHand += Measure-ToolByHand -Arguments ($fixedFlags + @("--dump-single-json", "--no-playlist", "--flat-playlist", "-f", "bestvideo+bestaudio/best", "--", "https://media.example/watch?v=m1-$index"))
    }
    $results.m1 = [ordered]@{
        probes = $Probes
        through_engine_median_ms = [Math]::Round((Get-Median $throughEngine), 1)
        through_engine_min_ms = [Math]::Round(($throughEngine | Measure-Object -Minimum).Minimum, 1)
        through_engine_max_ms = [Math]::Round(($throughEngine | Measure-Object -Maximum).Maximum, 1)
        tool_by_hand_median_ms = [Math]::Round((Get-Median $byHand), 1)
        engine_own_cost_ms = [Math]::Round((Get-Median $throughEngine) - (Get-Median $byHand), 1)
        target_ms = 50
    }
    Write-Host "  median through the engine $($results.m1.through_engine_median_ms) ms, the stand-in by hand $($results.m1.tool_by_hand_median_ms) ms: the engine's own $($results.m1.engine_own_cost_ms) ms"
    }

    # ---- M2: the engine beside a delegated transfer -----------------------------------------
    $gib = $bigBytes / (1024.0 * 1024.0 * 1024.0)
    if ($wanted -contains "m2") {
    Write-Host "M2: a delegated transfer of $bigBytes bytes through the stand-in"
    $address = "https://media.example/watch?v=m2&bytes=$bigBytes&step=$mebibyte&ms=10"
    $null = Get-ServiceResult -Service $service -Method "media.probe" -Params @{ url = $address }
    $before = Get-ProcessCounters -Process $service.Process
    $privateBefore = Get-PrivateBytes -Process $service.Process
    $watch = [Diagnostics.Stopwatch]::StartNew()
    $queued = Get-ServiceResult -Service $service -Method "media.enqueue" -Params @{ url = $address; folder = $files; format = "18" }
    $toolCpu = 0.0
    $privateMost = $privateBefore
    $row = $null
    while ($true) {
        $row = (Get-ServiceResult -Service $service -Method "downloads.get" -Params @{ id = [long]$queued.id }).download
        foreach ($child in @(Get-Process -Name "yt-dlp" -ErrorAction SilentlyContinue)) {
            try { $toolCpu = [Math]::Max($toolCpu, $child.TotalProcessorTime.TotalSeconds) } catch { }
        }
        $privateMost = [Math]::Max($privateMost, (Get-PrivateBytes -Process $service.Process))
        if (@("completed", "failed", "stopped", "needs_attention") -contains "$($row.state)") { break }
        if ($watch.Elapsed.TotalSeconds -gt 1800) { break }
        Start-Sleep -Milliseconds 250
    }
    $seconds = $watch.Elapsed.TotalSeconds
    $after = Get-ProcessCounters -Process $service.Process
    $privateAfter = Get-PrivateBytes -Process $service.Process
    $cpu = ($after.UserSeconds + $after.KernelSeconds) - ($before.UserSeconds + $before.KernelSeconds)
    $results.m2 = [ordered]@{
        bytes = $bigBytes
        state = "$($row.state)"
        downloaded_size = $row.downloaded_size
        elapsed_s = [Math]::Round($seconds, 2)
        engine_cpu_s = [Math]::Round($cpu, 3)
        engine_cpu_per_gib_s = [Math]::Round($cpu / $gib, 3)
        engine_cpu_percent_of_a_core = [Math]::Round(100.0 * $cpu / $seconds, 2)
        engine_private_before_mb = [Math]::Round($privateBefore / 1MB, 2)
        engine_private_after_mb = [Math]::Round($privateAfter / 1MB, 2)
        engine_private_most_mb = [Math]::Round($privateMost / 1MB, 2)
        engine_private_growth_mb = [Math]::Round(($privateMost - $privateBefore) / 1MB, 2)
        tool_cpu_s_seen = [Math]::Round($toolCpu, 3)
        targets = "at most 5 % of a core and 5 MB of growth"
    }
    Write-Host "  $($row.state) in $($results.m2.elapsed_s) s: engine cpu $($results.m2.engine_cpu_s) s ($($results.m2.engine_cpu_percent_of_a_core) % of a core, $($results.m2.engine_cpu_per_gib_s) s/GiB), private memory grew $($results.m2.engine_private_growth_mb) MB"
    Remove-Item -LiteralPath (Join-Path $files $row.file_name) -Force -ErrorAction SilentlyContinue
    }

    # ---- M3: a playlist of 1,000 items ------------------------------------------------------
    if ($wanted -contains "m3") {
    Write-Host "M3: a playlist of 1,000 items, its first page, and the line queuing 50"
    $entries = @()
    for ($index = 1; $index -le 1000; $index++) {
        $entries += [ordered]@{
            _type = "url"
            id = "p$index"
            url = "https://media.example/watch?v=p$index&bytes=100000&step=50000&ms=5"
            title = "Item $index of the measured playlist"
            duration = 60 + $index
        }
    }
    $playlist = [ordered]@{
        id = "PL-measured"
        title = "A playlist of a thousand items"
        uploader = "Town Archive"
        webpage_url = "https://media.example/playlist?list=PL-measured"
        extractor = "youtube:tab"
        _type = "playlist"
        playlist_count = 1000
        entries = $entries
    }
    [IO.File]::WriteAllText((Join-Path $bin "playlist.json"), ($playlist | ConvertTo-Json -Depth 5 -Compress), (New-Object System.Text.UTF8Encoding($false)))
    $importByHand = @()
    for ($index = 1; $index -le 5; $index++) {
        $importByHand += Measure-ToolByHand -Arguments ($fixedFlags + @("--dump-single-json", "--flat-playlist", "--playlist-items", "1:5000", "--", "https://media.example/playlist?list=PL-measured"))
    }
    $privateBefore = Get-PrivateBytes -Process $service.Process
    $watch = [Diagnostics.Stopwatch]::StartNew()
    $imported = Get-ServiceResult -Service $service -Method "media.playlist.import" -Params @{ url = "https://media.example/playlist?list=PL-measured" }
    $importMs = [double]$watch.Elapsed.TotalMilliseconds
    $privateAfterImport = Get-PrivateBytes -Process $service.Process
    $watch.Restart()
    $page = Get-ServiceResult -Service $service -Method "media.playlist.items" -Params @{ id = [long]$imported.id; offset = 0; length = 100 }
    $pageMs = [double]$watch.Elapsed.TotalMilliseconds
    $watch.Restart()
    $lastPage = Get-ServiceResult -Service $service -Method "media.playlist.items" -Params @{ id = [long]$imported.id; offset = 900; length = 100 }
    $lastPageMs = [double]$watch.Elapsed.TotalMilliseconds
    # Every item is selected at an import: the first 50 alone are left selected for the line.
    $null = Get-ServiceResult -Service $service -Method "media.playlist.select" -Params @{ id = [long]$imported.id; selected = $false }
    $selected = Get-ServiceResult -Service $service -Method "media.playlist.select" -Params @{ id = [long]$imported.id; positions = @(0..49); selected = $true }
    if ([long]$selected.selected -ne 50) { throw "the playlist has $($selected.selected) items selected, not 50" }
    $before = Get-ProcessCounters -Process $service.Process
    $privateBeforeLine = Get-PrivateBytes -Process $service.Process
    $privateMostLine = $privateBeforeLine
    # The monitor's reading of the engine before and after the line (Phase 10, subphase 10B,
    # M4): its processor time and the bytes it read and wrote, and what the service said
    # meanwhile, by the name of each event.
    # The topics the window follows while a line runs, so that what the service says to such a
    # client is counted with the line's cost.
    $null = Get-ServiceResult -Service $service -Method "events.subscribe" -Params @{ topics = @("downloads", "progress", "media") }
    $sampleBefore = Get-ServiceResult -Service $service -Method "stats.get"
    $service.Events.Clear()
    $watch.Restart()
    $null = Get-ServiceResult -Service $service -Method "media.playlist.enqueue" -Params @{ id = [long]$imported.id }
    $state = $null
    while ($true) {
        $listed = Get-ServiceResult -Service $service -Method "media.playlist.list"
        $state = $listed.playlists | Where-Object { [long]$_.id -eq [long]$imported.id } | Select-Object -First 1
        $privateMostLine = [Math]::Max($privateMostLine, (Get-PrivateBytes -Process $service.Process))
        if ([long]$state.completed + [long]$state.failed -ge 50 -or $watch.Elapsed.TotalSeconds -gt 900) { break }
        Start-Sleep -Milliseconds 250
    }
    $lineSeconds = $watch.Elapsed.TotalSeconds
    $after = Get-ProcessCounters -Process $service.Process
    $privateAfterLine = Get-PrivateBytes -Process $service.Process
    $sampleAfter = Get-ServiceResult -Service $service -Method "stats.get"
    $null = Get-ServiceResult -Service $service -Method "events.unsubscribe" -Params @{ topics = @("downloads", "progress", "media") }
    $eventsByName = [ordered]@{}
    foreach ($said in $service.Events.ToArray()) {
        $name = "$(Get-JsonField $said 'event')"
        if ($eventsByName.Contains($name)) { $eventsByName[$name] = [int]$eventsByName[$name] + 1 } else { $eventsByName[$name] = 1 }
    }
    $results.m3 = [ordered]@{
        items = [long]$imported.count
        selected_at_import = [long]$imported.selected
        import_ms = [Math]::Round($importMs, 1)
        tool_by_hand_median_ms = [Math]::Round((Get-Median $importByHand), 1)
        import_beyond_the_tool_ms = [Math]::Round($importMs - (Get-Median $importByHand), 1)
        first_page_ms = [Math]::Round($pageMs, 1)
        first_page_items = @($page.items).Count
        last_page_ms = [Math]::Round($lastPageMs, 1)
        private_growth_at_import_mb = [Math]::Round(($privateAfterImport - $privateBefore) / 1MB, 2)
        line_queued = 50
        line_completed = [long]$state.completed
        line_failed = [long]$state.failed
        line_elapsed_s = [Math]::Round($lineSeconds, 2)
        line_engine_cpu_s = [Math]::Round(($after.UserSeconds + $after.KernelSeconds) - ($before.UserSeconds + $before.KernelSeconds), 3)
        line_private_growth_mb = [Math]::Round(($privateMostLine - $privateBeforeLine) / 1MB, 2)
        line_private_after_mb = [Math]::Round($privateAfterLine / 1MB, 2)
        line_monitor_processor_ms = [long](Get-JsonField $sampleAfter 'processor_ms') - [long](Get-JsonField $sampleBefore 'processor_ms')
        line_monitor_written_bytes = [long](Get-JsonField $sampleAfter 'written_bytes') - [long](Get-JsonField $sampleBefore 'written_bytes')
        line_monitor_read_bytes = [long](Get-JsonField $sampleAfter 'read_bytes') - [long](Get-JsonField $sampleBefore 'read_bytes')
        line_events_by_name = $eventsByName
        line_events = $service.Events.Count
        targets = "the import under 2 s beyond the tool, a page under 200 ms, the line's memory under 10 MB"
    }
    Write-Host "  import $($results.m3.import_ms) ms (the stand-in by hand $($results.m3.tool_by_hand_median_ms) ms), first page $($results.m3.first_page_ms) ms, last page $($results.m3.last_page_ms) ms; the line: $($state.completed) completed, $($state.failed) failed in $($results.m3.line_elapsed_s) s, memory grew $($results.m3.line_private_growth_mb) MB"
    $null = Get-ServiceResult -Service $service -Method "media.playlist.delete" -Params @{ id = [long]$imported.id }
    }

    # ---- M5: the native media transfer against an ordinary download -------------------------
    if ($wanted -contains "m5") {
    Write-Host "M5: a plain file of $bigBytes bytes, as an ordinary download and as a native media transfer, $Rounds round(s) each"
    $fault = Start-FaultServer -Path $server -Arguments @("--size", "$bigBytes", "--seed", "7300", "--threads", "8")
    $plainUrl = "$($fault.Info.url)"
    $direct = [IO.File]::ReadAllText((Join-Path $fixtures "direct-link.json"))
    $direct = $direct.Replace("http://127.0.0.1:8080/clip.mp4", $plainUrl).Replace('"id": "clip"', '"id": "m5"')
    [IO.File]::WriteAllText((Join-Path $bin "probe.json"), $direct, (New-Object System.Text.UTF8Encoding($false)))
    $probed = Get-ServiceResult -Service $service -Method "media.probe" -Params @{ url = "https://media.example/watch?v=m5" }
    $native = $probed.item.formats | Where-Object { $_.transfer -eq "native" } | Select-Object -First 1
    if ($null -eq $native) { throw "the probe of M5 named no native format: $($probed | ConvertTo-Json -Compress -Depth 5)" }
    $made = @()
    $watch = [Diagnostics.Stopwatch]::StartNew()
    for ($round = 1; $round -le $Rounds; $round++) {
        foreach ($way in @("plain", "native")) {
            $before = Get-ProcessCounters -Process $service.Process
            $watch.Restart()
            if ($way -eq "plain") {
                $added = Get-ServiceResult -Service $service -Method "downloads.add" -Params @{ url = $plainUrl; options = @{ folder = $files } }
            } else {
                $added = Get-ServiceResult -Service $service -Method "media.enqueue" -Params @{ url = "https://media.example/watch?v=m5"; folder = $files; format = "$($native.id)" }
            }
            $row = Wait-DownloadEnd -Service $service -Id ([long]$added.id)
            $seconds = $watch.Elapsed.TotalSeconds
            $after = Get-ProcessCounters -Process $service.Process
            $cpu = ($after.UserSeconds + $after.KernelSeconds) - ($before.UserSeconds + $before.KernelSeconds)
            # The record goes with its file, so that the next round may add the address again.
            $null = Get-ServiceResult -Service $service -Method "downloads.remove" -Params @{ ids = @([long]$added.id); delete_file = $true }
            Remove-Item -LiteralPath (Join-Path $files $row.file_name) -Force -ErrorAction SilentlyContinue
            $made += [ordered]@{
                round = $round
                way = $way
                state = "$($row.state)"
                downloaded_size = $row.downloaded_size
                delegated = ($null -ne $row.PSObject.Properties["media"] -and $null -ne $row.media -and $null -ne $row.media.PSObject.Properties["delegated"] -and [bool]$row.media.delegated)
                elapsed_s = [Math]::Round($seconds, 2)
                cpu_s = [Math]::Round($cpu, 3)
                cpu_per_gib_s = [Math]::Round($cpu / $gib, 3)
            }
            Write-Host "  round $round, $way`: $($row.state) in $([Math]::Round($seconds, 2)) s, cpu $([Math]::Round($cpu, 3)) s"
        }
    }
    $plainCpu = Get-Median @($made | Where-Object { $_.way -eq "plain" } | ForEach-Object { [double]$_.cpu_s })
    $nativeCpu = Get-Median @($made | Where-Object { $_.way -eq "native" } | ForEach-Object { [double]$_.cpu_s })
    $plainSeconds = Get-Median @($made | Where-Object { $_.way -eq "plain" } | ForEach-Object { [double]$_.elapsed_s })
    $nativeSeconds = Get-Median @($made | Where-Object { $_.way -eq "native" } | ForEach-Object { [double]$_.elapsed_s })
    $results.m5 = [ordered]@{
        bytes = $bigBytes
        rounds = @($made)
        plain_cpu_median_s = [Math]::Round($plainCpu, 3)
        plain_cpu_per_gib_s = [Math]::Round($plainCpu / $gib, 3)
        plain_elapsed_median_s = [Math]::Round($plainSeconds, 2)
        native_cpu_median_s = [Math]::Round($nativeCpu, 3)
        native_cpu_per_gib_s = [Math]::Round($nativeCpu / $gib, 3)
        native_elapsed_median_s = [Math]::Round($nativeSeconds, 2)
        cpu_difference_percent = if ($plainCpu -gt 0) { [Math]::Round(100.0 * ($nativeCpu - $plainCpu) / $plainCpu, 1) } else { $null }
        elapsed_difference_percent = if ($plainSeconds -gt 0) { [Math]::Round(100.0 * ($nativeSeconds - $plainSeconds) / $plainSeconds, 1) } else { $null }
        targets = "the same processor time per GiB within 10 %, the same elapsed within 5 %"
    }
    Write-Host "  medians: plain $($results.m5.plain_elapsed_median_s) s, cpu $($results.m5.plain_cpu_median_s) s; native media $($results.m5.native_elapsed_median_s) s, cpu $($results.m5.native_cpu_median_s) s (cpu $($results.m5.cpu_difference_percent) %, elapsed $($results.m5.elapsed_difference_percent) %)"
    $null = Stop-FaultServer $fault
    $fault = $null
    }

    $ending = Stop-EngineService -Service $service
    $results.engine_exit = $ending.ExitCode
} catch {
    $results.failure = "$_"
    Write-Host "FAILED: $_"
    Write-Host $_.ScriptStackTrace
    if (-not $service.Process.HasExited) {
        Stop-EngineServiceByForce -Service $service
    }
    if ($null -ne $fault) {
        try { $null = Stop-FaultServer $fault } catch { }
    }
}
$results.machine.load_percent_since_the_start = Get-MachineLoad -Before $machineAtFirst -After (Get-MachineReading)
$results.ended_at = (Get-Date).ToUniversalTime().ToString("yyyy-MM-ddTHH:mm:ssZ")
Write-Json -Path (Join-Path $Folder "results.json") -Value $results
Write-Host "results: $(Join-Path $Folder 'results.json')"
Remove-Item -LiteralPath $files -Recurse -Force -ErrorAction SilentlyContinue
if ($results.Contains("failure")) { exit 1 }
