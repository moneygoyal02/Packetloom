<#
.SYNOPSIS
    The measurement M1 of Phase 10, subphase 10B (docs/phase-10-plan.md, sections 4.2 and 9.2):
    `tools.list` ten times in one run of the engine with the official yt-dlp and this machine's
    Node, the tool's starts counted beside the time of each answer.

.DESCRIPTION
    Runs `packetloom-engine serve` on a data folder below `target\tmp`, has the engine fetch the
    pinned yt-dlp through its own `tools.install` (the one thing here that reaches another
    machine: the release page and the file of the pin, on the owner's word for this
    measurement; a copy fetched by a run before is kept and used again), names this machine's
    Node as the runtime (`tools.use_own`, `media.js_runtime = node`), and then asks `tools.list`
    ten times, a quarter of a second apart, timing each answer. Meanwhile a job of its own reads
    the system's table of processes twenty times a second for every yt-dlp, Node, Deno or
    QuickJS process (their command lines say what each start was for) and the `_MEI<number>`
    folders the official tool unpacks itself into below the tools' temporary folder, so that
    every start of the tool is counted whether or not the engine logs it (the wrapper of the
    media manager logs no start of its own). The results go to docs/reports/data/phase-10/
    tools-list-<label>.json with every path of the run, of the repository and of the user
    replaced by a placeholder.

.EXAMPLE
    powershell -ExecutionPolicy Bypass -File scripts\engine-measure-tools.ps1 -SkipBuild -Label before
#>
[CmdletBinding()]
param(
    # The run's folder. Below target\tmp without this; kept between runs, so that the fetched
    # copy of the tool serves the run after as well.
    [string]$Folder,
    # This machine's Node. Found on the PATH without this.
    [string]$Node,
    # The label of the results file: `before` the mend of section 4.2, `after` it.
    [string]$Label = "before",
    # How many times `tools.list` is asked once the tools are in place.
    [int]$Calls = 10,
    # No watch of the processes: for the times alone, since the watch's reading of the
    # system's table of processes twenty times a second costs the machine something.
    [switch]$NoWatch,
    [switch]$SkipBuild
)

. (Join-Path $PSScriptRoot "engine-common.ps1")
[System.Threading.Thread]::CurrentThread.CurrentCulture = [System.Globalization.CultureInfo]::InvariantCulture

$root = Get-RepositoryRoot
if (-not $Folder) {
    $Folder = Join-Path $root "target\tmp\measure-tools"
}
if (-not $Node) {
    $found = Get-Command node -ErrorAction SilentlyContinue
    if ($null -eq $found) {
        throw "Node was not found on the PATH; name it with -Node."
    }
    $Node = $found.Source
}
$programs = Build-EnginePrograms -Profile release -SkipBuild:$SkipBuild
$engine = $programs.Harness
$data = Join-Path $Folder "data"
$results = Join-Path $root "docs\reports\data\phase-10"
foreach ($place in @($data, $results)) {
    $null = New-Item -ItemType Directory -Force -Path $place
}
$tools = Join-Path $data "tools"
$toolsTmp = Join-Path $tools "tmp"
$resultsFile = Join-Path $results "tools-list-$Label.json"

# The text as the repository takes it: the run's folder, the repository, the user's folder and
# this machine's Node as placeholders.
function Hide-Places {
    param([AllowEmptyString()][string]$Text)
    $hidden = $Text
    foreach ($pair in @(@($Folder, "<run>"), @($root, "<repo>"), @($Node, "<this machine's Node>"), @($env:USERPROFILE, "<USERPROFILE>"))) {
        if ($pair[0]) {
            $hidden = $hidden.Replace($pair[0], $pair[1])
            $hidden = $hidden.Replace($pair[0].Replace("\", "\\"), $pair[1])
        }
    }
    return $hidden
}

function Get-UnpackedFolders {
    if (-not (Test-Path -LiteralPath $toolsTmp)) {
        return @()
    }
    return @(Get-ChildItem -LiteralPath $toolsTmp -Directory -Filter "_MEI*" -ErrorAction SilentlyContinue | ForEach-Object { $_.Name })
}

# The watch of the tool's processes and of the unpacked folders, in a job of its own: every
# process of the tool's names that runs under the engine (its child, or a child of such), by
# its pid, its name, its creation time and its command line, and every `_MEI` folder seen.
function Start-ToolWatch {
    param([Parameter(Mandatory)][string]$StopFile, [Parameter(Mandatory)][string]$OutFile, [Parameter(Mandatory)][int]$EnginePid, [Parameter(Mandatory)][string]$TemporaryFolder)
    return Start-Job -ArgumentList $StopFile, $OutFile, $EnginePid, $TemporaryFolder -ScriptBlock {
        param($StopFile, $OutFile, $EnginePid, $TemporaryFolder)
        $filter = "Name='yt-dlp.exe' OR Name='node.exe' OR Name='deno.exe' OR Name='qjs.exe' OR Name='ffmpeg.exe' OR Name='ffprobe.exe'"
        $seen = @{}
        $unpacked = @{}
        $readings = 0
        while (-not (Test-Path -LiteralPath $StopFile)) {
            $processes = @(Get-CimInstance -ClassName Win32_Process -Filter $filter -ErrorAction SilentlyContinue)
            foreach ($pass in 1..3) {
                foreach ($process in $processes) {
                    $id = [int]$process.ProcessId
                    if ($seen.ContainsKey($id)) { continue }
                    $parent = [int]$process.ParentProcessId
                    if ($parent -eq $EnginePid -or $seen.ContainsKey($parent)) {
                        $seen[$id] = [pscustomobject]@{
                            pid          = $id
                            name         = $process.Name
                            parent       = $parent
                            created      = $process.CreationDate.ToUniversalTime().ToString("HH:mm:ss.fff")
                            command_line = "$($process.CommandLine)"
                        }
                    }
                }
            }
            if (Test-Path -LiteralPath $TemporaryFolder) {
                foreach ($folder in @(Get-ChildItem -LiteralPath $TemporaryFolder -Directory -Filter "_MEI*" -ErrorAction SilentlyContinue)) {
                    if (-not $unpacked.ContainsKey($folder.Name)) {
                        $unpacked[$folder.Name] = (Get-Date).ToUniversalTime().ToString("HH:mm:ss.fff")
                    }
                }
            }
            $readings += 1
            Start-Sleep -Milliseconds 50
        }
        $result = [ordered]@{
            readings  = $readings
            processes = @($seen.Values | Sort-Object created)
            unpacked  = @($unpacked.GetEnumerator() | Sort-Object Value | ForEach-Object { [pscustomobject]@{ name = $_.Key; first_seen = $_.Value } })
        }
        [IO.File]::WriteAllText($OutFile, ($result | ConvertTo-Json -Depth 6), (New-Object System.Text.UTF8Encoding($false)))
    }
}

$summary = [ordered]@{
    label        = $Label
    started_at   = (Get-Date).ToUniversalTime().ToString("yyyy-MM-ddTHH:mm:ssZ")
    engine       = (Hide-Places $engine)
    node_version = (& $Node --version 2>&1 | Out-String).Trim()
    calls        = $Calls
}
$fetchedBefore = @(Get-ChildItem -LiteralPath (Join-Path $tools "yt_dlp") -Recurse -Filter "yt-dlp.exe" -ErrorAction SilentlyContinue)
$summary.tool_fetched_by_a_run_before = ($fetchedBefore.Count -gt 0)
$summary.unpacked_folders_at_the_start = @(Get-UnpackedFolders)

$stopFile = Join-Path $Folder "watch.stop"
$watchFile = Join-Path $Folder "watch-$Label.json"
Remove-Item -LiteralPath $stopFile, $watchFile -Force -ErrorAction SilentlyContinue
$service = Start-EngineService -Path $engine -DataDir $data
$watcher = $null
try {
    $hello = Send-ServiceHello -Service $service
    $summary.engine_version = "$($hello.result.engine_version)"
    $summary.unpacked_folders_after_the_engine_started = @(Get-UnpackedFolders)
    if (-not $NoWatch) {
        $watcher = Start-ToolWatch -StopFile $stopFile -OutFile $watchFile -EnginePid $service.Process.Id -TemporaryFolder $toolsTmp
    }
    $summary.watched = (-not $NoWatch)
    Start-Sleep -Milliseconds 500

    # The first list of the run: the tools as the engine finds them before anything is fetched,
    # or with the copy of the run before.
    $watch = [Diagnostics.Stopwatch]::StartNew()
    $first = Get-ServiceResult -Service $service -Method "tools.list"
    $summary.first_list_ms = [int]$watch.ElapsedMilliseconds
    $summary.first_list = @($first.tools | ForEach-Object { [ordered]@{ tool = "$($_.tool)"; found = [bool]$_.found; source = "$(Get-JsonField $_ 'source')"; version = "$(Get-JsonField $_ 'version')" } })

    if ($fetchedBefore.Count -eq 0) {
        Write-Host "fetching the pinned yt-dlp through tools.install"
        $watch = [Diagnostics.Stopwatch]::StartNew()
        $installed = Invoke-ServiceRequest -Service $service -Method "tools.install" -Params @{ tool = "yt_dlp" } -TimeoutSeconds 600
        $summary.install_ms = [int]$watch.ElapsedMilliseconds
        if (-not $installed.ok) {
            throw "tools.install refused: $($installed.error.code): $($installed.error.message)"
        }
    }
    $ytDlp = $null
    $null = Get-ServiceResult -Service $service -Method "tools.use_own" -Params @{ tool = "js_runtime"; path = $Node }
    $null = Get-ServiceResult -Service $service -Method "settings.set" -Params @{ media = @{ acknowledged = $true; js_runtime = "node" } }
    # What the settings' change said: `tools.changed` lists the tools once more (one more
    # look at the copies).
    Start-Sleep -Milliseconds 1500
    $summary.events_before_the_calls = @($service.Events | ForEach-Object { "$(Get-JsonField $_ 'event')" })
    $service.Events.Clear()

    # What the script's own reading and parsing costs: `engine.info`, which the engine
    # answers from memory, asked as many times and timed the same way.
    $plain = @()
    for ($i = 1; $i -le $Calls; $i++) {
        $watch = [Diagnostics.Stopwatch]::StartNew()
        $null = Get-ServiceResult -Service $service -Method "engine.info"
        $plain += [Math]::Round($watch.Elapsed.TotalMilliseconds, 1)
    }
    $summary.engine_info_ms = $plain
    $sortedPlain = @($plain | ForEach-Object { [double]$_ } | Sort-Object)
    $summary.engine_info_ms_median = $sortedPlain[[int][Math]::Floor($sortedPlain.Count / 2)]

    $made = @()
    for ($i = 1; $i -le $Calls; $i++) {
        $before = @(Get-UnpackedFolders)
        $watch = [Diagnostics.Stopwatch]::StartNew()
        $listed = Get-ServiceResult -Service $service -Method "tools.list"
        $ms = [Math]::Round($watch.Elapsed.TotalMilliseconds, 1)
        $ytDlp = $listed.tools | Where-Object { $_.tool -eq "yt_dlp" } | Select-Object -First 1
        $runtime = $listed.tools | Where-Object { $_.tool -eq "js_runtime" } | Select-Object -First 1
        $made += [ordered]@{
            call                    = $i
            ms                      = $ms
            yt_dlp                  = "$(Get-JsonField $ytDlp 'source') $(Get-JsonField $ytDlp 'version')"
            js_runtime              = "$(Get-JsonField $runtime 'source') $(Get-JsonField $runtime 'runtime') $(Get-JsonField $runtime 'version')"
            folder_bytes            = [long]$listed.folder_bytes
            unpacked_before         = $before
            unpacked_after          = @(Get-UnpackedFolders)
        }
        Write-Host ("tools.list {0}: {1} ms; yt-dlp {2}; runtime {3}" -f $i, $ms, $made[-1].yt_dlp, $made[-1].js_runtime)
        Start-Sleep -Milliseconds 250
    }
    $summary.calls_made = $made
    $summary.list_ms = @($made | ForEach-Object { $_.ms })
    $summary.list_ms_first = $made[0].ms
    $rest = @($made | Select-Object -Skip 1 | ForEach-Object { [double]$_.ms } | Sort-Object)
    if ($rest.Count -gt 0) {
        $summary.list_ms_after_the_first_median = $rest[[int][Math]::Floor($rest.Count / 2)]
        $summary.list_ms_after_the_first_most = $rest[-1]
    }
    $summary.yt_dlp_in_use = [ordered]@{ version = "$(Get-JsonField $ytDlp 'version')"; source = "$(Get-JsonField $ytDlp 'source')"; path = (Hide-Places "$(Get-JsonField $ytDlp 'path')") }
    $summary.events_during_the_calls = @($service.Events | ForEach-Object { "$(Get-JsonField $_ 'event')" })

    # `tools.install` of the copy in place: nothing is fetched, the program is asked once to
    # be verified, and the listing the engine makes after it is the question of section 4.2
    # (a second start before the mend, none after); then one more `tools.list`.
    Start-Sleep -Milliseconds 500
    $summary.unpacked_folders_before_the_repeat_install = @(Get-UnpackedFolders)
    $processesBefore = @(Get-CimInstance -ClassName Win32_Process -Filter "Name='yt-dlp.exe'" -ErrorAction SilentlyContinue).Count
    $watch = [Diagnostics.Stopwatch]::StartNew()
    $null = Get-ServiceResult -Service $service -Method "tools.install" -Params @{ tool = "yt_dlp" }
    $summary.repeat_install_ms = [int]$watch.ElapsedMilliseconds
    $summary.repeat_install_started_at = (Get-Date).ToUniversalTime().AddMilliseconds(-$watch.ElapsedMilliseconds).ToString("HH:mm:ss.fff")
    $watch = [Diagnostics.Stopwatch]::StartNew()
    $null = Get-ServiceResult -Service $service -Method "tools.list"
    $summary.list_after_the_repeat_install_ms = [Math]::Round($watch.Elapsed.TotalMilliseconds, 1)
    Start-Sleep -Milliseconds 500
} finally {
    Set-Content -LiteralPath $stopFile -Value "stop"
    if ($null -ne $watcher) {
        $null = Wait-Job -Job $watcher -Timeout 30
        Receive-Job -Job $watcher -ErrorAction SilentlyContinue | Out-Null
        Remove-Job -Job $watcher -Force -ErrorAction SilentlyContinue
    }
    $ended = Stop-EngineService -Service $service
    $summary.engine_exit_code = $ended.ExitCode
    $summary.engine_log_lines_of_the_tools = @(("$($ended.Errors)" -split "`n") | Where-Object { $_ -match "tool|yt-dlp|runtime" } | ForEach-Object { Hide-Places $_.Trim() })
}

if (Test-Path -LiteralPath $watchFile) {
    $watched = Get-Content -LiteralPath $watchFile -Raw | ConvertFrom-Json
    $summary.watch_readings = [int]$watched.readings
    $summary.tool_processes = @($watched.processes | ForEach-Object { [ordered]@{ pid = $_.pid; name = $_.name; parent = $_.parent; created = $_.created; command_line = (Hide-Places $_.command_line) } })
    $summary.tool_starts_under_the_engine = @($watched.processes | Where-Object { $_.parent -eq $service.Process.Id }).Count
    # The starts of yt-dlp's bootloader (its child is the program it unpacked, under it):
    # before the ten calls (the first list, or the install), during them, and from the
    # repeat install on.
    $bootloaders = @($watched.processes | Where-Object { $_.name -eq "yt-dlp.exe" -and $_.parent -eq $service.Process.Id })
    $summary.yt_dlp_starts = @($bootloaders | ForEach-Object { $_.created })
    if ($summary.Contains("repeat_install_started_at")) {
        $since = $summary.repeat_install_started_at
        $summary.yt_dlp_starts_from_the_repeat_install = @($bootloaders | Where-Object { $_.created -ge $since }).Count
    }
    $summary.unpacked_folders_seen = @($watched.unpacked | ForEach-Object { [ordered]@{ name = $_.name; first_seen = $_.first_seen } })
} else {
    $summary.watch_readings = 0
    $summary.tool_processes = @()
    $summary.tool_starts_under_the_engine = -1
    $summary.unpacked_folders_seen = @()
}
$summary.unpacked_folders_left_at_the_end = @(Get-UnpackedFolders)
$summary.ended_at = (Get-Date).ToUniversalTime().ToString("yyyy-MM-ddTHH:mm:ssZ")
[IO.File]::WriteAllText($resultsFile, (Hide-Places ($summary | ConvertTo-Json -Depth 8)), (New-Object System.Text.UTF8Encoding($false)))
Write-Host "results: $resultsFile"
Write-Host ("tool starts under the engine: {0}; unpacked folders seen: {1}; left at the end: {2}" -f $summary.tool_starts_under_the_engine, @($summary.unpacked_folders_seen).Count, @($summary.unpacked_folders_left_at_the_end).Count)
