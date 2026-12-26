<#
.SYNOPSIS
    The live run of Phase 9 (Decision F; docs/phase-9-plan.md, sections 4.13, 8 and 10): the
    jobs of FFmpeg through the release engine with the official yt-dlp and the pinned FFmpeg
    build, both fetched by the engine's own `tools.install`, and this machine's Node as the
    JavaScript runtime.

.DESCRIPTION
    Runs `packetloom-engine serve` on a data folder below `target\tmp`, speaks to it as any client
    does (one request a line on its standard input), and:

      1. lists the tools, has the engine fetch the pinned yt-dlp and the pinned FFmpeg zip
         (BtbN's `win64-lgpl-shared` build, verified against the digest of the pin, of which
         `ffmpeg.exe`, `ffprobe.exe`, the seven shared libraries and `LICENSE.txt` are kept),
         names this machine's Node as the runtime (`tools.use_own`), acknowledges the Media
         page's words and sets `media.js_runtime` to `node`; the fetched copy's `-version` and
         `-encoders` are written beside the results, apart from any copy on the `PATH`, which
         is reported and never used;
      2. the pair: the address of `-PairAddress` is probed, its pair of streams queued (`media.enqueue`
         with the pair's id), and, while the first stream is the tool's (yt-dlp with Node under it),
         the engine is ended by force (the audit's note N2: the job object with kill-on-close ends
         the tool's whole tree with the engine); how long the tool's processes live on is written
         down; the engine is started again on the same folder, the pair is taken up and merged by
         the real FFmpeg, and the merged file is read by the real FFprobe by hand;
      3. the operations on the file of `-FileAddress`: `media.operations` (what the copy offers, the
         H.264 encoder that passed the probe), then `media.convert` for a remux, the extraction of
         the sound, a conversion of the sound (`mp3` and `opus`), a conversion of the picture to
         H.264 with the encoder that passed, and a split by chapter where chapters are on record;
         each output is read by FFprobe by hand (its streams, its duration);
      4. the thumbnail from a file: the file of the format is fetched once more as a plain
         download (`downloads.add`, so that its record names no picture), and `media.thumbnail`
         has the service take one from the file;
      5. with `-Only split`, after a run of the rest: the engine is started again on the same folder
         and the split alone is made, for a run whose chapters were put on record in between.

    Every connection the engine and the tools under it make is read from the system's table
    while the run lasts (every process of FFmpeg and FFprobe among them, of which none is
    expected), each address named afterwards and held against the hosts the owner and the
    sources named; the user's profile folders are compared before and after. The media files
    are removed at the end unless `-KeepFiles`, and nothing of them goes into the repository.
    Nothing is installed on the machine: the tools live in the run's data folder.

.EXAMPLE
    powershell -ExecutionPolicy Bypass -File scripts\engine-live-jobs.ps1 -SkipBuild -PairAddress "https://www.example.com/watch?v=..." -FileAddress "https://archive.org/details/..."
#>
[CmdletBinding()]
param(
    # The address of an item whose source serves a pair of streams (picture and sound apart).
    [string]$PairAddress,
    # The address of an item with one file, on which the operations are run.
    [string]$FileAddress,
    # The format of the file address to queue, where this script is not to choose.
    [string]$FileFormat = "",
    # The run's folder. Below target\tmp without this.
    [string]$Folder,
    # This machine's Node, the runtime of Decision K.
    [string]$Node,
    # What to run: `all`, or `split` alone on a folder of a run before.
    [ValidateSet("all", "split")][string]$Only = "all",
    # Which download the split is of, for `-Only split` (the number on record).
    [long]$SplitDownload = 0,
    # The media files stay in the run's folder at the end.
    [switch]$KeepFiles,
    [switch]$SkipBuild
)

. (Join-Path $PSScriptRoot "engine-common.ps1")
[System.Threading.Thread]::CurrentThread.CurrentCulture = [System.Globalization.CultureInfo]::InvariantCulture

$root = Get-RepositoryRoot
if (-not $Folder) {
    $Folder = Join-Path $root "target\tmp\live-jobs"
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
if ($Only -eq "all" -and (-not $PairAddress -or -not $FileAddress)) {
    throw "name -PairAddress and -FileAddress"
}

$data = Join-Path $Folder "data"
$downloads = Join-Path $Folder "downloads"
$results = Join-Path $Folder "results"
foreach ($place in @($data, $downloads, $results)) {
    $null = New-Item -ItemType Directory -Force -Path $place
}
$tools = Join-Path $data "tools"
$summaryFile = Join-Path $results "summary.json"
# Every tool process seen beside the run's own (a PATH ffmpeg.exe at work for another program),
# by Get-ToolProcesses, keyed by its pid and its name.
$script:toolProcessesOutsideTheRun = @{}
$summary = [ordered]@{
    started_at = (Get-Date).ToUniversalTime().ToString("yyyy-MM-ddTHH:mm:ssZ")
    engine = $engine
    node = $Node
    node_version = (& $Node --version 2>&1 | Out-String).Trim()
    only = $Only
}
# The title of the pair's item, once probed, for the scrub at the end.
$pairTitle = ""
if ($Only -eq "split" -and (Test-Path -LiteralPath $summaryFile)) {
    $before = Get-Content -LiteralPath $summaryFile -Raw | ConvertFrom-Json
    $summary.run_before = $before
}

function Write-Json {
    param([Parameter(Mandatory)][string]$Path, [Parameter(Mandatory)]$Value)
    [IO.File]::WriteAllText($Path, ($Value | ConvertTo-Json -Depth 14), (New-Object System.Text.UTF8Encoding($false)))
}

# A text as ConvertTo-Json writes it inside a string: its escapes, without the quotes.
function ConvertTo-JsonText {
    param([Parameter(Mandatory)][AllowEmptyString()][string]$Text)
    $encoded = ($Text | ConvertTo-Json)
    return $encoded.Substring(1, $encoded.Length - 2)
}

# The summary's JSON with the texts that are this machine's, the owner's or a CDN node's
# replaced by placeholders (the audit of 9D, N2). Each text is replaced in the form the JSON
# carries it: a path's backslashes are doubled there.
# The address of a CDN node among the connections, unnamed: the node's name is replaced in the
# text below, and its address here, in the objects, since the text does not say which address
# is the node's.
function Hide-NodeAddresses {
    param($Connections)
    foreach ($connection in @($Connections)) {
        if ($null -eq $connection) { continue }
        $judged = if ($connection -is [System.Collections.IDictionary]) { "$($connection['judged'])" } else { "$(Get-Field $connection 'judged')" }
        if ($judged -match 'rr\d+---sn-[a-z0-9-]+\.googlevideo\.com') {
            if ($connection -is [System.Collections.IDictionary]) { $connection['remote'] = "<the node's address>" }
            else { $connection.remote = "<the node's address>" }
        }
    }
}

# An entry of a hashtable or a property of an object, or $null where there is none.
function Get-Entry {
    param($Object, [string]$Name)
    if ($null -eq $Object) { return $null }
    if ($Object -is [System.Collections.IDictionary]) {
        if ($Object.Contains($Name)) { return $Object[$Name] }
        return $null
    }
    return Get-Field $Object $Name
}

function Get-ScrubbedSummary {
    param([Parameter(Mandatory)]$Summary, [AllowEmptyString()][string]$PairTitle = "")
    Hide-NodeAddresses -Connections (Get-Entry $Summary "connections")
    $before = Get-Entry $Summary "run_before"
    if ($null -ne $before) { Hide-NodeAddresses -Connections (Get-Entry $before "connections") }
    $json = $Summary | ConvertTo-Json -Depth 14
    $replacements = New-Object System.Collections.Generic.List[object]
    foreach ($pair in @(
            @($Folder, "<run>"),
            @($root, "<repo>"),
            @($Node, "<this machine's Node>"),
            @($env:USERPROFILE, "<USERPROFILE>")
        )) {
        if ($pair[0]) { $replacements.Add($pair) }
    }
    if ($PairAddress) {
        $replacements.Add(@($PairAddress, "<the owner's clip, anonymised>"))
        $id = ([regex]::Match($PairAddress, '[?&]v=([^&]+)')).Groups[1].Value
        if ($id) { $replacements.Add(@($id, "<the clip's id>")) }
    }
    if ($PairTitle) { $replacements.Add(@($PairTitle, "<the clip's title>")) }
    # The longest texts first, so that a folder below the run's folder is not left half replaced.
    foreach ($pair in ($replacements | Sort-Object { -$_[0].Length })) {
        foreach ($form in @($pair[0], (ConvertTo-JsonText -Text $pair[0]))) {
            if ($form) { $json = $json.Replace($form, $pair[1]) }
        }
    }
    # A node of a video CDN, which says where this machine is served from, and the names the
    # reverse lookup gave for it.
    $json = [regex]::Replace($json, 'rr\d+---sn-[a-z0-9-]+\.googlevideo\.com', "<a googlevideo.com node>")
    $json = [regex]::Replace($json, '[a-z0-9-]+\.1e100\.net', "<a 1e100.net name>")
    return $json
}

function Get-BytesUnder {
    param([Parameter(Mandatory)][string]$Path)
    $bytes = 0L
    foreach ($file in @(Get-ChildItem -LiteralPath $Path -Recurse -File -ErrorAction SilentlyContinue)) {
        $bytes += [long]$file.Length
    }
    return $bytes
}

# A field an object may leave out.
function Get-Field {
    param($Object, [string]$Name)
    if ($null -ne $Object -and $null -ne $Object.PSObject.Properties[$Name]) { return $Object.$Name }
    return $null
}

# The download asked after every half second until it ends one way or another.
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

# A job asked after until it ends one way or another: the job as the list says it.
function Wait-JobEnd {
    param([Parameter(Mandatory)]$Service, [Parameter(Mandatory)][long]$Id, [int]$TimeoutSeconds = 1800)
    $watch = [Diagnostics.Stopwatch]::StartNew()
    $seen = @{}
    while ($true) {
        $listed = Get-ServiceResult -Service $Service -Method "media.jobs.list"
        $job = $listed.jobs | Where-Object { [long]$_.id -eq $Id } | Select-Object -First 1
        if ($null -ne $job) {
            $seen["$($job.state)"] = $true
            if (@("completed", "failed", "cancelled") -contains "$($job.state)") {
                return [pscustomobject]@{ job = $job; states = @($seen.Keys); seconds = [Math]::Round($watch.Elapsed.TotalSeconds, 2) }
            }
        }
        if ($watch.Elapsed.TotalSeconds -gt $TimeoutSeconds) {
            return [pscustomobject]@{ job = $job; states = @($seen.Keys); seconds = [Math]::Round($watch.Elapsed.TotalSeconds, 2) }
        }
        Start-Sleep -Milliseconds 250
    }
}

# The tool's processes: yt-dlp (the PyInstaller bootloader and the program it unpacked), the
# runtime under it, and FFmpeg and FFprobe. Each with the path of its program (the audit of
# 9D, N3) and with `of_the_run`: a copy the engine fetched lies below the tools folder of the
# run, or runs under one that does; a copy of the PATH or of the user's own does not, and is
# recorded and flagged rather than hidden (the audit of 10A, M-a), every one that was seen
# listed in the summary as `tool_processes_outside_the_run`, expected empty. With -OfTheRun,
# only the run's own are returned: those the kill of N2 waits for and ends.
function Get-ToolProcesses {
    param([switch]$OfTheRun)
    $filter = "Name='yt-dlp.exe' OR Name='node.exe' OR Name='deno.exe' OR Name='qjs.exe' OR Name='ffmpeg.exe' OR Name='ffprobe.exe'"
    $all = @(Get-CimInstance -ClassName Win32_Process -Filter $filter -ErrorAction SilentlyContinue)
    $toolNames = @("yt-dlp.exe", "ffmpeg.exe", "ffprobe.exe")
    $ids = @{}
    foreach ($tool in @($all | Where-Object { $_.Name -in $toolNames })) {
        # (Named apart from the switch: a variable's name is read without regard to case.)
        $belowTheRun = "$($tool.ExecutablePath)".StartsWith($tools, [StringComparison]::OrdinalIgnoreCase)
        $ids[[int]$tool.ProcessId] = [pscustomobject]@{ name = $tool.Name; path = "$($tool.ExecutablePath)"; of_the_run = $belowTheRun }
    }
    # A runtime is a tool's process where a tool started it, and is of the run where that tool
    # is; a runtime of anything else (an editor, a package manager) is no tool's.
    foreach ($other in @($all | Where-Object { $_.Name -notin $toolNames })) {
        $parent = [int]$other.ParentProcessId
        if ($ids.ContainsKey($parent)) {
            $ids[[int]$other.ProcessId] = [pscustomobject]@{ name = $other.Name; path = "$($other.ExecutablePath)"; of_the_run = $ids[$parent].of_the_run }
        }
    }
    $seen = @($ids.GetEnumerator() | ForEach-Object { [pscustomobject]@{ pid = $_.Key; name = $_.Value.name; path = $_.Value.path; of_the_run = $_.Value.of_the_run } })
    foreach ($outside in @($seen | Where-Object { -not $_.of_the_run })) {
        $script:toolProcessesOutsideTheRun["$($outside.pid)|$($outside.name)"] = [ordered]@{ pid = $outside.pid; name = $outside.name; path = $outside.path }
    }
    if ($OfTheRun) { return @($seen | Where-Object { $_.of_the_run }) }
    return $seen
}

# Every connection the engine and the tools under it make, read from the system's table of
# connections five times a second in a job of its own (docs/phase-9-plan.md, section 8: none
# of FFmpeg's and FFprobe's is expected at all).
function Start-ConnectionWatch {
    param([Parameter(Mandatory)][string]$StopFile, [Parameter(Mandatory)][string]$OutFile, [Parameter(Mandatory)][int]$OwnerPid)
    return Start-Job -ArgumentList $StopFile, $OutFile, $OwnerPid -ScriptBlock {
        param($StopFile, $OutFile, $OwnerPid)
        $filter = "Name='packetloom-engine.exe' OR Name='yt-dlp.exe' OR Name='node.exe' OR Name='deno.exe' OR Name='qjs.exe' OR Name='ffmpeg.exe' OR Name='ffprobe.exe'"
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
                    $ofTheScript = $parent -eq $OwnerPid -and $process.Name -eq "packetloom-engine.exe"
                    if ($ofTheScript -or $watched.ContainsKey($parent)) {
                        $watched[$id] = [pscustomobject]@{ pid = $id; name = $process.Name; parent = $parent; path = "$($process.ExecutablePath)" }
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

# The fetched FFmpeg and FFprobe, as `tools.list` names them: their paths, and the folder of the
# shared libraries.
function Get-FfmpegInUse {
    param([Parameter(Mandatory)]$Service)
    $listed = Get-ServiceResult -Service $Service -Method "tools.list"
    $ffmpeg = $listed.tools | Where-Object { $_.tool -eq "ffmpeg" } | Select-Object -First 1
    $ffprobe = $listed.tools | Where-Object { $_.tool -eq "ffprobe" } | Select-Object -First 1
    return [pscustomobject]@{ listed = $listed; ffmpeg = $ffmpeg; ffprobe = $ffprobe }
}

# A program of the fetched build started by hand as the wrapper starts it (a fresh environment,
# the folder of the program on the PATH for its shared libraries), its output as text.
function Invoke-ByHand {
    param([Parameter(Mandatory)][string]$Program, [Parameter(Mandatory)][string[]]$Arguments)
    $start = New-Object System.Diagnostics.ProcessStartInfo
    $start.FileName = $Program
    $start.Arguments = (@($Arguments | ForEach-Object { ConvertTo-QuotedArgument $_ })) -join " "
    $start.WorkingDirectory = Split-Path -Parent $Program
    $start.UseShellExecute = $false
    $start.CreateNoWindow = $true
    $start.RedirectStandardOutput = $true
    $start.RedirectStandardError = $true
    $start.StandardOutputEncoding = [System.Text.Encoding]::UTF8
    $start.StandardErrorEncoding = [System.Text.Encoding]::UTF8
    $start.EnvironmentVariables.Clear()
    $start.EnvironmentVariables["SYSTEMROOT"] = $env:SystemRoot
    $start.EnvironmentVariables["SystemDrive"] = $env:SystemDrive
    $start.EnvironmentVariables["PATH"] = (Split-Path -Parent $Program)
    $start.EnvironmentVariables["TEMP"] = (Join-Path $tools "tmp")
    $start.EnvironmentVariables["TMP"] = (Join-Path $tools "tmp")
    $process = [System.Diagnostics.Process]::Start($start)
    $output = $process.StandardOutput.ReadToEndAsync()
    $errors = $process.StandardError.ReadToEndAsync()
    $process.WaitForExit()
    return [pscustomobject]@{ code = $process.ExitCode; out = $output.Result; err = $errors.Result }
}

# The raw JSON the fetched yt-dlp prints for an address, run by hand as the wrapper runs it (the
# fixed flags, the probe's selection, this machine's Node), for the hosts the source names and
# the addresses of its formats; nothing of it goes into the repository.
function Save-RawJson {
    param([Parameter(Mandatory)][string]$Address, [Parameter(Mandatory)][string]$Name)
    $program = Get-ChildItem -LiteralPath (Join-Path $tools "yt_dlp") -Recurse -Filter "yt-dlp.exe" -ErrorAction SilentlyContinue | Select-Object -First 1
    if ($null -eq $program) { return $null }
    $toolHome = Join-Path $tools "home"
    foreach ($place in @((Join-Path $tools "tmp"), $toolHome, (Join-Path $toolHome "appdata"), (Join-Path $toolHome "localappdata"))) {
        $null = New-Item -ItemType Directory -Force -Path $place
    }
    $start = New-Object System.Diagnostics.ProcessStartInfo
    $start.FileName = $program.FullName
    $fixed = @("--ignore-config", "--no-plugin-dirs", "--no-remote-components", "--no-cache-dir", "--color", "never", "--encoding", "utf-8", "--no-overwrites", "--socket-timeout", "30", "--retries", "3")
    $arguments = $fixed + @("--dump-single-json", "--no-playlist", "--flat-playlist", "-f", "bestvideo+bestaudio/best", "--no-js-runtimes", "--js-runtimes", "node:$Node", "--", $Address)
    $start.Arguments = (@($arguments | ForEach-Object { ConvertTo-QuotedArgument $_ })) -join " "
    $start.WorkingDirectory = (Join-Path $tools "tmp")
    $start.UseShellExecute = $false
    $start.CreateNoWindow = $true
    $start.RedirectStandardOutput = $true
    $start.RedirectStandardError = $true
    $start.StandardOutputEncoding = [System.Text.Encoding]::UTF8
    $start.StandardErrorEncoding = [System.Text.Encoding]::UTF8
    $start.EnvironmentVariables.Clear()
    $start.EnvironmentVariables["SYSTEMROOT"] = $env:SystemRoot
    $start.EnvironmentVariables["SystemDrive"] = $env:SystemDrive
    $start.EnvironmentVariables["PATH"] = $program.DirectoryName
    $start.EnvironmentVariables["TEMP"] = (Join-Path $tools "tmp")
    $start.EnvironmentVariables["TMP"] = (Join-Path $tools "tmp")
    $start.EnvironmentVariables["USERPROFILE"] = $toolHome
    $start.EnvironmentVariables["APPDATA"] = (Join-Path $toolHome "appdata")
    $start.EnvironmentVariables["LOCALAPPDATA"] = (Join-Path $toolHome "localappdata")
    $process = [System.Diagnostics.Process]::Start($start)
    $output = $process.StandardOutput.ReadToEndAsync()
    $errors = $process.StandardError.ReadToEndAsync()
    $process.WaitForExit()
    [IO.File]::WriteAllText((Join-Path $results "$Name.raw.json"), $output.Result, (New-Object System.Text.UTF8Encoding($false)))
    [IO.File]::WriteAllText((Join-Path $results "$Name.raw.stderr.txt"), $errors.Result, (New-Object System.Text.UTF8Encoding($false)))
    Write-Host "  raw JSON of $Name by hand: exit $($process.ExitCode), $($output.Result.Length) characters"
    if ($process.ExitCode -ne 0) { return $null }
    return ($output.Result | ConvertFrom-Json)
}

# What FFprobe says of a file, by hand: its streams (codec, kind, size) and its duration.
function Read-File {
    param([Parameter(Mandatory)][string]$Ffprobe, [Parameter(Mandatory)][string]$File)
    if (-not (Test-Path -LiteralPath $File)) {
        return [ordered]@{ file = (Split-Path -Leaf $File); missing = $true }
    }
    $read = Invoke-ByHand -Program $Ffprobe -Arguments @("-hide_banner", "-loglevel", "error", "-print_format", "json", "-show_streams", "-show_format", "-show_chapters", $File)
    $record = [ordered]@{ file = (Split-Path -Leaf $File); bytes = (Get-Item -LiteralPath $File).Length; ffprobe_code = $read.code }
    if ($read.code -eq 0) {
        $document = $read.out | ConvertFrom-Json
        $record.format = "$($document.format.format_name)"
        $record.duration_s = [Math]::Round([double](Get-Field $document.format "duration"), 3)
        $record.streams = @($document.streams | ForEach-Object { "$($_.codec_type):$($_.codec_name)" + $(if ($_.codec_type -eq "video") { " $($_.width)x$($_.height)" } else { "" }) })
        $record.chapters = @($document.chapters).Count
    } else {
        $record.ffprobe_said = "$($read.err)".Trim()
    }
    return $record
}

# One operation of `media.convert`: queued, followed to its end, its output read by FFprobe.
function Invoke-Operation {
    param([Parameter(Mandatory)]$Service, [Parameter(Mandatory)][string]$Label, [Parameter(Mandatory)]$Params, [Parameter(Mandatory)][string]$Ffprobe)
    Write-Host "  $Label"
    $record = [ordered]@{ label = $Label; params = $Params }
    $answer = Invoke-ServiceRequest -Service $Service -Method "media.convert" -Params $Params -TimeoutSeconds 60
    if (-not $answer.ok) {
        $record.refused = "$($answer.error.code): $($answer.error.message)"
        Write-Host "    refused: $($record.refused)"
        return $record
    }
    $queued = $answer.result
    $record.job = [long]$queued.id
    $record.kind = "$($queued.kind)"
    $ended = Wait-JobEnd -Service $Service -Id ([long]$queued.id)
    $record.state = "$($ended.job.state)"
    $record.states_seen = @($ended.states | Sort-Object)
    $record.seconds = $ended.seconds
    if ($ended.job.state -eq "completed") {
        $record.output = "$($ended.job.output)"
        $output = Join-Path $downloads $ended.job.output
        if ((Test-Path -LiteralPath $output) -and (Get-Item -LiteralPath $output).PSIsContainer) {
            $record.files = @(Get-ChildItem -LiteralPath $output -File | ForEach-Object { Read-File -Ffprobe $Ffprobe -File $_.FullName })
        } else {
            $record.read = Read-File -Ffprobe $Ffprobe -File $output
        }
        Write-Host "    completed in $($ended.seconds) s: $($ended.job.output)"
    } else {
        $record.error = "$($ended.job.error.code): $($ended.job.error.message)"
        Write-Host "    $($ended.job.state): $($record.error)"
    }
    $record.part_files_left = @(Get-ChildItem -LiteralPath $downloads -File -Filter "*.part" -ErrorAction SilentlyContinue).Count
    return $record
}

$profileBefore = Get-ProfileSnapshot
$stopFile = Join-Path $results "watch.stop"
$watchFile = Join-Path $results "connections-$Only.json"
foreach ($stale in @($stopFile, $watchFile)) { Remove-Item -LiteralPath $stale -Force -ErrorAction SilentlyContinue }
$watcher = Start-ConnectionWatch -StopFile $stopFile -OutFile $watchFile -OwnerPid $PID
Start-Sleep -Milliseconds 1500
$service = Start-EngineService -Path $engine -DataDir $data
$script:service = $service
$named = @{}
try {
    $hello = Send-ServiceHello -Service $service
    $summary.engine_version = "$($hello.result.engine_version)"
    $summary.tools_at_first = Get-ServiceResult -Service $service -Method "tools.list"

    if ($Only -eq "all") {
        Write-Host "fetching the pinned yt-dlp through tools.install"
        $watch = [Diagnostics.Stopwatch]::StartNew()
        $installed = Invoke-ServiceRequest -Service $service -Method "tools.install" -Params @{ tool = "yt_dlp" } -TimeoutSeconds 600
        $summary.yt_dlp_install_ms = [int]$watch.ElapsedMilliseconds
        if (-not $installed.ok) { throw "tools.install yt_dlp refused: $($installed.error.code): $($installed.error.message)" }
        $ytDlp = $installed.result.tools | Where-Object { $_.tool -eq "yt_dlp" } | Select-Object -First 1
        $summary.yt_dlp = $ytDlp
        Write-Host "  yt-dlp $($ytDlp.version) ($($ytDlp.source)) in $($summary.yt_dlp_install_ms) ms"

        Write-Host "fetching the pinned FFmpeg through tools.install"
        $watch.Restart()
        $installed = Invoke-ServiceRequest -Service $service -Method "tools.install" -Params @{ tool = "ffmpeg" } -TimeoutSeconds 900
        $summary.ffmpeg_install_ms = [int]$watch.ElapsedMilliseconds
        if (-not $installed.ok) { throw "tools.install ffmpeg refused: $($installed.error.code): $($installed.error.message)" }
        $summary.tools_after_ffmpeg = $installed.result
        Write-Host "  FFmpeg fetched in $($summary.ffmpeg_install_ms) ms"

        Write-Host "naming this machine's Node as the runtime"
        $null = Get-ServiceResult -Service $service -Method "tools.use_own" -Params @{ tool = "js_runtime"; path = $Node }
        $null = Get-ServiceResult -Service $service -Method "settings.set" -Params @{ media = @{ acknowledged = $true; js_runtime = "node" } }
    }
    $inUse = Get-FfmpegInUse -Service $service
    $summary.tools_in_use = $inUse.listed
    if (-not $inUse.ffmpeg.found -or $inUse.ffmpeg.source -ne "fetched") {
        throw "the FFmpeg in use is not the fetched one: $($inUse.ffmpeg | ConvertTo-Json -Compress)"
    }
    $ffmpegPath = "$($inUse.ffmpeg.path)"
    $ffprobePath = "$($inUse.ffprobe.path)"
    Write-Host "  FFmpeg in use: $($inUse.ffmpeg.source) $($inUse.ffmpeg.version) at $ffmpegPath"
    $summary.ffmpeg_in_use = [ordered]@{ path = $ffmpegPath; version = "$($inUse.ffmpeg.version)"; source = "$($inUse.ffmpeg.source)"; ffprobe = $ffprobePath; folder_files = @(Get-ChildItem -LiteralPath (Split-Path -Parent $ffmpegPath) -File | ForEach-Object { "$($_.Name) ($($_.Length) bytes)" }) }
    $onPath = $summary.tools_at_first.tools | Where-Object { $_.tool -eq "ffmpeg" } | Select-Object -First 1
    $summary.ffmpeg_on_path_reported_not_used = if ($null -ne $onPath -and $onPath.found) { [ordered]@{ source = "$($onPath.source)"; version = "$($onPath.version)" } } else { "none found" }
    if ($Only -eq "all") {
        # The fetched copy's banner and its encoders, by hand, beside the results.
        $version = Invoke-ByHand -Program $ffmpegPath -Arguments @("-version")
        [IO.File]::WriteAllText((Join-Path $results "ffmpeg-version.txt"), $version.out, (New-Object System.Text.UTF8Encoding($false)))
        $summary.ffmpeg_banner = ($version.out -split "`n")[0].Trim()
        $encoders = Invoke-ByHand -Program $ffmpegPath -Arguments @("-hide_banner", "-encoders")
        [IO.File]::WriteAllText((Join-Path $results "ffmpeg-encoders.txt"), $encoders.out, (New-Object System.Text.UTF8Encoding($false)))
        $summary.ffmpeg_h264_encoders_listed = @(($encoders.out -split "`n") | Where-Object { $_ -match '^\s*V\S{5}\s+(\S+)' -and $_ -match 'h264|264' } | ForEach-Object { ($_ -replace '^\s*\S+\s+', '') -replace '\s.*$', '' })
        Write-Host "  banner: $($summary.ffmpeg_banner)"
    }

    if ($Only -eq "all") {
        # ---- The pair, with the audit's note N2 ------------------------------------------------
        Write-Host "the pair: $PairAddress"
        $pair = [ordered]@{ address = $PairAddress }
        $named[([Uri]$PairAddress).Host.ToLowerInvariant()] = "named by the owner"
        $watch = [Diagnostics.Stopwatch]::StartNew()
        $answer = Invoke-ServiceRequest -Service $service -Method "media.probe" -Params @{ url = $PairAddress } -TimeoutSeconds 180
        $pair.probe_ms = [int]$watch.ElapsedMilliseconds
        if (-not $answer.ok) { throw "the probe of the pair refused: $($answer.error.code): $($answer.error.message)" }
        Write-Json -Path (Join-Path $results "pair.probe.json") -Value $answer.result
        $item = $answer.result.item
        $pair.title_length = "$($item.title)".Length
        $pairTitle = "$($item.title)"
        $pair.duration = Get-Field $item "duration"
        $pair.chapters = Get-Field $item "chapters"
        $pairs = @($item.formats | Where-Object { $_.shape -eq "pair" })
        $pair.pairs_offered = @($pairs | ForEach-Object { "$($_.id) $(Get-Field $_ 'resolution') $(Get-Field $_ 'size')" })
        if ($pairs.Count -eq 0) { throw "the source offers no pair" }
        $chosen = $pairs | Sort-Object { [long](Get-Field $_ "size") } | Select-Object -First 1
        $pair.format = [ordered]@{ id = "$($chosen.id)"; container = "$(Get-Field $chosen 'container')"; resolution = "$(Get-Field $chosen 'resolution')"; size = (Get-Field $chosen "size"); video_codec = "$(Get-Field $chosen 'video_codec')"; audio_codec = "$(Get-Field $chosen 'audio_codec')" }
        Write-Host "  pair $($chosen.id) ($(Get-Field $chosen 'resolution'), $(Get-Field $chosen 'size') bytes)"
        # The engine names the merged file by the item and the pair's container (the codec
        # rule of a pair: `mp4` where both streams are of codecs it takes, `mkv` otherwise).
        $queued = Get-ServiceResult -Service $service -Method "media.enqueue" -Params @{ url = $PairAddress; folder = $downloads; format = "$($chosen.id)" }
        $pair.file_name = "$($queued.file_name)"
        $pairId = [long]$queued.id
        $pair.id = $pairId
        $pair.delegated = [bool](Get-Field $queued.media "delegated")
        # N2: the engine ended by force while the tool and its runtime are at work. The runtime
        # runs in the first seconds of the transfer, while the tool solves the source's
        # challenge; the kill is made as soon as both are seen, or once bytes are held.
        $untilTheKill = [Diagnostics.Stopwatch]::StartNew()
        $alive = @()
        do {
            Start-Sleep -Milliseconds 50
            $alive = @(Get-ToolProcesses -OfTheRun)
            $row = (Get-ServiceResult -Service $service -Method "downloads.get" -Params @{ id = $pairId }).download
            $both = @($alive | Where-Object { $_.name -eq "yt-dlp.exe" }).Count -gt 0 -and @($alive | Where-Object { $_.name -eq "node.exe" }).Count -gt 0
        } while (-not $both -and [long]$row.downloaded_size -eq 0 -and "$($row.state)" -notin @("completed", "failed") -and $untilTheKill.Elapsed.TotalSeconds -lt 60)
        $pair.n2 = [ordered]@{
            state_at_the_kill = "$($row.state)"
            held_at_the_kill = $row.downloaded_size
            ms_from_the_queue_to_the_kill = [int]$untilTheKill.ElapsedMilliseconds
            tool_processes_at_the_kill = @($alive | ForEach-Object { $_.name })
        }
        $engineProcessId = $service.Process.Id
        Stop-EngineServiceByForce -Service $service
        $watchTools = [Diagnostics.Stopwatch]::StartNew()
        $left = @(Get-ToolProcesses -OfTheRun)
        $readings = @()
        while ($left.Count -gt 0 -and $watchTools.Elapsed.TotalSeconds -lt 30) {
            $readings += "$([int]$watchTools.ElapsedMilliseconds) ms: $(@($left | ForEach-Object { $_.name }) -join ',')"
            Start-Sleep -Milliseconds 20
            $left = @(Get-ToolProcesses -OfTheRun)
        }
        $pair.n2.tool_processes_gone_after_ms = if ($left.Count -eq 0) { [int]$watchTools.ElapsedMilliseconds } else { -1 }
        $pair.n2.tool_processes_left = @($left | ForEach-Object { $_.name })
        $pair.n2.readings_while_they_lived = @($readings | Select-Object -First 20)
        if ($left.Count -gt 0) {
            foreach ($one in $left) { Stop-Process -Id $one.pid -Force -ErrorAction SilentlyContinue }
        }
        $pair.n2.engine_process = $engineProcessId
        Write-Host "  N2: ended by force $($pair.n2.ms_from_the_queue_to_the_kill) ms after the queue with $($pair.n2.tool_processes_at_the_kill -join ', ') alive; the tool's processes gone after $($pair.n2.tool_processes_gone_after_ms) ms (left: $($left.Count))"
        # The next engine on the same folder: the pair is taken up, and merged.
        $service = Start-EngineService -Path $engine -DataDir $data
        $script:service = $service
        $null = Send-ServiceHello -Service $service
        $rowAfter = (Get-ServiceResult -Service $service -Method "downloads.get" -Params @{ id = $pairId }).download
        $pair.state_at_the_next_start = "$($rowAfter.state)"
        $watch.Restart()
        $row = Wait-DownloadEnd -Service $service -Id $pairId -TimeoutSeconds 1800
        $pair.transfer_and_merge_ms = [int]$watch.ElapsedMilliseconds
        $pair.ended = "$($row.state)"
        if ($row.state -ne "completed") {
            $pair.error = "$($row.error)"
            $pair.error_detail = "$((Get-ServiceResult -Service $service -Method "downloads.get" -Params @{ id = $pairId }).error_detail)"
            Write-Host "  not completed: $($row.state) $($pair.error) $($pair.error_detail)"
        } else {
            $pair.downloaded_size = $row.downloaded_size
            $pair.job_on_the_row = $row.media.job
            $jobs = (Get-ServiceResult -Service $service -Method "media.jobs.list").jobs
            $pair.merge_jobs = @($jobs | Where-Object { $_.kind -eq "merge" } | ForEach-Object { [ordered]@{ id = $_.id; state = "$($_.state)"; output = "$(Get-Field $_ 'output')"; error = (Get-Field $_ "error") } })
            $pair.merged = Read-File -Ffprobe $ffprobePath -File (Join-Path $downloads $row.file_name)
            $pair.streams_left = @(Get-ChildItem -LiteralPath $downloads -File | Where-Object { $_.Name -match '\.(video|audio|part)$' } | ForEach-Object { $_.Name })
            Write-Host "  completed: $($row.file_name) $($pair.merged.bytes) bytes, $($pair.merged.streams -join ' + '), $($pair.merged.duration_s) s; streams left: $($pair.streams_left.Count)"
        }
        $summary.pair = $pair

        # ---- The operations on one file ------------------------------------------------------
        Write-Host "the file: $FileAddress"
        $named[([Uri]$FileAddress).Host.ToLowerInvariant()] = "named by the owner"
        $file = [ordered]@{ address = $FileAddress }
        $watch.Restart()
        $answer = Invoke-ServiceRequest -Service $service -Method "media.probe" -Params @{ url = $FileAddress } -TimeoutSeconds 180
        $file.probe_ms = [int]$watch.ElapsedMilliseconds
        if (-not $answer.ok) { throw "the probe of the file refused: $($answer.error.code): $($answer.error.message)" }
        Write-Json -Path (Join-Path $results "file.probe.json") -Value $answer.result
        $item = $answer.result.item
        $file.title = "$($item.title)"
        $file.duration = Get-Field $item "duration"
        $file.chapters = Get-Field $item "chapters"
        $file.has_thumbnail = Get-Field $item "has_thumbnail"
        $files = @($item.formats | Where-Object { $_.shape -eq "file" })
        if ($FileFormat) {
            $chosen = $files | Where-Object { $_.id -eq $FileFormat } | Select-Object -First 1
        } else {
            $sized = @($files | Where-Object { $null -ne (Get-Field $_ "size") } | Sort-Object { [long](Get-Field $_ "size") })
            $chosen = if ($sized.Count -gt 0) { $sized[0] } else { $files[0] }
        }
        if ($null -eq $chosen) { throw "no single file to queue" }
        $file.format = [ordered]@{ id = "$($chosen.id)"; transfer = "$($chosen.transfer)"; container = "$(Get-Field $chosen 'container')"; resolution = "$(Get-Field $chosen 'resolution')"; size = (Get-Field $chosen "size") }
        Write-Host "  format $($chosen.id) ($($chosen.transfer), $(Get-Field $chosen 'container'), $(Get-Field $chosen 'size') bytes)"
        $watch.Restart()
        $queued = Get-ServiceResult -Service $service -Method "media.enqueue" -Params @{ url = $FileAddress; folder = $downloads; format = "$($chosen.id)"; file_name = "film.$(Get-Field $chosen 'container')" }
        $fileId = [long]$queued.id
        $file.id = $fileId
        $row = Wait-DownloadEnd -Service $service -Id $fileId -TimeoutSeconds 1800
        $file.transfer_ms = [int]$watch.ElapsedMilliseconds
        $file.ended = "$($row.state)"
        if ($row.state -ne "completed") { throw "the file did not complete: $($row.state) $($row.error)" }
        $file.file_name = "$($row.file_name)"
        $file.read = Read-File -Ffprobe $ffprobePath -File (Join-Path $downloads $row.file_name)
        Write-Host "  completed: $($row.file_name) $($file.read.bytes) bytes, $($file.read.streams -join ' + '), $($file.read.duration_s) s"
        $watch.Restart()
        $answer = Invoke-ServiceRequest -Service $service -Method "media.operations" -Params @{ download = $fileId } -TimeoutSeconds 120
        $file.operations_ms = [int]$watch.ElapsedMilliseconds
        if (-not $answer.ok) { throw "media.operations refused: $($answer.error.code): $($answer.error.message)" }
        $file.offered = $answer.result
        Write-Host "  offered in $($file.operations_ms) ms: remux $(@($answer.result.remux | ForEach-Object { $_.container }) -join ','); audio $(@($answer.result.audio | ForEach-Object { $_.codec }) -join ','); video $(Get-Field (Get-Field $answer.result 'video') 'encoder'); split $(Get-Field (Get-Field $answer.result 'split') 'chapters')"
        $file.jobs = @()
        $remuxTo = @($answer.result.remux | ForEach-Object { "$($_.container)" }) | Select-Object -First 1
        if ($remuxTo) {
            $file.jobs += Invoke-Operation -Service $service -Label "remux to $remuxTo" -Params @{ download = $fileId; operation = "remux"; container = $remuxTo } -Ffprobe $ffprobePath
        }
        if ($null -ne (Get-Field $answer.result "extract_audio")) {
            $file.jobs += Invoke-Operation -Service $service -Label "extract the sound" -Params @{ download = $fileId; operation = "extract_audio" } -Ffprobe $ffprobePath
        }
        foreach ($codec in @("mp3", "opus")) {
            if (@($answer.result.audio | Where-Object { $_.codec -eq $codec }).Count -gt 0) {
                $file.jobs += Invoke-Operation -Service $service -Label "convert the sound to $codec" -Params @{ download = $fileId; operation = "convert"; audio_codec = $codec; quality = 128 } -Ffprobe $ffprobePath
            }
        }
        if ($null -ne (Get-Field $answer.result "video")) {
            $file.jobs += Invoke-Operation -Service $service -Label "convert the picture to H.264 ($($answer.result.video.encoder))" -Params @{ download = $fileId; operation = "convert"; video_codec = "h264"; quality = 23 } -Ffprobe $ffprobePath
        }
        if ($null -ne (Get-Field $answer.result "split")) {
            $file.jobs += Invoke-Operation -Service $service -Label "split by chapter" -Params @{ download = $fileId; operation = "split_chapters" } -Ffprobe $ffprobePath
        } else {
            $file.split = "not offered: no chapters on record for this file"
        }
        $summary.file = $file

        # ---- The thumbnail from a file ---------------------------------------------------------
        Write-Host "the thumbnail from a file"
        $thumb = [ordered]@{}
        $raw = Save-RawJson -Address $FileAddress -Name "file"
        $rawFormat = if ($null -ne $raw) { @($raw.formats | Where-Object { "$($_.format_id)" -eq "$($chosen.id)" }) | Select-Object -First 1 } else { $null }
        $direct = "$(Get-Field $rawFormat 'url')"
        $thumb.direct_address_host = if ($direct) { ([Uri]$direct).Host } else { "" }
        if ($direct) {
            $named[([Uri]$direct).Host.ToLowerInvariant()] = "named by the source (the file of the format)"
            $watch.Restart()
            # The address is on record already as the media transfer's: added again, as a plain
            # download whose record names no picture.
            $added = Get-ServiceResult -Service $service -Method "downloads.add" -Params @{ url = $direct; options = @{ folder = $downloads; file_name = "plain.$(Get-Field $chosen 'container')"; again = $true } }
            $plainId = [long]$added.id
            $row = Wait-DownloadEnd -Service $service -Id $plainId -TimeoutSeconds 1800
            $thumb.plain_download = [ordered]@{ id = $plainId; state = "$($row.state)"; bytes = $row.downloaded_size; ms = [int]$watch.ElapsedMilliseconds }
            if ($row.state -eq "completed") {
                $first = Invoke-ServiceRequest -Service $service -Method "media.thumbnail" -Params @{ download = $plainId } -TimeoutSeconds 60
                $thumb.first_ask = if ($first.ok) { "answered a picture at once" } else { "$($first.error.code): $($first.error.message)" }
                $listed = (Get-ServiceResult -Service $service -Method "media.jobs.list").jobs
                $job = $listed | Where-Object { $_.kind -eq "thumbnail" -and [long]$_.download -eq $plainId } | Select-Object -First 1
                if ($null -ne $job) {
                    $ended = Wait-JobEnd -Service $service -Id ([long]$job.id) -TimeoutSeconds 120
                    $thumb.job = [ordered]@{ id = $job.id; state = "$($ended.job.state)"; seconds = $ended.seconds; error = (Get-Field $ended.job "error") }
                    $again = Invoke-ServiceRequest -Service $service -Method "media.thumbnail" -Params @{ download = $plainId } -TimeoutSeconds 60
                    if ($again.ok) {
                        $thumb.picture = [ordered]@{ kind = "$($again.result.kind)"; base64_length = "$($again.result.bytes)".Length; begins_as_a_jpeg = "$($again.result.bytes)".StartsWith("/9j/") }
                        [IO.File]::WriteAllBytes((Join-Path $results "thumbnail-from-file.jpg"), [Convert]::FromBase64String("$($again.result.bytes)"))
                    } else {
                        $thumb.second_ask = "$($again.error.code): $($again.error.message)"
                    }
                } else {
                    $thumb.job = "no thumbnail job was queued"
                }
                $rowWithJob = (Get-ServiceResult -Service $service -Method "downloads.get" -Params @{ id = $plainId }).download
                $thumb.job_on_the_row = Get-Field (Get-Field $rowWithJob "media") "job"
            }
        } else {
            $thumb.skipped = "the format names no address of its own"
        }
        $summary.thumbnail = $thumb
        Write-Host "  $($thumb | ConvertTo-Json -Compress -Depth 4)"
    }

    if ($Only -eq "split") {
        # ---- The split alone, on a run before whose chapters were put on record ----------------
        if ($SplitDownload -le 0) { throw "name -SplitDownload" }
        Write-Host "the split of download $SplitDownload"
        $split = [ordered]@{ download = $SplitDownload }
        $detail = Get-ServiceResult -Service $service -Method "downloads.get" -Params @{ id = $SplitDownload }
        $split.chapters_on_record = @(Get-Field $detail "chapters").Count
        $answer = Invoke-ServiceRequest -Service $service -Method "media.operations" -Params @{ download = $SplitDownload } -TimeoutSeconds 120
        if (-not $answer.ok) { throw "media.operations refused: $($answer.error.code): $($answer.error.message)" }
        $split.offered = Get-Field $answer.result "split"
        $split.job = Invoke-Operation -Service $service -Label "split by chapter" -Params @{ download = $SplitDownload; operation = "split_chapters" } -Ffprobe $ffprobePath
        $summary.split = $split
    }

    if ($Only -eq "all") {
        $null = Save-RawJson -Address $PairAddress -Name "pair"
    }
    # The addresses the sources redirected the engine's own transfers to, as the record holds
    # them (`final_url`): hosts the engine reached that no page names.
    $listed = Get-ServiceResult -Service $service -Method "downloads.list" -Params @{ offset = 0; length = 100 }
    foreach ($row in @($listed.rows)) {
        $detail = Get-ServiceResult -Service $service -Method "downloads.get" -Params @{ id = [long]$row.id }
        $final = "$(Get-Field $detail 'final_url')"
        if ($final) {
            $named[([Uri]$final).Host.ToLowerInvariant()] = "the address the source redirected download $($row.id) to (final_url on record)"
        }
    }
    $summary.tools_at_the_end = Get-ServiceResult -Service $service -Method "tools.list"
    $summary.tools_tmp_bytes = Get-BytesUnder -Path (Join-Path $tools "tmp")
    $summary.jobs_at_the_end = @((Get-ServiceResult -Service $service -Method "media.jobs.list").jobs | ForEach-Object { [ordered]@{ id = $_.id; kind = "$($_.kind)"; state = "$($_.state)"; output = "$(Get-Field $_ 'output')" } })
    $ending = Stop-EngineService -Service $service
    $summary.engine_exit = $ending.ExitCode
} catch {
    $summary.failure = "$_"
    Write-Host "FAILED: $_"
    if (-not $script:service.Process.HasExited) {
        Stop-EngineServiceByForce -Service $script:service
    }
}

# The connections that were made, each address named through the system's resolver.
Set-Content -LiteralPath $stopFile -Value "stop"
$null = Wait-Job -Job $watcher -Timeout 60
Receive-Job -Job $watcher -ErrorAction SilentlyContinue | Out-Null
Remove-Job -Job $watcher -Force -ErrorAction SilentlyContinue
$watched = $null
if (Test-Path -LiteralPath $watchFile) {
    $watched = Get-Content -LiteralPath $watchFile -Raw | ConvertFrom-Json
}
$named["github.com"] = "the release host of the pins"
$named["objects.githubusercontent.com"] = "the release host of the pins (the asset)"
$named["release-assets.githubusercontent.com"] = "the release host of the pins (the asset)"
foreach ($raw in @(Get-ChildItem -LiteralPath $results -File | Where-Object { $_.Name -match '\.(probe|raw)\.json$' })) {
    foreach ($match in [regex]::Matches((Get-Content -LiteralPath $raw.FullName -Raw), 'https?://([A-Za-z0-9.-]+)')) {
        $hostName = $match.Groups[1].Value.ToLowerInvariant()
        if (-not $named.ContainsKey($hostName)) { $named[$hostName] = "named by the source in $($raw.Name)" }
    }
}
$resolved = @{}
foreach ($hostName in $named.Keys) {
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
        if ($resolved.ContainsKey($address)) { $judged = "named: $($resolved[$address]) ($($named[$resolved[$address]]))" }
        elseif ($address -match '^(127\.|::1$|0\.0\.0\.0$|fe80:)') { $judged = "this machine" }
        $reached += [ordered]@{ process = $connection.process; remote = $address; port = $connection.port; first_seen = $connection.first_seen; readings = $connection.readings; backwards = $backwards; judged = $judged }
    }
    $summary.watch_readings = $watched.readings
    $summary.watched_processes = @($watched.watched)
}
$summary.connections = @($reached)
$summary.connections_not_named = @($reached | Where-Object { $_.judged -eq "not named" })
$summary.connections_of_ffmpeg_or_ffprobe = @($reached | Where-Object { $_.process -in @("ffmpeg.exe", "ffprobe.exe") })
$summary.ffmpeg_processes_watched = @($summary.watched_processes | Where-Object { $_.name -in @("ffmpeg.exe", "ffprobe.exe") }).Count
Write-Host "connections: $(@($reached).Count), of which not named: $(@($summary.connections_not_named).Count); of FFmpeg or FFprobe: $(@($summary.connections_of_ffmpeg_or_ffprobe).Count) (processes of theirs watched: $($summary.ffmpeg_processes_watched))"
# The tool processes seen beside the run's own, looked for once more now (the audit of 10A,
# M-a): a copy of the PATH or of the user's own at work for another program is listed, never
# hidden; none is expected.
$null = Get-ToolProcesses
$summary.tool_processes_outside_the_run = @($script:toolProcessesOutsideTheRun.Values | Sort-Object { [int]$_.pid } | ForEach-Object { $_ })
Write-Host "tool processes outside the run: $(@($summary.tool_processes_outside_the_run).Count) (expected 0)"

$profileAfter = Get-ProfileSnapshot
$new = @($profileAfter.Keys | Where-Object { -not $profileBefore.ContainsKey($_) } | Sort-Object)
$temp = [IO.Path]::GetFullPath($env:TEMP).TrimEnd('\') + '\'
$summary.profile_new_entries = @($new | Where-Object { -not $_.StartsWith($temp, [StringComparison]::OrdinalIgnoreCase) })
$summary.temp_new_entries = @($new | Where-Object { $_.StartsWith($temp, [StringComparison]::OrdinalIgnoreCase) } | ForEach-Object { $_.Substring($temp.Length) })
$summary.temp_new_entries_of_a_tool = @($summary.temp_new_entries | Where-Object { $_ -match '_MEI|yt-dlp|ytdl|deno|node|npm|ffmpeg|ffprobe' })
Write-Host "new in the profile folders: $(@($summary.profile_new_entries).Count); new in TEMP: $(@($summary.temp_new_entries).Count), of a tool: $(@($summary.temp_new_entries_of_a_tool).Count)"
$summary.downloads_folder_at_the_end = @(Get-ChildItem -LiteralPath $downloads -Recurse -File -ErrorAction SilentlyContinue | ForEach-Object { "$($_.FullName.Substring($downloads.Length + 1)) ($($_.Length) bytes)" })
if (-not $KeepFiles -and $Only -eq "split") {
    Remove-Item -LiteralPath $downloads -Recurse -Force -ErrorAction SilentlyContinue
    $summary.media_files_removed = $true
}
$summary.ended_at = (Get-Date).ToUniversalTime().ToString("yyyy-MM-ddTHH:mm:ssZ")
Write-Json -Path $summaryFile -Value $summary
Write-Host "summary: $summaryFile"
# The summary as the repository takes it (the audit of 9D, N2): the run's folder, the
# repository, the user's folder and this machine's Node as placeholders; the pair's address,
# its id and its title as the owner's anonymised clip; the node of a CDN the tool reached, and
# its address, unnamed. The raw JSON beside the results is not scrubbed: it is for the fixtures,
# by hand.
$scrubbedFile = Join-Path $results "summary.scrubbed.json"
[IO.File]::WriteAllText($scrubbedFile, (Get-ScrubbedSummary -Summary $summary -PairTitle $pairTitle), (New-Object System.Text.UTF8Encoding($false)))
Write-Host "scrubbed for the repository: $scrubbedFile"
if ($summary.Contains("failure")) { exit 1 }
