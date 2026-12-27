<#
.SYNOPSIS
    S8 of Phase 10: real downloads over the internet link, on the owner's word alone.

.DESCRIPTION
    Runs the built harness, `packetloom-engine download`, against the addresses it is given, in
    rounds that take the addresses in turns (the order moves on by one with every round), so that
    a change in the link meets every source. Each download writes its file into a folder of this
    script's own below target\tmp, is checked for its length and its SHA-256, and is removed
    before the next begins: nothing of what is fetched is kept, and the digests of the rounds
    are compared with one another, since no generator knows these files.

    For every download the script notes what the harness said of itself at its end (the bytes,
    the time, the connections it had at once and in all, its requests and retries, the integrity
    it reached), what the system counted for the process (processor time, peak private memory,
    bytes written), the system's own busy share meanwhile, and every connection the process
    held, read from the system's table of connections about ten times a second (netstat) in a job of its own:
    the remote addresses and ports, never a name looked up by this script. Before the first run
    and after the last it lists the user's profile folders and the temporary folder to the first
    level, and says what appeared; and it looks for any process of a tool of the media manager
    (yt-dlp, FFmpeg, FFprobe, a JavaScript runtime), of which a plain download starts none.

    The results go to CSV and JSON under docs\reports\data\phase-10\benchmarks\s8 unless
    -OutputFolder says otherwise. This reaches other machines: run it on the owner's word.

.EXAMPLE
    powershell -ExecutionPolicy Bypass -File scripts\engine-live-download.ps1 -SkipBuild -Addresses <a>,<b>,<c>
#>
[CmdletBinding()]
param(
    # The addresses of the files, separated by commas.
    [Parameter(Mandatory)][string[]]$Addresses,
    # How many rounds. In every round each address is fetched once; the order moves on by one.
    [ValidateRange(1, 9)][int]$Rounds = 3,
    [string]$OutputFolder,
    [switch]$SkipBuild
)

. (Join-Path $PSScriptRoot "engine-common.ps1")

[System.Threading.Thread]::CurrentThread.CurrentCulture = [System.Globalization.CultureInfo]::InvariantCulture
$mebibyte = 1024 * 1024
$gibibyte = 1024 * $mebibyte

$Addresses = @($Addresses | ForEach-Object { $_ -split "," } | ForEach-Object { $_.Trim() } | Where-Object { $_ })
if ($Addresses.Count -eq 0) {
    throw "-Addresses needs at least one address."
}
if (-not $OutputFolder) {
    $OutputFolder = Join-Path (Get-RepositoryRoot) "docs\reports\data\phase-10\benchmarks\s8"
}
$null = New-Item -ItemType Directory -Force -Path $OutputFolder
$OutputFolder = (Resolve-Path -LiteralPath $OutputFolder).Path
$programs = Build-EnginePrograms -Profile release -SkipBuild:$SkipBuild
$scratch = New-ScratchFolder -Name "engine-live-download"

function Get-ProcessorReading {
    $total = Get-CimInstance -ClassName Win32_PerfRawData_PerfOS_Processor -Filter "Name='_Total'"
    return [pscustomobject]@{ Idle = [double]$total.PercentProcessorTime; Clock = [double]$total.Timestamp_Sys100NS }
}

function Get-ProcessorLoadPercent {
    param($Before, $After)
    $elapsed = $After.Clock - $Before.Clock
    if ($elapsed -le 0) {
        return $null
    }
    return [Math]::Round(100 * (1 - (($After.Idle - $Before.Idle) / $elapsed)), 1)
}

function Get-Median {
    param([double[]]$Values)
    $sorted = @($Values | Sort-Object)
    if ($sorted.Count -eq 0) {
        return $null
    }
    $middle = [int][Math]::Floor($sorted.Count / 2)
    if ($sorted.Count % 2 -eq 1) {
        return $sorted[$middle]
    }
    return ($sorted[$middle - 1] + $sorted[$middle]) / 2
}

function Get-Spread {
    param([double[]]$Values, [int]$Digits = 1)
    if ($Values.Count -eq 0) {
        return $null
    }
    $measured = $Values | Measure-Object -Minimum -Maximum
    return [pscustomobject]@{
        runs   = $Values.Count
        min    = [Math]::Round($measured.Minimum, $Digits)
        median = [Math]::Round((Get-Median $Values), $Digits)
        max    = [Math]::Round($measured.Maximum, $Digits)
    }
}

# A field of the harness's final object that a build may leave out.
function Get-Reported {
    param($Object, [Parameter(Mandatory)][string]$Name)
    if ($null -ne $Object -and $null -ne $Object.PSObject.Properties[$Name]) {
        return $Object.$Name
    }
    return $null
}

# The host of an address, for the names of the rows: the address itself is kept whole in the
# summary, since the owner named it.
function Get-HostOf {
    param([Parameter(Mandatory)][string]$Address)
    return ([System.Uri]$Address).Host
}

# The user's profile folders and the temporary folder, to the first level, as a set of paths.
function Get-ProfileSnapshot {
    $roots = @(
        @{ path = $env:USERPROFILE; depth = 1 },
        @{ path = $env:APPDATA; depth = 1 },
        @{ path = $env:LOCALAPPDATA; depth = 1 },
        @{ path = $env:TEMP; depth = 0 }
    )
    $entries = @{}
    foreach ($root in $roots) {
        if (-not (Test-Path -LiteralPath $root.path)) {
            continue
        }
        foreach ($entry in @(Get-ChildItem -LiteralPath $root.path -Force -Depth $root.depth -ErrorAction SilentlyContinue)) {
            $entries[$entry.FullName] = $true
        }
    }
    return $entries
}

# Any process of a tool of the media manager, or of a runtime one would start, with where it
# runs from: a plain download starts none, so every one seen belongs to something else.
function Get-ToolProcesses {
    $filter = "Name='yt-dlp.exe' OR Name='node.exe' OR Name='deno.exe' OR Name='qjs.exe' OR Name='ffmpeg.exe' OR Name='ffprobe.exe'"
    return @(Get-CimInstance -ClassName Win32_Process -Filter $filter -ErrorAction SilentlyContinue | ForEach-Object {
            [pscustomobject]@{ pid = [int]$_.ProcessId; name = $_.Name; path = (Hide-UserFolder "$($_.ExecutablePath)") }
        })
}

# Every connection the harness holds, read from the system's table about ten times a second in a
# job of its own until the stop file appears. The remote address and port of each, and in how many
# readings it was seen; nothing is looked up.
function Start-ConnectionWatch {
    param(
        [Parameter(Mandatory)][string]$ReadyFile,
        [Parameter(Mandatory)][string]$PidFile,
        [Parameter(Mandatory)][string]$StopFile,
        [Parameter(Mandatory)][string]$OutFile
    )
    return Start-Job -ArgumentList $ReadyFile, $PidFile, $StopFile, $OutFile -ScriptBlock {
        param($ReadyFile, $PidFile, $StopFile, $OutFile)
        # The job is up before the harness starts, so that a short download is not missed: it
        # says so, then waits to be told the process to watch.
        Set-Content -LiteralPath $ReadyFile -Value "ready"
        $waited = 0
        while (-not (Test-Path -LiteralPath $PidFile) -and -not (Test-Path -LiteralPath $StopFile) -and $waited -lt 600) {
            Start-Sleep -Milliseconds 50
            $waited += 1
        }
        $HarnessPid = 0
        if (Test-Path -LiteralPath $PidFile) {
            $HarnessPid = [int](Get-Content -LiteralPath $PidFile -Raw).Trim()
        }
        $connections = @{}
        $readings = 0
        $mostAtOnce = 0
        # The system's table is read with netstat, which answers in some tens of milliseconds
        # where the cmdlet takes the better part of a second: a download of a few seconds is
        # seen in a dozen readings and not in one.
        while ($HarnessPid -gt 0 -and -not (Test-Path -LiteralPath $StopFile)) {
            $readings += 1
            $lines = @(& netstat -ano -p tcp 2>$null)
            $open = 0
            foreach ($line in $lines) {
                $parts = @($line.Trim() -split "\s+")
                if ($parts.Count -lt 5 -or $parts[0] -ne "TCP") {
                    continue
                }
                if ([int]$parts[4] -ne $HarnessPid) {
                    continue
                }
                $state = $parts[3]
                if ($state -eq "LISTENING" -or $state -eq "BOUND") {
                    continue
                }
                $remote = $parts[2]
                $colon = $remote.LastIndexOf(":")
                $remoteAddress = $remote.Substring(0, $colon)
                $remotePort = [int]$remote.Substring($colon + 1)
                if ($remotePort -eq 0) {
                    continue
                }
                if ($state -eq "ESTABLISHED") {
                    $open += 1
                }
                $key = "$remoteAddress|$remotePort"
                if (-not $connections.ContainsKey($key)) {
                    $connections[$key] = [pscustomobject]@{ remote = $remoteAddress; port = $remotePort; first_seen_reading = $readings; readings = 0 }
                }
                $connections[$key].readings += 1
            }
            if ($open -gt $mostAtOnce) {
                $mostAtOnce = $open
            }
            Start-Sleep -Milliseconds 100
        }
        $result = [ordered]@{
            readings = $readings
            most_established_at_once = $mostAtOnce
            connections = @($connections.Values | Sort-Object first_seen_reading)
        }
        [IO.File]::WriteAllText($OutFile, ($result | ConvertTo-Json -Depth 6), (New-Object System.Text.UTF8Encoding($false)))
    }
}

function Invoke-LiveDownload {
    param(
        [Parameter(Mandatory)][int]$Round,
        [Parameter(Mandatory)][int]$Index,
        [Parameter(Mandatory)][string]$Address
    )
    $folder = Join-Path $scratch "r$Round-$Index"
    $null = New-Item -ItemType Directory -Force -Path $folder
    $stopFile = Join-Path $folder "stop-the-watch"
    $readyFile = Join-Path $folder "watch-ready"
    $pidFile = Join-Path $folder "watch-pid"
    $watchFile = Join-Path $folder "connections.json"
    $watch = $null
    try {
        $watch = Start-ConnectionWatch -ReadyFile $readyFile -PidFile $pidFile -StopFile $stopFile -OutFile $watchFile
        $waited = 0
        while (-not (Test-Path -LiteralPath $readyFile) -and $waited -lt 300) {
            Start-Sleep -Milliseconds 100
            $waited += 1
        }
        $loadBefore = Get-ProcessorReading
        $arguments = @("download", $Address, "--dir", $folder, "--events", "json")
        $harness = Start-CapturedProgram -Path $programs.Harness -Arguments $arguments -CaptureErrors
        Set-Content -LiteralPath $pidFile -Value "$($harness.Id)"
        $output = $harness.StandardOutput.ReadToEndAsync()
        $errors = $harness.StandardError.ReadToEndAsync()
        $threadsMost = 0
        $toolsSeen = @{}
        $polls = 0
        while (-not $harness.WaitForExit(250)) {
            try {
                $harness.Refresh()
                $threadsMost = [Math]::Max($threadsMost, $harness.Threads.Count)
            } catch {
                # The process ended between the wait and the reading.
            }
            $polls += 1
            if ($polls % 8 -eq 0) {
                foreach ($tool in (Get-ToolProcesses)) {
                    $toolsSeen["$($tool.pid)|$($tool.name)"] = $tool
                }
            }
        }
        $harness.WaitForExit()
        $loadAfter = Get-ProcessorReading
        $counters = Get-ProcessCounters -Process $harness
        Set-Content -LiteralPath $stopFile -Value "stop"
        $null = Wait-Job -Job $watch -Timeout 30
        Receive-Job -Job $watch -ErrorAction SilentlyContinue | Out-Null
        $seen = $null
        if (Test-Path -LiteralPath $watchFile) {
            $seen = Get-Content -LiteralPath $watchFile -Raw | ConvertFrom-Json
        }
        $lines = @($output.Result -split "`r?`n" | Where-Object { $_ -ne "" })
        $last = $null
        if ($lines.Count -gt 0 -and $lines[-1].StartsWith("{")) {
            $last = $lines[-1] | ConvertFrom-Json
        }
        $failed = $harness.ExitCode -ne 0 -or $null -eq $last
        $file = $null
        $length = 0L
        $digest = $null
        if (-not $failed) {
            $file = $last.path
            $length = (Get-Item -LiteralPath $file).Length
            $digest = Get-Sha256 $file
        }
        $seconds = 0.0
        if ($null -ne $last) {
            $seconds = $last.elapsed_ms / 1000.0
        }
        $gibibytes = $length / $gibibyte
        $processor = $counters.UserSeconds + $counters.KernelSeconds
        $remotes = @()
        $mostEstablished = $null
        $readings = $null
        if ($null -ne $seen) {
            $remotes = @($seen.connections | ForEach-Object { "$($_.remote):$($_.port) ($($_.readings) readings)" })
            $mostEstablished = $seen.most_established_at_once
            $readings = $seen.readings
        }
        $row = [pscustomobject]@{
            round                = $Round
            source               = $Index
            host                 = Get-HostOf $Address
            exit_code            = $harness.ExitCode
            bytes                = $length
            seconds              = [Math]::Round($seconds, 3)
            mebibytes_per_second = $(if ($seconds -gt 0) { [Math]::Round(($length / $mebibyte) / $seconds, 2) } else { $null })
            cpu_user_seconds     = [Math]::Round($counters.UserSeconds, 3)
            cpu_kernel_seconds   = [Math]::Round($counters.KernelSeconds, 3)
            cpu_seconds_per_gib  = $(if ($gibibytes -gt 0) { [Math]::Round($processor / $gibibytes, 3) } else { $null })
            peak_private_mib     = [Math]::Round($counters.PeakPrivateBytes / $mebibyte, 2)
            threads_most         = $threadsMost
            bytes_written        = $counters.BytesWritten
            mode                 = $(if ($null -ne $last) { "$(Get-Reported $last "resource_mode")" } else { $null })
            most_connections     = Get-Reported $last "most_connections"
            connections_opened   = Get-Reported $last "connections_opened"
            requests             = Get-Reported $last "requests"
            retries              = Get-Reported $last "retries"
            integrity            = $(if ($null -ne $last) { "$(Get-Reported $last "integrity")" } else { $null })
            sha256               = $digest
            remote_endpoints     = ($remotes -join "; ")
            most_established     = $mostEstablished
            watch_readings       = $readings
            tool_processes_seen  = (@($toolsSeen.Values | ForEach-Object { "$($_.name) $($_.path)" }) -join "; ")
            system_load_percent  = Get-ProcessorLoadPercent $loadBefore $loadAfter
            error_output         = $(if ($failed) { Hide-UserFolder (($errors.Result + " " + ($lines | Select-Object -Last 2)) -join " ").Trim() } else { "" })
        }
        if ($null -ne $file -and (Test-Path -LiteralPath $file)) {
            Remove-Item -LiteralPath $file -Force
        }
        Write-Host ("round {0} source {1} ({2}): {3:N0} bytes in {4:N2} s, {5} MiB/s, {6} CPU s/GiB, peak private {7} MiB, connections {8} at once ({9} in all), requests {10}, retries {11}, remotes {12}, exit {13}" -f `
            $Round, $Index, $row.host, $row.bytes, $row.seconds, $row.mebibytes_per_second, $row.cpu_seconds_per_gib, $row.peak_private_mib, `
            $row.most_connections, $row.connections_opened, $row.requests, $row.retries, @($remotes).Count, $row.exit_code)
        return $row
    } finally {
        if ($null -ne $watch) {
            if (-not (Test-Path -LiteralPath $stopFile)) {
                Set-Content -LiteralPath $stopFile -Value "stop"
            }
            $null = Wait-Job -Job $watch -Timeout 30
            Remove-Job -Job $watch -Force -ErrorAction SilentlyContinue
        }
        Remove-Item -LiteralPath $folder -Recurse -Force -ErrorAction SilentlyContinue
    }
}

$started = Get-Date
$profileBefore = Get-ProfileSnapshot
$ownBefore = Get-OwnFolderState
$toolsBefore = @(Get-ToolProcesses)
$rows = New-Object System.Collections.Generic.List[object]
try {
    foreach ($round in 1..$Rounds) {
        $count = $Addresses.Count
        foreach ($offset in 0..($count - 1)) {
            $index = ($offset + $round - 1) % $count
            $rows.Add((Invoke-LiveDownload -Round $round -Index ($index + 1) -Address $Addresses[$index]))
        }
    }
} finally {
    Remove-ScratchFolder $scratch
}
$profileAfter = Get-ProfileSnapshot
$appeared = @($profileAfter.Keys | Where-Object { -not $profileBefore.ContainsKey($_) } | ForEach-Object { Hide-UserFolder $_ } | Sort-Object)
$ownUnchanged = ($ownBefore -eq (Get-OwnFolderState))
$toolsAfter = @(Get-ToolProcesses)

# --- What was measured, and under which conditions -------------------------------------------------

$system = Get-CimInstance -ClassName Win32_OperatingSystem
$processor = Get-CimInstance -ClassName Win32_Processor | Select-Object -First 1
$battery = Get-CimInstance -ClassName Win32_Battery -ErrorAction SilentlyContinue | Select-Object -First 1
$onMains = $null
if ($null -ne $battery) {
    $onMains = @(2, 3, 6, 7, 8, 9) -contains [int]$battery.BatteryStatus
}
$sources = @()
foreach ($index in 1..$Addresses.Count) {
    $ofSource = @($rows | Where-Object { $_.source -eq $index })
    $completed = @($ofSource | Where-Object { $_.exit_code -eq 0 })
    $digests = @($completed | ForEach-Object { $_.sha256 } | Sort-Object -Unique)
    $remotes = @($completed | ForEach-Object { $_.remote_endpoints -split "; " } | ForEach-Object { ($_ -split " \(")[0] } | Where-Object { $_ } | Sort-Object -Unique)
    $sources += [pscustomobject]@{
        source                = $index
        address               = $Addresses[$index - 1]
        host                  = Get-HostOf $Addresses[$index - 1]
        rounds                = $ofSource.Count
        completed             = $completed.Count
        bytes                 = @($completed | ForEach-Object { [long]$_.bytes } | Sort-Object -Unique)
        one_digest_every_time = ($digests.Count -eq 1)
        sha256                = $digests
        mebibytes_per_second  = Get-Spread @($completed | ForEach-Object { [double]$_.mebibytes_per_second }) 2
        seconds               = Get-Spread @($completed | ForEach-Object { [double]$_.seconds }) 3
        cpu_seconds_per_gib   = Get-Spread @($completed | ForEach-Object { [double]$_.cpu_seconds_per_gib }) 3
        peak_private_mib      = Get-Spread @($completed | ForEach-Object { [double]$_.peak_private_mib }) 2
        most_connections      = Get-Spread @($completed | ForEach-Object { [double]$_.most_connections }) 0
        connections_opened    = Get-Spread @($completed | ForEach-Object { [double]$_.connections_opened }) 0
        requests              = Get-Spread @($completed | ForEach-Object { [double]$_.requests }) 0
        retries               = Get-Spread @($completed | ForEach-Object { [double]$_.retries }) 0
        remote_endpoints      = $remotes
        system_load_percent   = Get-Spread @($ofSource | ForEach-Object { [double]$_.system_load_percent }) 1
    }
}
$summary = [ordered]@{
    conditions = [ordered]@{
        measured_at        = $started.ToString("s")
        minutes            = [Math]::Round(((Get-Date) - $started).TotalMinutes, 1)
        system             = "$($system.Caption) $($system.Version)"
        processor          = $processor.Name.Trim()
        logical_processors = [int]$processor.NumberOfLogicalProcessors
        memory_gib         = [Math]::Round($system.TotalVisibleMemorySize / (1024 * 1024), 1)
        on_mains_power     = $onMains
        harness            = (Invoke-Harness -Path $programs.Harness -Arguments @("--version")).Output.Trim()
        harness_bytes      = (Get-Item -LiteralPath $programs.Harness).Length
        rounds             = $Rounds
        order              = "each round takes the addresses in turns, moved on by one"
        interface          = "the internet link of this machine, as the system routes it; the engine's connections read from the system's table about ten times a second"
        note               = "Other programs were running. Nothing is looked up by the script; the hosts are the owner's."
    }
    sources = $sources
    profile_folders_that_gained_entries = $appeared
    own_folder_unchanged = $ownUnchanged
    tool_processes_before = $toolsBefore
    tool_processes_after = $toolsAfter
    tool_processes_seen_during_the_runs = @($rows | ForEach-Object { $_.tool_processes_seen } | Where-Object { $_ } | Sort-Object -Unique)
}
$runsFile = Join-Path $OutputFolder "s8-runs.csv"
$summaryFile = Join-Path $OutputFolder "s8-summary.json"
$rows | Export-Csv -LiteralPath $runsFile -NoTypeInformation -Encoding UTF8
[IO.File]::WriteAllText($summaryFile, (($summary | ConvertTo-Json -Depth 8) + "`n"), (New-Object System.Text.UTF8Encoding($false)))
Write-Host ""
foreach ($source in $sources) {
    Write-Host ("{0}: {1} of {2} completed, {3} MiB/s median ({4}-{5}), {6} CPU s/GiB median, {7} connections at once at most, one digest every time: {8}, remotes: {9}" -f `
        $source.host, $source.completed, $source.rounds, $source.mebibytes_per_second.median, $source.mebibytes_per_second.min, $source.mebibytes_per_second.max, `
        $source.cpu_seconds_per_gib.median, $source.most_connections.max, $source.one_digest_every_time, ($source.remote_endpoints -join ", "))
}
Write-Host ("profile folders that gained entries: {0}; the application's own folder unchanged: {1}; tool processes seen during the runs: {2}" -f $appeared.Count, $ownUnchanged, @($summary.tool_processes_seen_during_the_runs).Count)
Write-Host "Written: $runsFile and $summaryFile"
