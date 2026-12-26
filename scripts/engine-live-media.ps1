<#
.SYNOPSIS
    The live checks of Phase 8 (Decision K): the media the owner named, through the release engine
    with the official yt-dlp, fetched by the engine's own `tools.install`, and this machine's Node
    as the JavaScript runtime.

.DESCRIPTION
    Runs `packetloom-engine serve` on a data folder below `target\tmp`, speaks to it as any client
    does (one request a line on its standard input), and:

      1. lists the tools, has the engine fetch the pinned yt-dlp from its release host, names this
         machine's Node as the runtime (`tools.use_own`), acknowledges the Media page's words and
         sets `media.js_runtime` to `node`;
      2. for each address the owner named: `media.probe` (timed), the answer written beside the
         results; a format chosen by this script (a native single file where the source offers
         one, else a modest single file of the tool's, or the one named with `-Formats`); then
         `media.enqueue`, and the download followed to its end, with the engine's processor time
         and peak memory before and after (M2's real-tool half, docs/phase-8-plan.md, section 9);
      3. round J by hand (docs/phase-8-plan.md, section 2.11): the first delegated transfer is
         ended by force `-KillAfterSeconds` after it was queued, the temporary folder of the tools
         is read for what the official yt-dlp left behind (`_MEI<number>`, PyInstaller's unpacking),
         `tools.list` is asked whether its count of bytes holds it, the engine is started again on
         the same folder, and the transfer is followed to its end;
      4. M1's real-tool half: the official yt-dlp started once by hand for its version, timed, with
         the most bytes its unpacking held in the temporary folder;
      5. the raw JSON the tool prints for each address, with the wrapper's own flags and
         environment, written beside the results for the fixtures of the tests (scrubbed by hand
         afterwards: nothing of this machine may go into the repository).

    Every connection the engine and the tools under it make is read from the system's table
    while the run lasts, and each address is named afterwards and held against the hosts the
    owner and the sources named (exit criterion 11); the user's profile folders are compared
    before and after (section 8: the tools write nothing of the user's). The media files are
    not kept beyond the run folder, and nothing of them goes into the repository. Nothing is
    installed on the machine: the tool lives in the run's data folder.

.EXAMPLE
    powershell -ExecutionPolicy Bypass -File scripts\engine-live-media.ps1 -SkipBuild -Addresses "https://commons.wikimedia.org/wiki/File:Example.ogv"
#>
[CmdletBinding()]
param(
    # The addresses the owner named, in the order they are to be checked.
    [Parameter(Mandatory)][string[]]$Addresses,
    # A format id for each address, in the same order, where this script is not to choose
    # ("" chooses). Fewer entries than addresses: the rest are chosen.
    [string[]]$Formats = @(),
    # The run's folder. Below target\tmp without this.
    [string]$Folder,
    # This machine's Node, the runtime of Decision K.
    [string]$Node,
    # Round J by hand: the first delegated transfer is ended by force as soon as the engine
    # reports bytes held, or this many seconds after it was queued, whichever is first. Zero: no
    # kill.
    [double]$KillAfterSeconds = 20.0,
    [switch]$SkipBuild
)

. (Join-Path $PSScriptRoot "engine-common.ps1")
[System.Threading.Thread]::CurrentThread.CurrentCulture = [System.Globalization.CultureInfo]::InvariantCulture

$root = Get-RepositoryRoot
if (-not $Folder) {
    $Folder = Join-Path $root "target\tmp\live-media"
}
if (-not $Node) {
    $found = Get-Command node -ErrorAction SilentlyContinue
    if ($null -eq $found) {
        throw "Node was not found on this machine; name it with -Node"
    }
    $Node = $found.Source
}
$engine = Join-Path $root "target\release\packetloom-engine.exe"
if (-not $SkipBuild) {
    Invoke-Cargo @("build", "--release", "--package", "dlm-engine")
}
if (-not (Test-Path -LiteralPath $engine)) {
    throw "$engine has not been built"
}

$data = Join-Path $Folder "data"
$downloads = Join-Path $Folder "downloads"
$results = Join-Path $Folder "results"
foreach ($place in @($data, $downloads, $results)) {
    $null = New-Item -ItemType Directory -Force -Path $place
}
$tools = Join-Path $data "tools"
$toolsTmp = Join-Path $tools "tmp"
$summary = [ordered]@{
    started_at = (Get-Date).ToUniversalTime().ToString("yyyy-MM-ddTHH:mm:ssZ")
    engine = $engine
    node = $Node
    node_version = (& $Node --version 2>&1 | Out-String).Trim()
    addresses = @()
}

function Write-Json {
    param([Parameter(Mandatory)][string]$Path, [Parameter(Mandatory)]$Value)
    [IO.File]::WriteAllText($Path, ($Value | ConvertTo-Json -Depth 12), (New-Object System.Text.UTF8Encoding($false)))
}

# The bytes of every file under a folder; zero for a folder with none.
function Get-BytesUnder {
    param([Parameter(Mandatory)][string]$Path)
    $bytes = 0L
    foreach ($file in @(Get-ChildItem -LiteralPath $Path -Recurse -File -ErrorAction SilentlyContinue)) {
        $bytes += [long]$file.Length
    }
    return $bytes
}

# What PyInstaller left in the tools' temporary folder: every `_MEI<number>` folder with its bytes.
function Get-UnpackedFolders {
    if (-not (Test-Path -LiteralPath $toolsTmp)) {
        return @()
    }
    return @(Get-ChildItem -LiteralPath $toolsTmp -Directory -Filter "_MEI*" | ForEach-Object {
        [pscustomobject]@{ name = $_.Name; bytes = (Get-BytesUnder -Path $_.FullName) }
    })
}

function Get-ToolsBytes {
    param($Service)
    $listed = Get-ServiceResult -Service $Service -Method "tools.list"
    return [pscustomobject]@{ listed = $listed; folder_bytes = [long]$listed.folder_bytes }
}

# The download asked after every second until it ends one way or another, or needs the user.
function Wait-DownloadEnd {
    param([Parameter(Mandatory)]$Service, [Parameter(Mandatory)][long]$Id, [int]$TimeoutSeconds = 1800)
    $ending = @("completed", "failed", "stopped", "needs_attention")
    $watch = [Diagnostics.Stopwatch]::StartNew()
    while ($true) {
        $row = (Get-ServiceResult -Service $Service -Method "downloads.get" -Params @{ id = $Id }).download
        if ($ending -contains "$($row.state)" -or $watch.Elapsed.TotalSeconds -gt $TimeoutSeconds) {
            return $row
        }
        Start-Sleep -Seconds 1
    }
}

# The tool's processes that live on after the engine was ended by force: yt-dlp (the PyInstaller
# bootloader and the program it unpacked) and the runtime under it.
function Get-ToolProcesses {
    $filter = "Name='yt-dlp.exe' OR Name='node.exe' OR Name='deno.exe' OR Name='qjs.exe'"
    $all = @(Get-CimInstance -ClassName Win32_Process -Filter $filter -ErrorAction SilentlyContinue)
    $ids = @{}
    $tools = @($all | Where-Object { $_.Name -eq "yt-dlp.exe" })
    foreach ($tool in $tools) { $ids[[int]$tool.ProcessId] = $tool.Name }
    foreach ($other in @($all | Where-Object { $_.Name -ne "yt-dlp.exe" })) {
        if ($ids.ContainsKey([int]$other.ParentProcessId)) { $ids[[int]$other.ProcessId] = $other.Name }
    }
    return @($ids.GetEnumerator() | ForEach-Object { [pscustomobject]@{ pid = $_.Key; name = $_.Value } })
}

# Every connection the engine and the tools under it make, read from the system's table of
# connections five times a second in a job of its own, so that each address can be named
# afterwards. Exit criterion 11 (docs/phase-8-plan.md, section 10): the live checks reach only
# the hosts the owner named and the release host of the pin.
function Start-ConnectionWatch {
    param([Parameter(Mandatory)][string]$StopFile, [Parameter(Mandatory)][string]$OutFile, [Parameter(Mandatory)][int]$OwnerPid)
    return Start-Job -ArgumentList $StopFile, $OutFile, $OwnerPid -ScriptBlock {
        param($StopFile, $OutFile, $OwnerPid)
        $filter = "Name='packetloom-engine.exe' OR Name='yt-dlp.exe' OR Name='node.exe' OR Name='deno.exe' OR Name='qjs.exe'"
        $watched = @{}
        $connections = @{}
        $readings = 0
        while (-not (Test-Path -LiteralPath $StopFile)) {
            $processes = @(Get-CimInstance -ClassName Win32_Process -Filter $filter -ErrorAction SilentlyContinue)
            foreach ($pass in 1..3) {
                foreach ($process in $processes) {
                    $id = [int]$process.ProcessId
                    if ($watched.ContainsKey($id)) { continue }
                    $parent = [int]$process.ParentProcessId
                    $ofTheScript = $parent -eq $OwnerPid -and ($process.Name -eq "packetloom-engine.exe" -or $process.Name -eq "yt-dlp.exe")
                    if ($ofTheScript -or $watched.ContainsKey($parent)) {
                        $watched[$id] = [pscustomobject]@{ pid = $id; name = $process.Name; parent = $parent }
                    }
                }
            }
            $readings += 1
            if ($watched.Count -gt 0) {
                $tcp = @(Get-NetTCPConnection -OwningProcess @($watched.Keys) -ErrorAction SilentlyContinue)
                foreach ($row in $tcp) {
                    if ($row.State -eq "Listen" -or $row.State -eq "Bound" -or $row.RemotePort -eq 0) { continue }
                    $owner = $watched[[int]$row.OwningProcess]
                    $key = "$($owner.name)|$($row.RemoteAddress)|$($row.RemotePort)"
                    if (-not $connections.ContainsKey($key)) {
                        $connections[$key] = [pscustomobject]@{ process = $owner.name; pid = $owner.pid; remote = "$($row.RemoteAddress)"; port = [int]$row.RemotePort; first_seen = (Get-Date).ToUniversalTime().ToString("HH:mm:ss.fff"); readings = 0 }
                    }
                    $connections[$key].readings += 1
                }
            }
            Start-Sleep -Milliseconds 200
        }
        $result = [ordered]@{
            readings = $readings
            watched = @($watched.Values | Sort-Object pid)
            connections = @($connections.Values | Sort-Object first_seen)
        }
        [IO.File]::WriteAllText($OutFile, ($result | ConvertTo-Json -Depth 6), (New-Object System.Text.UTF8Encoding($false)))
    }
}

# What the user's profile folders hold at their top, two levels deep, and the temporary folder
# at its top: compared before and after, so that a tool that wrote into the user's own folders
# would be seen (docs/phase-8-plan.md, section 8).
function Get-ProfileSnapshot {
    $roots = @(
        @{ path = $env:USERPROFILE; depth = 1 },
        @{ path = $env:APPDATA; depth = 1 },
        @{ path = $env:LOCALAPPDATA; depth = 1 },
        @{ path = $env:TEMP; depth = 0 }
    )
    $entries = @{}
    foreach ($root in $roots) {
        if (-not (Test-Path -LiteralPath $root.path)) { continue }
        foreach ($entry in @(Get-ChildItem -LiteralPath $root.path -Force -Depth $root.depth -ErrorAction SilentlyContinue)) {
            $entries[$entry.FullName] = $true
        }
    }
    return $entries
}

# One address: the probe, the choice of a format, the transfer, and round J by hand on the
# first delegated one.
function Invoke-OneAddress {
    param([Parameter(Mandatory)]$Service, [Parameter(Mandatory)][string]$Address, [string]$Format, [int]$Index)
    $name = "address-$Index"
    $record = [ordered]@{ address = $Address; name = $name }
    $watch = [Diagnostics.Stopwatch]::StartNew()
    $answer = Invoke-ServiceRequest -Service $Service -Method "media.probe" -Params @{ url = $Address } -TimeoutSeconds 180
    $record.probe_ms = [int]$watch.ElapsedMilliseconds
    if (-not $answer.ok) {
        $record.probe_refused = "$($answer.error.code): $($answer.error.message)"
        Write-Host "  probe refused: $($record.probe_refused)"
        return $record
    }
    $probed = $answer.result
    Write-Json -Path (Join-Path $results "$name.probe.json") -Value $probed
    $record.kind = "$($probed.kind)"
    if ($probed.kind -ne "single") {
        Write-Host "  the address is a $($probed.kind), not an item; nothing is queued"
        return $record
    }
    $item = $probed.item
    $record.title = "$($item.title)"
    $record.extractor = "$($item.extractor)"
    $record.formats = @($item.formats).Count
    # The format: the one named, else a native single file (the smallest with a known size),
    # else a modest single file of the tool's: `22` or `18` where the source is YouTube (720p
    # or 360p, picture and sound in one), else the smallest by size, else the first single file.
    $chosen = $null
    if ($Format) {
        $chosen = $item.formats | Where-Object { $_.id -eq $Format } | Select-Object -First 1
        if ($null -eq $chosen) { throw "the format $Format is not one the page offers" }
    } else {
        $files = @($item.formats | Where-Object { $_.shape -eq "file" })
        $native = @($files | Where-Object { $_.transfer -eq "native" -and $null -ne $_.PSObject.Properties["size"] } | Sort-Object { [long]$_.size })
        if ($native.Count -gt 0) {
            $chosen = $native[0]
        } else {
            $delegated = @($files | Where-Object { $_.transfer -eq "delegated" })
            $chosen = $delegated | Where-Object { $_.id -eq "22" } | Select-Object -First 1
            if ($null -eq $chosen) { $chosen = $delegated | Where-Object { $_.id -eq "18" } | Select-Object -First 1 }
            if ($null -eq $chosen) {
                $sized = @($delegated | Where-Object { $null -ne $_.PSObject.Properties["size"] } | Sort-Object { [long]$_.size })
                $chosen = if ($sized.Count -gt 0) { $sized[0] } elseif ($delegated.Count -gt 0) { $delegated[0] } else { $null }
            }
        }
    }
    if ($null -eq $chosen) {
        Write-Host "  no single file to queue"
        $record.queued = $false
        return $record
    }
    # A field a format may leave out (the resolution of sound, the size the source does not state).
    $field = { param($Object, $Name) if ($null -ne $Object.PSObject.Properties[$Name]) { $Object.$Name } else { $null } }
    $record.format = [ordered]@{ id = "$($chosen.id)"; transfer = "$($chosen.transfer)"; container = "$(& $field $chosen 'container')"; resolution = "$(& $field $chosen 'resolution')"; size = (& $field $chosen 'size'); size_is_estimate = (& $field $chosen 'size_is_estimate') }
    Write-Host "  format $($chosen.id) ($($chosen.transfer), $(& $field $chosen 'container'), $(& $field $chosen 'resolution'), $(& $field $chosen 'size') bytes)"
    $before = Get-ProcessCounters -Process $Service.Process
    $watch.Restart()
    $queued = Get-ServiceResult -Service $Service -Method "media.enqueue" -Params @{ url = $Address; folder = $downloads; format = "$($chosen.id)" }
    $id = [long]$queued.id
    $record.queued = $true
    $record.id = $id
    $record.delegated = $null -ne $queued.media -and $null -ne $queued.media.PSObject.Properties["delegated"] -and [bool]$queued.media.delegated
    $record.file_name = "$($queued.file_name)"

    $killed = $false
    if ($record.delegated -and $KillAfterSeconds -gt 0 -and -not $script:killMade) {
        # Round J by hand: the engine ended by force while the tool is at work, as soon as bytes
        # are held, or at the ceiling.
        $untilTheKill = [Diagnostics.Stopwatch]::StartNew()
        do {
            Start-Sleep -Milliseconds 100
            $rowBefore = (Get-ServiceResult -Service $Service -Method "downloads.get" -Params @{ id = $id }).download
        } while ([long]$rowBefore.downloaded_size -eq 0 -and "$($rowBefore.state)" -notin @("completed", "failed") -and $untilTheKill.Elapsed.TotalSeconds -lt $KillAfterSeconds)
        $record.state_at_the_kill = "$($rowBefore.state)"
        $record.held_at_the_kill = $rowBefore.downloaded_size
        $record.ms_from_the_queue_to_the_kill = [int]$untilTheKill.ElapsedMilliseconds
        $unpackedBefore = Get-UnpackedFolders
        $toolsBefore = @(Get-ToolProcesses)
        $engineProcessId = $Service.Process.Id
        Stop-EngineServiceByForce -Service $Service
        $script:killMade = $true
        $killed = $true
        # The tool's processes after the engine is gone: the engine ends them when it ends by
        # itself (kill_on_drop); ended by force, it cannot, and the tool lives until its next
        # write to the pipe nobody reads fails. How long that takes is written down.
        $watchTools = [Diagnostics.Stopwatch]::StartNew()
        $toolsAfter = @(Get-ToolProcesses)
        $record.tool_processes_at_the_kill = @($toolsBefore | ForEach-Object { $_.name })
        while ($toolsAfter.Count -gt 0 -and $watchTools.Elapsed.TotalSeconds -lt 60) {
            Start-Sleep -Milliseconds 200
            $toolsAfter = @(Get-ToolProcesses)
        }
        $record.tool_processes_gone_after_ms = if ($toolsAfter.Count -eq 0) { [int]$watchTools.ElapsedMilliseconds } else { -1 }
        $record.tool_processes_left = @($toolsAfter | ForEach-Object { $_.name })
        if ($toolsAfter.Count -gt 0) {
            foreach ($left in $toolsAfter) { Stop-Process -Id $left.pid -Force -ErrorAction SilentlyContinue }
            Start-Sleep -Milliseconds 500
        }
        $part = Get-ChildItem -LiteralPath $downloads -File -Filter "*.part" -ErrorAction SilentlyContinue | Select-Object -First 1
        $record.part_after_the_kill = if ($null -ne $part) { $part.Length } else { 0 }
        $unpackedAfter = Get-UnpackedFolders
        $record.unpacked_before_the_kill = @($unpackedBefore)
        $record.unpacked_after_the_kill = @($unpackedAfter)
        $record.engine_process_at_the_kill = $engineProcessId
        Write-Host "  ended by force $($record.ms_from_the_queue_to_the_kill) ms after the queue: state $($record.state_at_the_kill), held $($record.held_at_the_kill), tool processes at the kill $($toolsBefore.Count), gone after $($record.tool_processes_gone_after_ms) ms (left: $($toolsAfter.Count)), part file $($record.part_after_the_kill) bytes, unpacked folders left: $(@($unpackedAfter).Count)"
        # The next engine on the same folder.
        $Service = Start-EngineService -Path $engine -DataDir $data
        $script:service = $Service
        $null = Send-ServiceHello -Service $Service
        $listedAfter = Get-ToolsBytes -Service $Service
        $record.tools_bytes_after_the_kill = $listedAfter.folder_bytes
        $onDisk = Get-BytesUnder -Path $tools
        $record.tools_bytes_on_disk_after_the_kill = $onDisk
        $rowAfter = (Get-ServiceResult -Service $Service -Method "downloads.get" -Params @{ id = $id }).download
        $record.state_at_the_next_start = "$($rowAfter.state)"
        $before = Get-ProcessCounters -Process $Service.Process
    }

    $row = Wait-DownloadEnd -Service $Service -Id $id -TimeoutSeconds 1800
    if ($row.state -ne "completed") {
        $record.ended = "not completed: $($row.state) ($($row.error))"
        $record.error_detail = "$((Get-ServiceResult -Service $Service -Method "downloads.get" -Params @{ id = $id }).error_detail)"
        Write-Host "  not completed: $($row.state) $($row.error) $($record.error_detail)"
        return $record
    }
    $record.transfer_ms = [int]$watch.ElapsedMilliseconds
    $after = Get-ProcessCounters -Process $Service.Process
    $file = Join-Path $downloads $row.file_name
    $record.ended = "completed"
    $record.file_bytes = if (Test-Path -LiteralPath $file) { (Get-Item -LiteralPath $file).Length } else { -1 }
    $record.downloaded_size = $row.downloaded_size
    $record.total_size = $row.total_size
    $record.part_files_left = @(Get-ChildItem -LiteralPath $downloads -File -Filter "*.part" -ErrorAction SilentlyContinue).Count
    $record.engine_cpu_s = [Math]::Round(($after.UserSeconds + $after.KernelSeconds) - ($before.UserSeconds + $before.KernelSeconds), 3)
    $record.engine_peak_private_mb = [Math]::Round($after.PeakPrivateBytes / 1MB, 1)
    $record.killed = $killed
    Write-Host "  completed: $($record.file_bytes) bytes in $($record.transfer_ms) ms; engine cpu $($record.engine_cpu_s) s, peak private $($record.engine_peak_private_mb) MB"
    return $record
}

$script:killMade = $false
$profileBefore = Get-ProfileSnapshot
$stopFile = Join-Path $results "watch.stop"
$watchFile = Join-Path $results "connections.json"
foreach ($stale in @($stopFile, $watchFile)) { Remove-Item -LiteralPath $stale -Force -ErrorAction SilentlyContinue }
$watcher = Start-ConnectionWatch -StopFile $stopFile -OutFile $watchFile -OwnerPid $PID
Start-Sleep -Milliseconds 1500
$service = Start-EngineService -Path $engine -DataDir $data
$script:service = $service
try {
    $hello = Send-ServiceHello -Service $service
    $summary.engine_version = "$($hello.result.engine_version)"
    $summary.tools_at_first = Get-ServiceResult -Service $service -Method "tools.list"

    Write-Host "fetching the pinned yt-dlp through tools.install"
    $watch = [Diagnostics.Stopwatch]::StartNew()
    $installed = Invoke-ServiceRequest -Service $service -Method "tools.install" -Params @{ tool = "yt_dlp" } -TimeoutSeconds 600
    $summary.install_ms = [int]$watch.ElapsedMilliseconds
    if (-not $installed.ok) {
        throw "tools.install refused: $($installed.error.code): $($installed.error.message)"
    }
    $summary.tools_after_install = $installed.result
    $ytDlp = $installed.result.tools | Where-Object { $_.tool -eq "yt_dlp" } | Select-Object -First 1
    $summary.yt_dlp = $ytDlp
    Write-Host "  yt-dlp $($ytDlp.version) ($($ytDlp.source)) in $($summary.install_ms) ms"

    Write-Host "naming this machine's Node as the runtime"
    $own = Get-ServiceResult -Service $service -Method "tools.use_own" -Params @{ tool = "js_runtime"; path = $Node }
    $summary.tools_with_node = $own
    $null = Get-ServiceResult -Service $service -Method "settings.set" -Params @{ media = @{ acknowledged = $true; js_runtime = "node" } }
    $summary.tools_in_use = Get-ServiceResult -Service $service -Method "tools.list"
    $runtime = $summary.tools_in_use.tools | Where-Object { $_.tool -eq "js_runtime" } | Select-Object -First 1
    Write-Host "  runtime in use: $($runtime.source) $($runtime.runtime) $($runtime.version) at $($runtime.path)"

    for ($index = 0; $index -lt $Addresses.Count; $index++) {
        $format = if ($index -lt $Formats.Count) { $Formats[$index] } else { "" }
        Write-Host "address $($index + 1): $($Addresses[$index])"
        $record = Invoke-OneAddress -Service $script:service -Address $Addresses[$index] -Format $format -Index ($index + 1)
        $summary.addresses += $record
        $service = $script:service
    }

    $summary.tools_at_the_end = Get-ToolsBytes -Service $service
    $summary.unpacked_at_the_end = @(Get-UnpackedFolders)
    $ending = Stop-EngineService -Service $service
    $summary.engine_exit = $ending.ExitCode
} catch {
    $summary.failure = "$_"
    Write-Host "FAILED: $_"
    if (-not $script:service.Process.HasExited) {
        Stop-EngineServiceByForce -Service $script:service
    }
}

# M1's real-tool half, and the raw JSON for the fixtures, with the tool as the engine fetched it.
$program = Get-ChildItem -LiteralPath (Join-Path $tools "yt_dlp") -Recurse -Filter "yt-dlp.exe" -ErrorAction SilentlyContinue | Select-Object -First 1
if ($null -ne $program) {
    $environment = @{
        SYSTEMROOT = $env:SystemRoot; SystemDrive = $env:SystemDrive
        PATH = $program.DirectoryName
        TEMP = $toolsTmp; TMP = $toolsTmp
        USERPROFILE = (Join-Path $tools "home"); APPDATA = (Join-Path $tools "home\appdata"); LOCALAPPDATA = (Join-Path $tools "home\localappdata")
    }
    foreach ($place in @($toolsTmp, $environment.USERPROFILE, $environment.APPDATA, $environment.LOCALAPPDATA)) {
        $null = New-Item -ItemType Directory -Force -Path $place
    }
    $fixed = @("--ignore-config", "--no-plugin-dirs", "--no-remote-components", "--no-cache-dir", "--color", "never", "--encoding", "utf-8", "--no-overwrites", "--socket-timeout", "30", "--retries", "3")
    function Start-Tool {
        param([string[]]$Arguments)
        $start = New-Object System.Diagnostics.ProcessStartInfo
        $start.FileName = $program.FullName
        $start.Arguments = (@($Arguments | ForEach-Object { ConvertTo-QuotedArgument $_ })) -join " "
        $start.WorkingDirectory = $toolsTmp
        $start.UseShellExecute = $false
        $start.CreateNoWindow = $true
        $start.RedirectStandardOutput = $true
        $start.RedirectStandardError = $true
        $start.StandardOutputEncoding = [System.Text.Encoding]::UTF8
        $start.StandardErrorEncoding = [System.Text.Encoding]::UTF8
        $start.EnvironmentVariables.Clear()
        foreach ($key in $environment.Keys) { $start.EnvironmentVariables[$key] = $environment[$key] }
        return [System.Diagnostics.Process]::Start($start)
    }
    # The version: timed, and the most bytes the unpacking held meanwhile, the folders that were
    # there before (left by a run ended by force) not counted.
    $unpackedBefore = @(Get-UnpackedFolders | ForEach-Object { $_.name })
    $watch = [Diagnostics.Stopwatch]::StartNew()
    $process = Start-Tool -Arguments @("--version")
    $output = $process.StandardOutput.ReadToEndAsync()
    $errors = $process.StandardError.ReadToEndAsync()
    $most = 0L
    while (-not $process.HasExited) {
        $now = 0L
        foreach ($unpacked in @(Get-UnpackedFolders | Where-Object { $unpackedBefore -notcontains $_.name })) { $now += [long]$unpacked.bytes }
        if ($now -gt $most) { $most = $now }
        Start-Sleep -Milliseconds 25
    }
    $process.WaitForExit()
    $summary.m1_real = [ordered]@{ version = $output.Result.Trim(); wall_ms = [int]$watch.ElapsedMilliseconds; unpacked_bytes_at_most = $most; unpacked_folders_before = @($unpackedBefore); exit_code = $process.ExitCode }
    Write-Host "yt-dlp --version by hand: $($summary.m1_real.version) in $($summary.m1_real.wall_ms) ms, at most $([Math]::Round($most / 1MB, 1)) MB unpacked"
    # The raw JSON of each address, as the wrapper asks for it.
    for ($index = 0; $index -lt $Addresses.Count; $index++) {
        $arguments = @($fixed) + @("--dump-single-json", "--no-playlist", "--flat-playlist", "-f", "bestvideo+bestaudio/best", "--no-js-runtimes", "--js-runtimes", "node:$Node", "--", $Addresses[$index])
        $process = Start-Tool -Arguments $arguments
        $output = $process.StandardOutput.ReadToEndAsync()
        $errors = $process.StandardError.ReadToEndAsync()
        $process.WaitForExit()
        [IO.File]::WriteAllText((Join-Path $results "address-$($index + 1).raw.json"), $output.Result, (New-Object System.Text.UTF8Encoding($false)))
        [IO.File]::WriteAllText((Join-Path $results "address-$($index + 1).raw.stderr.txt"), $errors.Result, (New-Object System.Text.UTF8Encoding($false)))
        Write-Host "raw JSON of address $($index + 1): exit $($process.ExitCode), $($output.Result.Length) characters"
    }
}

# The connections that were made, each address named through the system's cache of names where
# it holds it, and compared with the hosts the sources named: the pages, the files of the
# formats and the thumbnails of the raw JSON, and the release host of the pin.
Set-Content -LiteralPath $stopFile -Value "stop"
$null = Wait-Job -Job $watcher -Timeout 60
Receive-Job -Job $watcher -ErrorAction SilentlyContinue | Out-Null
Remove-Job -Job $watcher -Force -ErrorAction SilentlyContinue
$watched = $null
if (Test-Path -LiteralPath $watchFile) {
    $watched = Get-Content -LiteralPath $watchFile -Raw | ConvertFrom-Json
}
$namedHosts = @{}
$namedHosts["github.com"] = "the release host of the pin"
$namedHosts["objects.githubusercontent.com"] = "the release host of the pin (the asset)"
$namedHosts["release-assets.githubusercontent.com"] = "the release host of the pin (the asset)"
foreach ($address in $Addresses) {
    $namedHosts[([Uri]$address).Host.ToLowerInvariant()] = "named by the owner"
}
foreach ($raw in @(Get-ChildItem -LiteralPath $results -File -Filter "address-*.raw.json")) {
    foreach ($match in [regex]::Matches((Get-Content -LiteralPath $raw.FullName -Raw), 'https?://([A-Za-z0-9.-]+)')) {
        $hostName = $match.Groups[1].Value.ToLowerInvariant()
        if (-not $namedHosts.ContainsKey($hostName)) { $namedHosts[$hostName] = "named by the source in $($raw.Name)" }
    }
}
# Each named host resolved now, and each address that none of them resolves to looked up
# backwards: the names come from the system's resolver, which keeps no cache on this machine.
$resolved = @{}
foreach ($hostName in $namedHosts.Keys) {
    foreach ($answer in @(Resolve-DnsName -Name $hostName -Type A -DnsOnly -ErrorAction SilentlyContinue) + @(Resolve-DnsName -Name $hostName -Type AAAA -DnsOnly -ErrorAction SilentlyContinue)) {
        if ($answer.PSObject.Properties.Name -contains "IPAddress") { $resolved["$($answer.IPAddress)"] = $hostName }
    }
}
$reached = @()
if ($null -ne $watched) {
    foreach ($connection in @($watched.connections)) {
        $address = "$($connection.remote)"
        $backwards = @(Resolve-DnsName -Name $address -Type PTR -DnsOnly -ErrorAction SilentlyContinue | Where-Object { $_.PSObject.Properties.Name -contains "NameHost" } | ForEach-Object { "$($_.NameHost)" })
        $judged = "not named"
        if ($resolved.ContainsKey($address)) { $judged = "named: $($resolved[$address]) ($($namedHosts[$resolved[$address]]))" }
        elseif ($address -match '^(127\.|::1$|0\.0\.0\.0$|fe80:)') { $judged = "this machine" }
        $reached += [ordered]@{ process = $connection.process; remote = $address; port = $connection.port; first_seen = $connection.first_seen; readings = $connection.readings; backwards = $backwards; judged = $judged }
    }
    $summary.watch_readings = $watched.readings
    $summary.watched_processes = @($watched.watched)
}
$summary.connections = @($reached)
$summary.connections_not_named = @($reached | Where-Object { $_.judged -eq "not named" })
Write-Host "connections: $(@($reached).Count), of which not named: $(@($summary.connections_not_named).Count)"

# The user's profile folders after the run, against before.
$profileAfter = Get-ProfileSnapshot
$new = @($profileAfter.Keys | Where-Object { -not $profileBefore.ContainsKey($_) } | Sort-Object)
$temp = [IO.Path]::GetFullPath($env:TEMP).TrimEnd('\') + '\'
$summary.profile_new_entries = @($new | Where-Object { -not $_.StartsWith($temp, [StringComparison]::OrdinalIgnoreCase) })
$summary.temp_new_entries = @($new | Where-Object { $_.StartsWith($temp, [StringComparison]::OrdinalIgnoreCase) } | ForEach-Object { $_.Substring($temp.Length) })
$summary.temp_new_entries_of_a_tool = @($summary.temp_new_entries | Where-Object { $_ -match '_MEI|yt-dlp|ytdl|deno|node|npm' })
Write-Host "new in the profile folders: $(@($summary.profile_new_entries).Count); new in TEMP: $(@($summary.temp_new_entries).Count), of a tool: $(@($summary.temp_new_entries_of_a_tool).Count)"
$summary.ended_at = (Get-Date).ToUniversalTime().ToString("yyyy-MM-ddTHH:mm:ssZ")
Write-Json -Path (Join-Path $results "summary.json") -Value $summary
Write-Host "summary: $(Join-Path $results 'summary.json')"
if ($summary.Contains("failure")) { exit 1 }
