# Windows UIA benchmarks on isolated folders. Ubuntu is opt-in; never open the ISO itself.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidateSet('S9','Small','Ubuntu','List')][string]$Scenario,
    [ValidateRange(1,3)][int]$Rounds = 3,
    [ValidateRange(5,60)][int]$Seconds = 60,
    # With S9: two queues and a limit (Phase 6, M6; docs/phase-6-plan.md, section 9). The second
    # and the third download go into a second queue, running, with a ceiling of three, and a
    # limit of three times 512 KiB/s holds for everything, which is what the servers allow the
    # three connections together: the limiter is in the path of every byte, and the transfers
    # are as fast as in Phase 5B.
    [switch]$Phase6,
    # With S9 (Phase 7, M4 and D18; docs/phase-7-plan.md, sections 4.10 and 9): the engine is a
    # process of its own, counted apart from the shell, and the system's list of sockets is read
    # again and again during each state, by process: the shell's, the engine's, the WebView's.
    [switch]$Sockets,
    # With S9 (Phase 10, subphase 10B, M5; docs/phase-10-plan.md, section 4.6): a fourth state,
    # `covered`, in which the window is open and another window lies over the whole of it, and
    # the orders of the rounds put it beside `open` in turns. The tray's looks are counted from
    # the engine's log of each round as well (M3).
    [switch]$Covered
)
. (Join-Path $PSScriptRoot 'engine-common.ps1')
Set-Patience 1
Assert-ProgramNotRunning
$ownBefore = Get-OwnFolderState
$programs = Build-EnginePrograms -Profile release -SkipBuild
$base = New-RunFolders -Name 'bench'
$program = $null
$service = $null
$servers = @()
$measurements = New-Object System.Collections.Generic.List[object]
function Record-Result {
    param($Value)
    $measurements.Add($Value)
    Write-Host ('RESULT ' + (($Value | ConvertTo-Json -Depth 6 -Compress) | Hide-UserFolder))
}
function Require {
    param($Condition, [string]$Reason)
    if (-not $Condition) { throw $Reason }
}
function Clock-Ms {
    return [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()
}
function Ready-Window {
    $main = Wait-MainWindow -ProcessId $program.Id
    Require ($null -ne $main -and (Wait-EngineStatus -Window $main)) 'The engine did not connect.'
    return $main
}
function Quit-Bench {
    param([switch]$Active)
    Require ((Request-ProgramQuit) -eq 0) 'Quit request failed.'
    if ($Active) {
        $main = Wait-MainWindow -ProcessId $program.Id
        Invoke-PageButton -Window $main -Name 'Quit and resume next time'
    }
    Require ($program.WaitForExit(15000) -and $program.ExitCode -eq 0) 'Quit failed.'
    Require (Wait-WebViewEnded) 'WebView did not finish.'
}
function Setup-Records {
    param([string]$Below, [string[]]$Sources, [bool]$Paused, [hashtable]$Layout = @{})
    $dir = Join-Path $base $Below
    $files = Join-Path $dir 'downloads'
    $null = New-Item -ItemType Directory -Force -Path $files
    $script:service = Start-EngineService -Path $programs.Harness -DataDir (Join-Path $dir 'data')
    $null = Send-ServiceHello -Service $service
    $preferences = @{ engine = @{ mode = 'balanced'; proxy = @{kind='none'} } }
    if ($Layout.Count) { $preferences.interface = $Layout }
    $null = Get-ServiceResult -Service $service -Method 'settings.set' -Params $preferences
    for ($begin = 0; $begin -lt $Sources.Count; $begin += 1000) {
        $through = [Math]::Min($Sources.Count, $begin + 1000) - 1
        $request = @{
            urls = @($Sources[$begin..$through])
            options = @{folder = $files; start_paused = $Paused}
        }
        $answer = Get-ServiceResult -Service $service -Method 'downloads.add_batch' -Params $request
        Require (@($answer.items | Where-Object { $_.outcome -eq 'added' }).Count -eq ($through - $begin + 1)) 'Batch refused.'
    }
    $ended = Stop-EngineService -Service $service
    $script:service = $null
    Require ($ended.ExitCode -eq 0) 'Service failed.'
}
function Read-Cost {
    $program.Refresh()
    $wv = @(Get-WebViewProcesses)
    $cpu = 0.0
    $commit = 0.0
    $renderer = 0.0
    foreach ($proc in $wv) {
        $cpu += ([double]$proc.UserModeTime + [double]$proc.KernelModeTime) / 1e7
        $commit += [double]$proc.PrivatePageCount
        if ($proc.CommandLine -match '--type=renderer') { $renderer += [double]$proc.PrivatePageCount }
    }
    # The engine of the run, a process of its own since Phase 7, below the shell.
    $engines = @(Get-EngineProcessesOfTheBench)
    $engineCpu = 0.0
    $engineCommit = 0.0
    foreach ($proc in $engines) {
        $engineCpu += ([double]$proc.UserModeTime + [double]$proc.KernelModeTime) / 1e7
        $engineCommit += [double]$proc.PrivatePageCount
    }
    return [pscustomobject]@{
        at = Clock-Ms
        cpu = $program.TotalProcessorTime.TotalSeconds
        shell = $program.PrivateMemorySize64
        web_cpu = $cpu
        web = $commit
        renderer = $renderer
        web_processes = $wv.Count
        ids = @($wv | ForEach-Object { [int]$_.ProcessId })
        engine_cpu = $engineCpu
        engine = $engineCommit
        engine_ids = @($engines | ForEach-Object { [int]$_.ProcessId })
    }
}
# The engine processes of this bench: those whose command line names its folder.
function Get-EngineProcessesOfTheBench {
    return @(Get-CimInstance -ClassName Win32_Process -Filter "Name='$script:EngineName.exe'" -ErrorAction SilentlyContinue |
            Where-Object { $_.CommandLine -and $_.CommandLine.Contains($base) })
}
# One reading of the system's list of sockets (netstat), each counted for the process of the
# program it belongs to: the shell, the engine, or a process of the WebView. Adds to `Seen`.
function Read-Sockets {
    param([Parameter(Mandatory)][hashtable]$Kinds, [Parameter(Mandatory)][hashtable]$Seen)
    $now = @{}
    foreach ($line in @(netstat -ano)) {
        if ($line -match '^\s*(TCP|UDP)\s+(\S+)\s+(\S+)\s+(?:([A-Z_]+)\s+)?(\d+)\s*$' -and $Kinds.ContainsKey([int]$Matches[5])) {
            $kind = $Kinds[[int]$Matches[5]]
            $now[$kind] = 1 + [int]$now[$kind]
            $where = "${kind}: $($Matches[1]) to $($Matches[3]) $($Matches[4])".Trim()
            $Seen['places'][$where] = 1 + [int]$Seen['places'][$where]
        }
    }
    foreach ($kind in @('shell', 'engine', 'webview')) {
        $Seen["most_$kind"] = [Math]::Max([int]$Seen["most_$kind"], [int]$now[$kind])
    }
    $Seen['readings'] += 1
}
function Get-GpuSample {
    param([int[]]$Ids)
    if (-not $Ids) { return $null }
    try {
        $names = ($Ids | ForEach-Object { "Name LIKE 'pid`_$_`_%'" }) -join ' OR '
        $engines = @(Get-CimInstance -ClassName Win32_PerfFormattedData_GPUPerformanceCounters_GPUEngine -Filter $names -ErrorAction Stop |
            Where-Object { $_.Name -match '^pid_(\d+)_' -and $Ids -contains [int]$Matches[1] })
        if ($engines.Count -gt 0) {
            return ($engines | Measure-Object UtilizationPercentage -Maximum).Maximum
        }
    } catch { return $null }
}
function Resume-Group {
    param($Main, [string]$Count)
    Invoke-PageCommand -Window $Main -Name "Select all $Count"
    Require (Wait-PageText -Window $Main -Pattern "^All $Count selected$") 'Group selection failed.'
    Invoke-PageCommand -Window $Main -Name 'Resume'
    Invoke-PageCommand -Window $Main -Name "Resume $Count downloads"
}
# Phase 6, M6: a second queue with two of the three downloads, and a limit for everything, put on
# record by the engine's service after Setup-Records and before the program starts.
function Add-QueuesAndLimit {
    param([string]$Below)
    $dir = Join-Path $base $Below
    $script:service = Start-EngineService -Path $programs.Harness -DataDir (Join-Path $dir 'data')
    $null = Send-ServiceHello -Service $service
    $night = Get-ServiceResult -Service $service -Method 'queues.create' -Params @{ name = 'Night'; max_active = 3 }
    Require ($night.running -eq $true) 'The second queue is not running.'
    $rows = Get-ServiceResult -Service $service -Method 'downloads.list' -Params @{ length = 10 }
    $ids = @($rows.rows | Sort-Object { [long]$_.id } | ForEach-Object { [long]$_.id })
    Require ($ids.Count -eq 3) 'Three downloads were expected on record.'
    foreach ($id in $ids[1..2]) {
        $moved = Get-ServiceResult -Service $service -Method 'downloads.update' -Params @{ id = $id; queue = $night.id }
        Require ($moved.queue -eq $night.id) 'The download did not move to the second queue.'
    }
    $limited = Get-ServiceResult -Service $service -Method 'settings.set' -Params @{ engine = @{ speed_limit = 3 * 512 * 1024 } }
    Require ($limited.engine.speed_limit -eq 3 * 512 * 1024) 'The limit was not set.'
    $ended = Stop-EngineService -Service $service
    $script:service = $null
    Require ($ended.ExitCode -eq 0) 'Service failed.'
    Write-Host "Phase 6: queue $($night.id) holds downloads $($ids[1]) and $($ids[2]); a limit of $(3 * 512) KiB/s holds for everything"
}
function Read-Delivery {
    param([string]$ReportFile)
    $delivery = Get-Content -LiteralPath $ReportFile -Raw -Encoding UTF8 | ConvertFrom-Json
    Require ($delivery.delivered_beyond_the_seconds -eq 0) 'Delivery report incomplete.'
    return $delivery
}
function Measure-Work {
    param([int]$RoundIndex, [string[]]$Order)
    $below = "round-$RoundIndex"
    $reportFile = Join-Path $base "$below.json"
    $addresses = @(foreach ($index in 0..2) {
        "http://$($servers[$index].Info.address)/bench-$index.bin"
    })
    Setup-Records $below $addresses $true
    if ($Phase6) { Add-QueuesAndLimit $below }
    $script:program = Start-Program -Below $below -Arguments @('--delivery-report', $reportFile)
    $main = Ready-Window
    Resume-Group $main '3'
    Require (Wait-StatusBarText -Window $main -Pattern '^3 at work, 0 waiting$') 'Expected three active downloads.'
    $previous = 'open'
    $states = @()
    foreach ($view in $Order) {
        if ($previous -eq 'tray') {
            $timer = [Diagnostics.Stopwatch]::StartNew()
            $again = Start-Program -Below $below
            Require ($again.WaitForExit(10000)) 'Second launch stalled.'
            $main = Ready-Window
            Require (Wait-ListRow -Window $main -Position 0 -Pattern 'Fetching$') 'First row not restored.'
            Record-Result @{kind='reopen'; round=$RoundIndex; ms=$timer.ElapsedMilliseconds}
        } elseif ($previous -eq 'min' -and $view -ne 'tray') {
            Set-WindowRestored -Window $main
        }
        if ($view -eq 'min') { Set-WindowMinimized -Window $main }
        if ($view -eq 'tray') {
            Close-Window -Window $main
            Require (Wait-Until -TimeoutMilliseconds 5000 -Condition {
                -not (Get-MainWindow -ProcessId $program.Id)
            }) 'Window not closed.'
            Require (Wait-WebViewEnded) 'WebView still present.'
        }
        $cover = $null
        if ($view -eq 'covered') {
            # A window of this script's own over the whole of the program's window, in front of
            # everything: the program's window is open and seen by its own account, and no
            # part of it is on the screen (Phase 10, subphase 10B, M5).
            Add-Type -AssemblyName System.Windows.Forms
            $bounds = $main.Current.BoundingRectangle
            $cover = New-Object System.Windows.Forms.Form
            $cover.FormBorderStyle = [System.Windows.Forms.FormBorderStyle]::None
            $cover.StartPosition = [System.Windows.Forms.FormStartPosition]::Manual
            $cover.ShowInTaskbar = $false
            $cover.TopMost = $true
            $cover.Text = 'A window over the program, for the measurement'
            $cover.BackColor = [System.Drawing.Color]::DimGray
            $cover.Bounds = New-Object System.Drawing.Rectangle([int]$bounds.X, [int]$bounds.Y, [int]$bounds.Width, [int]$bounds.Height)
            $cover.Show()
            [System.Windows.Forms.Application]::DoEvents()
        }
        $previous = $view
        Start-Sleep -Seconds 2
        $startBytes = @($servers | ForEach-Object { Get-ServedBytes -Server $_ })
        $samples = @(Read-Cost)
        $loadStart = Get-MachineReading
        $gpu = @()
        $socketsSeen = @{ readings = 0; places = @{}; most_shell = 0; most_engine = 0; most_webview = 0 }
        $kinds = @{ ([int]$program.Id) = 'shell' }
        foreach ($id in $samples[0].engine_ids) { $kinds[[int]$id] = 'engine' }
        foreach ($id in $samples[0].ids) { $kinds[[int]$id] = 'webview' }
        $watch = [Diagnostics.Stopwatch]::StartNew()
        for ($at = 5; $at -le $Seconds; $at += 5) {
            # With -Sockets the time to the next sample is spent reading the list of sockets.
            while ($Sockets -and ($at * 1000 - $watch.ElapsedMilliseconds) -gt 400) {
                Read-Sockets -Kinds $kinds -Seen $socketsSeen
            }
            $left = $at * 1000 - $watch.ElapsedMilliseconds
            if ($left -gt 0) { Start-Sleep -Milliseconds $left }
            if ($null -ne $cover) { [System.Windows.Forms.Application]::DoEvents() }
            $samples += Read-Cost
            if ($at -lt $Seconds) { $gpu += @(Get-GpuSample -Ids $samples[-1].ids | Where-Object { $null -ne $_ }) }
        }
        $first = $samples[0]
        $last = $samples[-1]
        $elapsed = ($last.at - $first.at) / 1000
        $bytes = @(foreach ($index in 0..2) { (Get-ServedBytes -Server $servers[$index]) - $startBytes[$index] })
        Require (($bytes | Measure-Object -Minimum).Minimum -gt 0) 'A transfer stopped during the interval.'
        if ($view -eq 'tray') { Require ($last.web_processes -eq 0) 'Tray retained WebView.' }
        else { Require (((Get-WindowVisualState -Window $main) -eq 'Minimized') -eq ($view -eq 'min')) 'Window state changed.' }
        $stable = (($first.ids | Sort-Object) -join ',') -eq (($last.ids | Sort-Object) -join ',')
        $engineStable = $first.engine_ids.Count -eq 1 -and (($first.engine_ids -join ',') -eq ($last.engine_ids -join ','))
        $summary = [ordered]@{
            kind = 'active'
            round = $RoundIndex
            view = $view
            start = $first.at
            end = $last.at
            seconds = $elapsed
            bytes = $bytes
            host_cpu_pct_core = [Math]::Round(100 * ($last.cpu - $first.cpu) / $elapsed, 3)
            web_cpu_pct_core = if ($stable) { [Math]::Round(100 * ($last.web_cpu - $first.web_cpu) / $elapsed, 3) } else { $null }
            system_pct = Get-MachineLoad $loadStart (Get-MachineReading)
            host_peak_private_bytes = (Get-ProcessCounters -Process $program).PeakPrivateBytes
            host_private_mean_bytes = ($samples | Measure-Object shell -Average).Average
            web_private_mean_bytes = ($samples | Measure-Object web -Average).Average
            gpu_busiest_engine_pct = $gpu
            # Phase 7: the engine apart from the shell, and the two together as the shell was.
            engine_cpu_pct_core = if ($engineStable) { [Math]::Round(100 * ($last.engine_cpu - $first.engine_cpu) / $elapsed, 3) } else { $null }
            engine_private_mean_bytes = ($samples | Measure-Object engine -Average).Average
            sockets = if ($Sockets) {
                [ordered]@{
                    readings = $socketsSeen.readings
                    shell_most_at_once = $socketsSeen.most_shell
                    engine_most_at_once = $socketsSeen.most_engine
                    webview_most_at_once = $socketsSeen.most_webview
                    seen = @($socketsSeen.places.Keys | Sort-Object | ForEach-Object { "$_ (in $($socketsSeen.places[$_]) readings)" })
                }
            } else { $null }
        }
        if ($Sockets) { Require ($socketsSeen.most_shell -eq 0) "The shell's process held a socket: $(@($socketsSeen.places.Keys | Where-Object { $_ -like 'shell:*' }) -join '; ')" }
        if ($null -ne $cover) {
            $cover.Close()
            $cover.Dispose()
            $cover = $null
        }
        $states += $summary
        Write-Host "Measured $view round $RoundIndex"
    }
    Quit-Bench -Active
    # The tray's looks over the round, from the engine's log (Phase 10, subphase 10B, M3): each
    # look is a session of the client `dlm-desktop` (the window's is `dlm-desktop-ui`), and the
    # log gains its lines for it.
    $engineLog = Join-Path (Join-Path $base $below) 'logs\engine.log'
    $logLines = @()
    if (Test-Path -LiteralPath $engineLog) { $logLines = @(Get-Content -LiteralPath $engineLog) }
    $traySessions = @($logLines | Where-Object { $_ -match 'client connected .*client=dlm-desktop$' }).Count
    $windowSessions = @($logLines | Where-Object { $_ -match 'client connected .*client=dlm-desktop-ui$' }).Count
    $trayLines = @($logLines | Where-Object { $_ -match 'dlm-desktop$' }).Count
    Record-Result @{ kind = 'tray-looks'; round = $RoundIndex; tray_sessions = $traySessions; window_sessions = $windowSessions; engine_log_lines = $logLines.Count; engine_log_lines_of_the_tray = $trayLines }
    $delivery = Read-Delivery $reportFile
    # Phase 7, M5: the page is sent its events through the shell, which has them from the engine
    # through its endpoint; none is lost on the way and none left undelivered.
    $lostInWork = @($delivery.events | Where-Object { $_.event -eq 'events.lost' -or $_.not_delivered -gt 0 })
    Record-Result @{ kind = 'delivery'; round = $RoundIndex; lost_or_failed = $lostInWork.Count; events = $delivery.events }
    Require ($lostInWork.Count -eq 0) 'Lost or undelivered events.'
    foreach ($state in $states) {
        $firstSec = [Math]::Ceiling($state.start / 1000)
        $until = [Math]::Floor($state.end / 1000)
        $messages = @($delivery.seconds | Where-Object {
            $_.event -eq 'download.progress' -and $_.unix_s -ge $firstSec -and $_.unix_s -lt $until
        } | ForEach-Object { [long]$_.delivered })
        $state['full_seconds'] = $until - $firstSec
        $state['progress'] = 0
        $state['peak_per_second'] = 0
        if ($messages.Count) {
            $state['progress'] = [long]($messages | Measure-Object -Sum).Sum
            $state['peak_per_second'] = [long]($messages | Measure-Object -Maximum).Maximum
        }
        Record-Result $state
        # A covered window is seen by its own account (roadmap.md, section 2.1): the numbers
        # are handed to it as to an open one.
        if ($state.view -eq 'open' -or $state.view -eq 'covered') { Require ($state.progress -gt 0) 'Progress missing.' }
        else { Require ($state.progress -eq 0) 'Hidden window received progress.' }
    }
}

function Measure-Small {
    $server = $servers[0]
    $addresses = @(foreach ($i in 1..1000) { "http://$($server.Info.address)/sample-$i.bin" })
    Setup-Records 'small' $addresses $true
    $reportFile = Join-Path $base 'small.json'
    $script:program = Start-Program -Below 'small' -Arguments @('--delivery-report', $reportFile)
    $main = Ready-Window
    $before = Read-Cost
    $timer = [Diagnostics.Stopwatch]::StartNew()
    Resume-Group $main '1,000'
    $completed = Wait-PageText -Window $main -Pattern '^Completed 1,000$' -TimeoutMilliseconds 240000
    $ms = $timer.ElapsedMilliseconds
    Require $completed 'Not all 1000 downloads completed.'
    # Leave the delivery report open through the last tick.
    Start-Sleep -Milliseconds 600
    $after = Read-Cost
    $peak = (Get-ProcessCounters -Process $program).PeakPrivateBytes
    Quit-Bench
    $delivery = Read-Delivery $reportFile
    $lost = @($delivery.events | Where-Object { $_.event -eq 'events.lost' -or $_.not_delivered -gt 0 })
    $perSecond = @($delivery.seconds | Where-Object {
        $_.event -eq 'download.progress'
    } | ForEach-Object { [long]$_.delivered })
    Require ($perSecond.Count -gt 0) 'No progress received during the burst.'
    $peakRate = ($perSecond | Measure-Object -Maximum).Maximum
    $files = @(Get-ChildItem -LiteralPath (Join-Path $base 'small\downloads') -File)
    Require ($files.Count -eq 1000) 'File count mismatch.'
    foreach ($file in $files) {
        Require ((Get-Sha256 -Path $file.FullName) -eq $server.Info.sha256) 'File digest mismatch.'
    }
    Record-Result @{
        kind='small'; files=$files.Count; bytes_each=$server.Info.size; elapsed_ms=$ms
        host_cpu_s=$after.cpu - $before.cpu; web_cpu_s=$after.web_cpu - $before.web_cpu
        web_private_before=$before.web; web_private_after=$after.web; host_peak_private_bytes=$peak
        events=$delivery.events; lost_or_failed=$lost.Count
        peak_per_second=$peakRate; progress_by_second=$perSecond
    }
    Require ($lost.Count -eq 0) 'Lost or undelivered events.'
    Require ($peakRate -le 4) 'Progress exceeded four messages in a second.'
}


# One approved public source, with its previously verified publisher digest (Phase 5A).
function Measure-Ubuntu {
    $name = 'ubuntu-mini-iso-24.04.5-mini-iso-amd64.iso'
    $source = "https://cdimage.ubuntu.com/ubuntu-mini-iso/releases/noble/release/$name"
    $digest = 'd528bd5a55e287430cf2848a3e2a1799fb4c9737e1b2737c0d55913b65cda3cb'
    $destination = Join-Path $base 'downloads'
    $null = New-Item -ItemType Directory -Path $destination
    $script:program = Start-Program
    $main = Ready-Window
    Require (Wait-StatusBarText -Window $main -Pattern '^Balanced mode$') 'Not Balanced.'
    Invoke-PageButton -Window $main -Name 'Add'
    $null = Wait-PageElement -Window $main -Name 'Address' -Kind 'Edit'
    Require ((Get-PageFieldText -Window $main -Name 'Folder') -eq $destination) 'Wrong folder.'
    Open-PageFold -Window $main -Name 'More options'
    Set-PageFieldText -Window $main -Name 'Digest the file must have' -Text "sha-256:$digest"
    Set-PageFieldText -Window $main -Name 'Address' -Text $source
    $timer = [Diagnostics.Stopwatch]::StartNew()
    Invoke-PageButton -Window $main -Name 'Add download'
    $pattern = '^' + [regex]::Escape($name) + ' '
    $row = Wait-ListRow -Window $main -Position 0 -Pattern $pattern -TimeoutMilliseconds 30000
    Require $row 'No row after Add.'
    Select-ListRow -Window $main -Position 0
    $pauseAt = Wait-Until -TimeoutMilliseconds 180000 -IntervalMilliseconds 60 -Condition {
        $item = Find-PageElementById -Window $main -Id 'downloads-row-0'
        if ($null -ne $item) {
            $words = Get-ListRowText -Row $item
            if ($words -match 'Failed|Waits for you|Completed') { return $words }
            if ($words -match '(\d+) %' -and [int]$Matches[1] -ge 31) { return $words }
        }
    }
    Record-Result @{kind='before_pause'; row=$pauseAt; ms=$timer.ElapsedMilliseconds}
    Require ($pauseAt -match 'Fetching') 'Cannot pause an inactive transfer.'
    Invoke-PageCommand -Window $main -Name 'Pause'
    $paused = Wait-ListRow -Window $main -Position 0 -Pattern ($pattern + '.*Paused$') -TimeoutMilliseconds 20000
    Require $paused 'Pause was not confirmed.'
    Close-Window -Window $main
    Require ((Wait-WebViewEnded) -and -not $program.HasExited) 'Closing to tray failed.'
    $again = Start-Program
    Require ($again.WaitForExit(10000)) 'Reopen request failed.'
    $main = Ready-Window
    $restored = Wait-ListRow -Window $main -Position 0 -Pattern ($pattern + '.*Paused$')
    Require ($restored -eq $paused) 'Saved state changed across reopening.'
    Record-Result @{kind='tray'; paused=$paused; restored=$restored; ms=$timer.ElapsedMilliseconds}
    Select-ListRow -Window $main -Position 0
    Invoke-PageCommand -Window $main -Name 'Resume'
    $done = Wait-ListRow -Window $main -Position 0 -Pattern ($pattern + '.*(Completed|Failed|Waits for you)$') -TimeoutMilliseconds 300000
    $finishedAt = $timer.ElapsedMilliseconds
    Require ($done -match 'Completed$') 'Download was not completed.'
    $file = Join-Path $destination $name
    $actual = Get-Sha256 -Path $file
    $bytes = (Get-Item -LiteralPath $file).Length
    Require ($bytes -eq 102651904 -and $actual -eq $digest) 'Size or SHA-256 mismatch.'
    Quit-Bench
    $script:service = Start-EngineService -Path $programs.Harness -DataDir (Join-Path $base 'data')
    $null = Send-ServiceHello -Service $service
    $list = Get-ServiceResult -Service $service -Method 'downloads.list' -Params @{length=2}
    Require ($list.matching -eq 1) 'Expected one download.'
    $detail = Get-ServiceResult -Service $service -Method 'downloads.get' -Params @{id=$list.rows[0].id; history=100}
    $reused = @($detail.history | Where-Object { $_.kind -eq 'taken_up' } | ForEach-Object { $_.bytes })
    Require ($reused.Count -gt 0 -and $reused[0] -gt 0 -and $detail.download.integrity -eq 'hash_verified') 'No verified resume.'
    Record-Result @{
        kind='ubuntu'; source=$source; bytes=$bytes; sha256=$actual; row=$done; reused=$reused
        elapsed_ms=$finishedAt; integrity=$detail.download.integrity; generation=$detail.generation
    }
    $null = Stop-EngineService -Service $service
    $script:service = $null
}


# The list-only executable is built by build-list-benchmark.ps1 from the release
# assets. It refuses to start without a diagnostic data folder.
function Measure-List {
    $fixture = Join-Path (Get-RepositoryRoot) 'target\release\packetloom-list-bench.exe'
    Require (Test-Path -LiteralPath $fixture) 'Build the list benchmark first.'
    $addresses = @(foreach ($n in 0..99999) { 'http://127.0.0.1:9/sample-{0:d6}.bin' -f $n })
    $layout = @{columns = @('name','size','state','added','completed' | ForEach-Object {
        @{id=$_; shown=$true; width=110}
    })}
    Setup-Records 'list' $addresses $true $layout
    foreach ($iteration in 1..$Rounds) {
        $watch = [Diagnostics.Stopwatch]::StartNew()
        $script:program = Start-Program -Below 'empty'
        $main = Wait-MainWindow -ProcessId $program.Id
        Require (Wait-PageText -Window $main -Pattern '^No downloads yet$') 'Empty list did not load.'
        $emptyMs = $watch.ElapsedMilliseconds
        Record-Result @{
            kind='empty'; iteration=$iteration; ms=$emptyMs; renderer=(Read-Cost).renderer
        }
        Quit-Bench
        $watch = [Diagnostics.Stopwatch]::StartNew()
        $script:program = Start-Program -Below 'list'
        $main = Wait-MainWindow -ProcessId $program.Id
        $first = Wait-ListRow -Window $main -Position 0 -Pattern '^sample-099999\.bin' -TimeoutMilliseconds 20000
        $elapsed = $watch.ElapsedMilliseconds
        Require ($first -and (Get-ListRowCount -Window $main) -eq 100000) 'Wrong list size.'
        Record-Result @{kind='startup'; iteration=$iteration; ms=$elapsed; renderer=(Read-Cost).renderer; rows=@(Get-ListRows -Window $main).Count}
        Quit-Bench
    }
    $script:program = Start-Program -Below 'list' -Path $fixture
    $main = Ready-Window
    $samples = @{}
    $result = $null
    $deadline = [Diagnostics.Stopwatch]::StartNew()
    while ($deadline.Elapsed.TotalSeconds -lt 600) {
        $errorNode = Find-PageElementById -Window $main -Id 'bench-error'
        if ($errorNode) { throw "List benchmark: $($errorNode.Current.Name)" }
        $node = Find-PageElementById -Window $main -Id 'bench-result'
        if ($null -ne $node -and $node.Current.Name -like '{*') {
            $result = $node.Current.Name | ConvertFrom-Json
            if ($result.stage -eq 'done') { break }
            if (-not $samples.ContainsKey($result.stage)) {
                $cost = Read-Cost
                Require ($cost.renderer -gt 0) 'No renderer at sample.'
                $samples[$result.stage] = $cost.renderer
                Record-Result @{
                    kind='cycle'; stage=$result.stage; renderer=$cost.renderer
                    rows=@(Get-ListRows -Window $main).Count; elapsed_ms=$deadline.ElapsedMilliseconds
                    renderer_ids=@(Get-WebViewProcesses | Where-Object {
                        $_.CommandLine -match '--type=renderer'
                    } | ForEach-Object { [int]$_.ProcessId })
                }
            }
        }
        Start-Sleep -Milliseconds 250
    }
    Require ($result.stage -eq 'done' -and $result.samples.Count -eq 1000 -and $samples.Count -eq 9) 'Incomplete list measurements.'
    Record-Result @{kind='list'; sha256=Get-Sha256 $fixture; renderer_bytes=$samples; results=$result}
    # The last action was a search. Return to the unfiltered 100k list and let
    # normal WebView garbage collection run without forcing a collection.
    Set-PageFieldText -Window $main -Name 'Search the downloads' -Text ''
    Require (Wait-Until -TimeoutMilliseconds 10000 -Condition {
        (Get-ListRowCount -Window $main) -eq 100000
    }) 'Full list not restored.'
    $cooldown = [Diagnostics.Stopwatch]::StartNew()
    foreach ($moment in 0, 5, 15, 30, 60) {
        $wait = $moment * 1000 - $cooldown.ElapsedMilliseconds
        if ($wait -gt 0) { Start-Sleep -Milliseconds $wait }
        $cost = Read-Cost
        Record-Result @{
            kind='cooldown'; ms=$cooldown.ElapsedMilliseconds; renderer=$cost.renderer
            rows=@(Get-ListRows -Window $main).Count; records=Get-ListRowCount -Window $main
        }
    }
    Quit-Bench
}

$finished = $false
try {
    Record-Result @{kind='build'; scenario=$Scenario; sha256=Get-Sha256 (Get-ProgramPath); started=(Get-Date).ToString('o')}
    switch ($Scenario) {
        'S9' {
            foreach ($index in 0..2) {
                $servers += Start-FaultServer -Path $programs.Server -Arguments @('--size','134217728','--rate-total','524288')
            }
            $orders = @('open min tray','min tray open','tray open min')
            if ($Covered) { $orders = @('open covered min tray','covered open tray min','min tray open covered') }
            foreach ($round in 1..$Rounds) {
                Measure-Work -RoundIndex $round -Order ($orders[$round - 1] -split ' ')
            }
        }
        'Small' {
            $servers += Start-FaultServer -Path $programs.Server -Arguments @('--size','1048576')
            Measure-Small
        }
        'Ubuntu' { Measure-Ubuntu }
        'List' { Measure-List }
    }
    $finished = $true
} finally {
    if ($null -ne $service) { Stop-EngineServiceByForce $service }
    if ($null -ne $program -and -not $program.HasExited) {
        try {
            $null = Request-ProgramQuit
            if (-not $program.WaitForExit(1500)) {
                $main = Wait-MainWindow -ProcessId $program.Id
                Invoke-PageButton -Window $main -Name 'Quit and resume next time'
                $null = $program.WaitForExit(15000)
            }
        } catch { Write-Warning 'Test window cleanup incomplete.' }
    }
    foreach ($serverProcess in $servers) {
        $account = Stop-FaultServer -Server $serverProcess
        Require ($account.violations -eq 0) 'Unexpected server request.'
    }
    Require ($ownBefore -eq (Get-OwnFolderState)) 'The normal application folder changed.'
    if ($finished -and (Wait-WebViewEnded)) { Remove-RunFolders }
    else { Write-Host "Isolated run retained: $(Hide-UserFolder $base)" }
}
