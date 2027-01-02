<#
.SYNOPSIS
    The App Sandbox of macOS measured: one reading of the bundle of 12B (Phase 12, subphase 12C).

.DESCRIPTION
    What docs/phase-12-plan.md, section 4.4, and docs/roadmap.md, D172, point J, ask for: the
    bundle of 12B (target/release/bundle/macos/Packetloom.app) copied to a folder of the run,
    signed from the inside out with the signature of nobody and the entitlements of one reading
    (scripts/sign-app.sh; apps/desktop/src-tauri/entitlements), which is enough for the kernel to
    enforce the sandbox, then read:

    1. The program started as the product starts, without a folder of the run: where the files
       land (the container, ~/Library/Containers/<identifier>/Data, against the eight places of
       ~/Library the self-tests watch), whether the window is made and the page loads (the log's
       moments, the timing report), whether the engine starts as a child and binds the product's
       door, /tmp/<identifier>.<uid>/main.sock, which the sandbox may refuse, and whether the
       command-line client, outside the sandbox, reaches it.
    2. Where the product's door was refused: the same door through a short name that leads into
       the container (XDG_RUNTIME_DIR, which the endpoint honours on every Unix, set to a link
       under /tmp into the container's own tmp), since the container's own path plus the door's
       name passes the 104 bytes a socket's path may have; the lengths are printed either way.
    3. The self-driven smoke test and the page isolation self-test against the signed copy, with
       the folders of their runs inside the container (DLM_RUN_FOLDERS_ROOT) and the container
       listed as a ninth place that is not judged (DLM_SANDBOX_READING): a download from the
       loopback, and the four dataless preconnects of D167, point 8, under the tripwire as it is.

    Every wait is bounded: a page that never loads or an engine that never answers ends a start
    within the probe's own patience, and the self-driven scripts are given a patience of 1 where
    the first start showed no interface. The readings are facts, printed with `read` and put on
    the summary page of a run; the checks judge the probe alone (the bundle found and signed, the
    user's own places untouched, the container removed at the end), and decide the exit code.
    What the readings mean for the bundle's shape is decided as D173, not here.

    The container of the identifier is removed at the end; a container that was there before is
    left alone and the probe does not run. macOS alone.

.PARAMETER Reading
    with-net: the sandbox with com.apple.security.network.client (reading (i)); no-net: the same
    without it, the diagnostic probe of FB6993802 (reading (ii)).

.PARAMETER Bundle
    The bundle (.app) or the image (.dmg) to read. Empty: target/release/bundle/macos/Packetloom.app,
    or, where that is not there, the newest image under target/release/bundle/dmg.

.PARAMETER Patience
    How many times as long as on a developer's machine every wait may last.

.EXAMPLE
    pwsh -NoProfile -File scripts/sandbox-probe.ps1 -Reading with-net -Patience 8
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidateSet("with-net", "no-net")][string]$Reading,
    [string]$Bundle = "",
    [ValidateRange(1, 60)][double]$Patience = 1
)

. (Join-Path $PSScriptRoot "self-test-common.ps1")
Set-Patience $Patience
$system = Get-SystemName
$root = Get-RepositoryRoot
$title = if ($Reading -eq "with-net") { "reading (i), the sandbox with the network" } else { "reading (ii), the sandbox without the network" }
Write-Host "sandbox probe on ${system}: $title"
if ($system -ne "macos") {
    Write-Host "sandbox probe: this probe reads macOS alone; nothing was done on $system"
    exit 1
}

# The container of a sandboxed program, as the system keeps it; the user's number, which names
# the product's door; the socket path's limit (sun_path holds 104 bytes with its terminating
# zero: 103 characters at most).
$identifier = $script:Identifier
$userHome = [Environment]::GetFolderPath([Environment+SpecialFolder]::UserProfile)
$container = Join-Path $userHome "Library" "Containers" $identifier
$containerData = Join-Path $container "Data"
$containerTmp = Join-Path $containerData "tmp"
$containerLogs = Join-Path $containerData "Library" "Logs" $identifier
$uid = "$(& /usr/bin/id -u)".Trim()
$socketPathLimit = 103
$shortRuntime = "/tmp/packetloom-$uid"
$entitlements = Join-Path $root "apps" "desktop" "src-tauri" "entitlements"
$signScript = Join-Path $root "scripts" "sign-app.sh"
$shell = (Get-Process -Id $PID).Path

$checks = New-CheckList
$readings = New-Object System.Collections.Generic.List[string]

function Read-Line {
    param([Parameter(Mandatory)][AllowEmptyString()][string]$Text)
    $line = "read  " + (Hide-UserFolder $Text)
    Write-Host $line
    $script:readings.Add($line)
}

function Read-Lines {
    param([Parameter(Mandatory)][string]$Heading, [string[]]$Lines, [int]$AtMost = 40)
    Read-Line $Heading
    $shown = @($Lines | Select-Object -First $AtMost)
    foreach ($line in $shown) {
        $text = "        " + (Hide-UserFolder "$line")
        Write-Host $text
        $script:readings.Add($text)
    }
    if ($Lines.Count -gt $AtMost) {
        $more = "        ... and $($Lines.Count - $AtMost) more"
        Write-Host $more
        $script:readings.Add($more)
    }
}

# Runs a program with its two streams kept in files of the run, waits for it within the limit, and
# ends it by force past it. What it wrote is read whole, since PowerShell copies a program's streams
# from a thread of its own on macOS (Invoke-Cli, in self-test-common.ps1).
function Invoke-Bounded {
    param(
        [Parameter(Mandatory)][string]$Path,
        [string[]]$Arguments = @(),
        [hashtable]$Environment = @{},
        [Parameter(Mandatory)][int]$TimeoutMilliseconds,
        [Parameter(Mandatory)][string]$Label
    )
    $folders = Get-RunFolders
    $stamp = [DateTime]::UtcNow.ToString("HHmmssfff")
    $outFile = Join-Path $folders "$Label-$stamp.out"
    $errFile = Join-Path $folders "$Label-$stamp.err"
    $process = Start-Native -Path $Path -Arguments $Arguments -StandardOutput $outFile -StandardError $errFile -Environment $Environment
    $null = $process.WaitForExit($TimeoutMilliseconds)
    $endedByForce = $false
    if (-not $process.HasExited) {
        Stop-Process -Id $process.Id -Force -ErrorAction SilentlyContinue
        $null = $process.WaitForExit(5000)
        $endedByForce = $true
    }
    if ($process.HasExited) {
        $process.WaitForExit()
    }
    $out = @(Get-Content -LiteralPath $outFile -Encoding UTF8 -ErrorAction SilentlyContinue)
    $err = @(Get-Content -LiteralPath $errFile -Encoding UTF8 -ErrorAction SilentlyContinue)
    return [pscustomobject]@{
        ExitCode     = $(if ($endedByForce) { -1 } else { $process.ExitCode })
        EndedByForce = $endedByForce
        Lines        = $out
        Errors       = $err
        Said         = ((@($out) + @($err)) -join " ").Trim()
    }
}

# The text of a file, or nothing: what the sandboxed program wrote into its container may be
# refused to this script by the system (the data of another program, on macOS 14 and later).
function Get-TextOf {
    param([Parameter(Mandatory)][string]$Path)
    try {
        if (Test-Path -LiteralPath $Path -PathType Leaf) {
            return (Get-Content -LiteralPath $Path -Raw -Encoding UTF8 -ErrorAction Stop)
        }
    } catch {
        return "(refused: $($_.Exception.Message))"
    }
    return ""
}

# What a log holds beyond `From` characters: the two starts of a reading write to the same logs
# of the container, one after the other, and each start reads its own lines alone.
function Get-NewTextOf {
    param([Parameter(Mandatory)][string]$Path, [Parameter(Mandatory)][int]$From)
    $all = Get-TextOf -Path $Path
    if (-not $all -or $all.StartsWith("(refused")) { return $all }
    if ($all.Length -le $From) { return "" }
    return $all.Substring($From)
}

function Get-LengthOf {
    param([Parameter(Mandatory)][string]$Path)
    $all = Get-TextOf -Path $Path
    if (-not $all -or $all.StartsWith("(refused")) { return 0 }
    return $all.Length
}

function Get-ByteCount {
    param([Parameter(Mandatory)][string]$Path)
    return [Text.Encoding]::UTF8.GetByteCount($Path)
}

# A socket path, judged against the limit.
function Describe-SocketPath {
    param([Parameter(Mandatory)][string]$What, [Parameter(Mandatory)][string]$Path)
    $bytes = Get-ByteCount -Path $Path
    $verdict = if ($bytes -le $socketPathLimit) { "fits" } else { "too long by $($bytes - $socketPathLimit)" }
    return "$What`: $bytes bytes ($verdict; the limit is $socketPathLimit): $Path"
}

# The engines of the signed copy that are running: started beside the program of the copy.
function Get-CopyEngines {
    param([Parameter(Mandatory)][string]$Programs)
    return @(Get-NamedProcesses -Name $script:EngineName | Where-Object { $_.CommandLine.Contains($Programs) })
}

function Get-CopyPrograms {
    param([Parameter(Mandatory)][string]$Programs)
    return @(Get-NamedProcesses -Name $script:ProgramName | Where-Object { $_.CommandLine.Contains($Programs) })
}

# Ends whatever of the copy still runs, gently first.
function Stop-CopyProcesses {
    param([Parameter(Mandatory)][string]$Programs)
    foreach ($process in @(Get-CopyPrograms -Programs $Programs) + @(Get-CopyEngines -Programs $Programs)) {
        Write-Host "      ending $($process.Id) ($((Split-Path -Leaf (($process.CommandLine -split '\s+')[0]))))"
        Stop-ProcessGently -Id $process.Id -WaitMilliseconds (Get-Patient 5000)
    }
}

# What the system's log says of the sandbox and of the program's data in the last minutes: the
# refusals of the sandbox (the kernel's lines), and what the system asked or refused of this
# script's own reading of the container (com.apple.TCC). Bounded, since `log show` can be slow.
function Get-SandboxLogLines {
    param([Parameter(Mandatory)][string]$Since)
    $predicate = '(eventMessage CONTAINS[c] "packetloom" OR eventMessage CONTAINS[c] "in.moneygoyal") AND (sender == "Sandbox" OR subsystem == "com.apple.sandbox" OR subsystem == "com.apple.TCC" OR eventMessage CONTAINS[c] "deny(" OR eventMessage CONTAINS[c] "sandbox")'
    $shown = Invoke-Bounded -Path "/usr/bin/log" -Arguments @("show", "--last", $Since, "--style", "compact", "--predicate", $predicate) -TimeoutMilliseconds 90000 -Label "log-show"
    if ($shown.EndedByForce) {
        return @("(log show did not end within 90 s and was ended)")
    }
    return @($shown.Lines | Where-Object { $_ -notmatch '^Timestamp|^Filtering|^Skipping' } | Select-Object -Last 60)
}

# Lists what is below a folder, relative, a few levels deep, for the summary page.
function Get-TreeLines {
    param([Parameter(Mandatory)][string]$Folder, [int]$Depth = 4)
    if (-not (Test-Path -LiteralPath $Folder)) {
        return @("(not there)")
    }
    try {
        $items = @(Get-ChildItem -LiteralPath $Folder -Recurse -Depth $Depth -Force -ErrorAction Stop | Sort-Object FullName)
    } catch {
        return @("(refused: $($_.Exception.Message))")
    }
    $lines = @()
    foreach ($item in $items) {
        $relative = $item.FullName.Substring($Folder.Length).TrimStart([char]'/', [char]'\').Replace("\", "/")
        if ($item.PSIsContainer) {
            $lines += "$relative/"
        } elseif ($null -ne $item.LinkTarget) {
            $lines += "$relative -> $($item.LinkTarget)"
        } else {
            $lines += "$relative ($($item.Length) bytes)"
        }
    }
    return $lines
}

# --- One start of the signed program, read ---------------------------------------------------------
#
# Started as the product starts, without a folder of the run (so that the files land where the
# sandbox puts them), with the switch that makes it honour its diagnostic arguments and a timing
# report inside the container's tmp (the container is made by the system before the program's own
# code runs). The wait ends when the report is there (the interface is ready), when the program
# has ended, when the log says the engine failed and the page has had its time to load, or at the
# probe's patience. Then the door, the client from outside and the logs are read, and the program
# is asked to quit by the word, as the self-tests ask.
function Invoke-Start {
    param(
        [Parameter(Mandatory)][string]$Label,
        [Parameter(Mandatory)][string]$Programs,
        [hashtable]$Environment = @{},
        [Parameter(Mandatory)][string]$DoorFolder
    )
    $folders = Get-RunFolders
    $stamp = [DateTime]::UtcNow.ToString("HHmmssfff")
    $timing = Join-Path $containerTmp "timing-$stamp.json"
    $given = @{ DLM_DIAGNOSTICS = "1" }
    foreach ($name in $Environment.Keys) {
        $given[$name] = $Environment[$name]
    }
    $programPath = Join-Path $Programs $script:ProgramName
    $shellLog = Join-Path $containerLogs "dlm.log"
    $engineLogFile = Join-Path $containerLogs "engine.log"
    $shellLogFrom = Get-LengthOf -Path $shellLog
    $engineLogFrom = Get-LengthOf -Path $engineLogFile
    Read-Line "-- $Label --"
    $withEnvironment = if ($Environment.Count -gt 0) { " with " + (($Environment.Keys | ForEach-Object { "$_=$($Environment[$_])" }) -join " ") } else { "" }
    Read-Line ("the program started: {0} --timing-report {1}{2}" -f $programPath, $timing, $withEnvironment)
    $program = Start-Native -Path $programPath -Arguments @("--timing-report", $timing) `
        -StandardOutput (Join-Path $folders "program-$stamp.out") -StandardError (Join-Path $folders "program-$stamp.err") -Environment $given
    $watch = [Diagnostics.Stopwatch]::StartNew()
    $deadline = Get-Patient 20000
    $engineFailedAt = $null
    $logText = ""
    while ($true) {
        if (Test-Path -LiteralPath $timing) { break }
        if ($program.HasExited) { break }
        if ($watch.ElapsedMilliseconds -ge $deadline) { break }
        $logText = Get-NewTextOf -Path $shellLog -From $shellLogFrom
        if ($null -eq $engineFailedAt -and $logText -match 'the engine (ended before its endpoint answered|could not be started|was started and its endpoint did not answer in time)') {
            $engineFailedAt = [DateTime]::UtcNow
        }
        # The engine is gone for good: the page gets its time to load, and no more.
        if ($null -ne $engineFailedAt -and ([DateTime]::UtcNow - $engineFailedAt).TotalSeconds -ge 15 -and ($logText -match 'PageLoaded' -or $watch.ElapsedMilliseconds -ge (Get-Patient 10000))) { break }
        Start-Sleep -Milliseconds 500
    }
    $elapsed = [Math]::Round($watch.Elapsed.TotalSeconds, 1)
    $logText = Get-NewTextOf -Path $shellLog -From $shellLogFrom

    # 1. The program and its moments: the timing report where the interface came up, the log's
    #    lines otherwise (`start-up moment=... milliseconds=...`).
    $moments = @{}
    $timingText = Get-TextOf -Path $timing
    $interfaceReady = $false
    if ($timingText -and $timingText.StartsWith("{")) {
        try {
            $report = $timingText | ConvertFrom-Json
            foreach ($name in "engine_ready", "window_created", "page_loaded", "interface_ready") {
                $value = $report.milliseconds.$name
                if ($null -ne $value) { $moments[$name] = [Math]::Round([double]$value) }
            }
            $interfaceReady = $moments.ContainsKey("interface_ready")
        } catch {
            Read-Line "the timing report could not be read: $_"
        }
    }
    foreach ($match in [regex]::Matches($logText, 'moment=(\w+)\s+milliseconds=([\d.]+)')) {
        $name = switch ($match.Groups[1].Value) { "EngineReady" { "engine_ready" } "WindowCreated" { "window_created" } "PageLoaded" { "page_loaded" } "InterfaceReady" { "interface_ready" } default { $match.Groups[1].Value } }
        if (-not $moments.ContainsKey($name)) { $moments[$name] = [Math]::Round([double]$match.Groups[2].Value) }
    }
    $momentText = if ($moments.Count -eq 0) { "no moment seen in the report or the log" } else { (@("window_created", "page_loaded", "engine_ready", "interface_ready") | Where-Object { $moments.ContainsKey($_) } | ForEach-Object { "$_ at $($moments[$_]) ms" }) -join ", " }
    $programState = if ($program.HasExited) { "ended with exit code $($program.ExitCode)" } else { "running" }
    $reportState = if ($timingText -and $timingText.StartsWith("{")) { "written (the interface was ready)" } else { "not written" }
    Read-Line "the program after $elapsed s: $programState; the timing report $reportState; $momentText"
    if ($program.HasExited) {
        $errLines = @(Get-Content -LiteralPath (Join-Path $folders "program-$stamp.err") -Tail 12 -Encoding UTF8 -ErrorAction SilentlyContinue)
        if ($errLines.Count -gt 0) { Read-Lines -Heading "what the program wrote to its standard error (last lines):" -Lines $errLines -AtMost 12 }
    }

    # 2. The engine: what the shell's log says of it, what the engine's own log says, and whether
    #    its process is there.
    $engineLines = @()
    foreach ($match in [regex]::Matches($logText, '(?m)^.*(the engine was started|the engine ended before its endpoint answered|the engine could not be started|did not answer in time|could not be reached|start-up).*$')) {
        $line = $match.Value -replace '^\S+\s+', ''
        if ($line -notmatch 'start-up') { $engineLines += $line }
    }
    $engineLog = Get-NewTextOf -Path $engineLogFile -From $engineLogFrom
    $engineSaid = @()
    foreach ($match in [regex]::Matches($engineLog, '(?m)^.*(the engine process starts|the engine serves at its endpoint|the endpoint could not be bound|the engine could not start|the engine process ends).*$')) {
        $engineSaid += ($match.Value -replace '^\S+\s+', '')
    }
    $engines = @(Get-CopyEngines -Programs $Programs)
    $doorBound = $engineLog -match 'the engine serves at its endpoint' -and $engineLog -notmatch 'the endpoint could not be bound'
    $engineState = if ($engines.Count -gt 0) { "running (process " + (($engines | ForEach-Object { $_.Id }) -join ", ") + ")" } else { "no process of it running" }
    $shellSaid = if ($engineLines.Count -gt 0) {
        ($engineLines | Select-Object -Last 4) -join " | "
    } elseif ($logText -match '^\(refused') {
        "nothing of the engine (the log was refused to this script)"
    } elseif (-not $logText) {
        "nothing of the engine (no log in the container)"
    } else {
        "nothing of the engine"
    }
    $engineOwnSaid = if ($engineSaid.Count -gt 0) {
        ($engineSaid | Select-Object -Last 4) -join " | "
    } elseif ($engineLog -match '^\(refused') {
        "nothing (refused to this script)"
    } elseif (-not $engineLog) {
        "nothing (no engine.log in the container)"
    } else {
        "nothing"
    }
    Read-Line "the engine: $engineState; the shell's log says: $shellSaid"
    Read-Line "the engine's own log says: $engineOwnSaid"

    # 3. The door: the folder of the doors listed as the system sees it.
    $listing = Invoke-Bounded -Path "/bin/ls" -Arguments @("-la", $DoorFolder) -TimeoutMilliseconds 10000 -Label "ls-door"
    $socketThere = ($listing.ExitCode -eq 0) -and (@($listing.Lines | Where-Object { $_ -match '^s.*\smain\.sock$' }).Count -gt 0)
    $doorState = if ($socketThere) { "there, a socket" } elseif ($listing.ExitCode -eq 0) { "the folder is there without the socket" } else { "not there (" + $listing.Said + ")" }
    $doorSaid = if ($doorBound) { "says it serves at its endpoint" } else { "does not say it serves" }
    Read-Line "the door $DoorFolder/main.sock: $doorState; the engine $doorSaid"
    if ($listing.ExitCode -eq 0) { Read-Lines -Heading "the folder of the doors:" -Lines $listing.Lines -AtMost 8 }

    # 4. The client from outside the sandbox, against the same door (no folder of the run: the
    #    product's door, or the short name's through the same environment).
    $client = Invoke-Bounded -Path (Join-Path $Programs $script:CliName) -Arguments @("status", "--json") -Environment $Environment -TimeoutMilliseconds (Get-Patient 15000) -Label "cli-status"
    $clientReached = $false
    $clientDetail = $client.Said
    if ($client.ExitCode -eq 0 -and $client.Lines.Count -gt 0) {
        try {
            $status = ($client.Lines -join "`n") | ConvertFrom-Json
            if ($null -ne $status.hello) {
                $clientReached = $true
                $clientDetail = "engine $($status.hello.engine_version), capabilities: $(@($status.hello.capabilities) -join ', ')"
            }
        } catch {
            $clientDetail = "the answer could not be read: $($client.Said)"
        }
    }
    if ($clientDetail.Length -gt 300) { $clientDetail = $clientDetail.Substring(0, 300) + "..." }
    $clientState = if ($clientReached) { "reached the engine" } else { "did not reach the engine" }
    Read-Line "the client from outside the sandbox (packetloom-cli status): $clientState; exit code $($client.ExitCode); $clientDetail"

    # 5. The program asked to quit by the word; what stays is ended.
    $quitExit = "not asked"
    if (-not $program.HasExited) {
        $quit = Invoke-Bounded -Path $programPath -Arguments @("--quit") -Environment $given -TimeoutMilliseconds (Get-Patient 10000) -Label "quit"
        $quitExit = "$($quit.ExitCode)"
        $null = $program.WaitForExit((Get-Patient 10000))
    }
    $endedOnTheWord = $program.HasExited
    if (-not $program.HasExited) {
        Stop-ProcessGently -Id $program.Id -WaitMilliseconds (Get-Patient 5000)
        $null = $program.WaitForExit((Get-Patient 5000))
    }
    $enginesGone = Wait-Until -TimeoutMilliseconds (Get-Patient 15000) -Condition { @(Get-CopyEngines -Programs $Programs).Count -eq 0 }
    if (-not $enginesGone) { Stop-CopyProcesses -Programs $Programs }
    $programEnd = if ($endedOnTheWord) { "ended on it with exit code " + $program.ExitCode } else { "did not end on it and was ended by the system" }
    $engineEnd = if ($enginesGone) { "gone with it" } else { "ended by force" }
    Read-Line "the quit: the word's launch ended with $quitExit; the program $programEnd; the engine $engineEnd"

    # 6. What the container holds now, and the logs kept with the run.
    $kept = Join-Path $folders "readings" ("$stamp-" + ($Label -replace '[^a-z0-9]+', '-').Trim('-'))
    $null = New-Item -ItemType Directory -Force -Path $kept
    foreach ($file in @((Join-Path $containerLogs "dlm.log"), (Join-Path $containerLogs "engine.log"), $timing)) {
        if (Test-Path -LiteralPath $file) { Copy-Item -LiteralPath $file -Destination $kept -ErrorAction SilentlyContinue }
    }
    Copy-Item -LiteralPath (Join-Path $folders "program-$stamp.err") -Destination $kept -ErrorAction SilentlyContinue
    $tree = @(Get-TreeLines -Folder $containerData -Depth 4)
    $files = @($tree | Where-Object { $_ -match '\(\d+ bytes\)$' }).Count
    Read-Lines -Heading "the container $containerData after this start ($files files within four levels):" -Lines $tree -AtMost 30
    Set-Content -LiteralPath (Join-Path $kept "container-tree.txt") -Value $tree -Encoding UTF8

    return [pscustomobject]@{
        Moments        = $moments
        InterfaceReady = $interfaceReady
        PageLoaded     = $moments.ContainsKey("page_loaded")
        DoorBound      = $doorBound -and $socketThere
        ClientReached  = $clientReached
        ProgramExited  = $program.HasExited
        ExitCode       = $(if ($program.HasExited) { $program.ExitCode } else { $null })
        Kept           = $kept
    }
}

# --- The reading --------------------------------------------------------------------------------------

$exitCode = 1
$folders = New-RunFolders -Name "sandbox-probe"
$null = New-Item -ItemType Directory -Force -Path (Join-Path $folders "readings")
$copy = Join-Path $folders "Packetloom.app"
$programs = Join-Path $copy "Contents" "MacOS"
$env:DLM_SANDBOX_READING = "1"
$ownBefore = Get-OwnFolderState
# A container that was there before is nobody's to remove here: read before anything starts.
$containerBefore = Test-Path -LiteralPath $container
$started = [DateTime]::UtcNow
$shortLinkMade = $false
try {
    # The bundle, found and copied to the run's folder.
    $found = ""
    if ($Bundle -ne "") {
        if (-not (Test-Path -LiteralPath $Bundle)) { throw "$Bundle is not there" }
        $found = (Resolve-Path -LiteralPath $Bundle).Path
    } else {
        $built = Join-Path $root "target" "release" "bundle" "macos" "Packetloom.app"
        if (Test-Path -LiteralPath $built) {
            $found = $built
        } else {
            $images = @(Get-ChildItem -Path (Join-Path $root "target" "release" "bundle" "dmg" "*.dmg") -File -ErrorAction SilentlyContinue | Sort-Object LastWriteTime -Descending)
            if ($images.Count -eq 0) { throw "no bundle under target/release/bundle (macos/Packetloom.app or dmg/*.dmg): run scripts/bundle.ps1 -Bundles app,dmg first" }
            $found = $images[0].FullName
        }
    }
    if ($found -like "*.dmg") {
        # The image attached with its agreement answered, as scripts/install-check.ps1 attaches it.
        $mount = Join-Path $folders "dmg"
        $null = New-Item -ItemType Directory -Force -Path $mount
        $attachSaid = @(@("y", "y", "y") | & hdiutil attach $found -nobrowse -readonly -noautoopen -mountpoint $mount 2>&1 | ForEach-Object { "$_" })
        $attached = $LASTEXITCODE -eq 0
        try {
            $apps = @(Get-ChildItem -LiteralPath $mount -Directory -ErrorAction SilentlyContinue | Where-Object { $_.Name -like "*.app" })
            if ($apps.Count -ne 1) { throw "the image $found holds $($apps.Count) bundle(s); hdiutil said: $($attachSaid -join ' ')" }
            & cp -R $apps[0].FullName $copy
        } finally {
            if ($attached) { $null = & hdiutil detach $mount -force 2>&1 }
        }
    } else {
        & cp -R $found $copy
    }
    $copied = (Test-Path -LiteralPath (Join-Path $programs $script:ProgramName)) -and (Test-Path -LiteralPath (Join-Path $programs $script:EngineName)) -and (Test-Path -LiteralPath (Join-Path $programs $script:CliName))
    Add-Check $checks "the bundle of 12B was found and copied to the run's folder" $copied "$found"
    if (-not $copied) { throw "the copy of the bundle has not the programs in Contents/MacOS" }

    # Nothing of the identifier before the reading: no container (the probe removes the one it
    # makes, never another), no engine answering at the product's door.
    Add-Check $checks "no container of the identifier was there before the reading" (-not $containerBefore) $container
    if ($containerBefore) { throw "the container $container is there already; this probe would remove it at its end, so it does not run" }
    $productDoorFolder = "/tmp/$identifier.$uid"
    $answering = $false
    if (Test-Path -LiteralPath (Join-Path $productDoorFolder "main.sock")) {
        $before = Invoke-Bounded -Path (Join-Path $programs $script:CliName) -Arguments @("status", "--json") -TimeoutMilliseconds (Get-Patient 15000) -Label "cli-before"
        $answering = $before.ExitCode -eq 0
    }
    Add-Check $checks "no engine of the user answers at the product's door before the reading" (-not $answering) "$productDoorFolder/main.sock"
    if ($answering) { throw "an engine answers at $productDoorFolder/main.sock: a Packetloom of this user is running" }

    # Signed from the inside out with the reading's entitlements, and read back.
    $signing = Invoke-Bounded -Path "/bin/bash" -Arguments @($signScript, $copy, $Reading, $entitlements) -TimeoutMilliseconds 120000 -Label "sign"
    foreach ($line in @($signing.Lines) + @($signing.Errors)) { Write-Host "      $line" }
    Add-Check $checks "the bundle was signed from the inside out with the signature of nobody and the reading's entitlements, and verifies strictly" ($signing.ExitCode -eq 0) "exit code $($signing.ExitCode)"
    if ($signing.ExitCode -ne 0) { throw "the signing failed" }
    $readBack = Invoke-Bounded -Path "/usr/bin/codesign" -Arguments @("-d", "--entitlements", ":-", $copy) -TimeoutMilliseconds 30000 -Label "entitlements"
    $entitled = ($readBack.Lines -join "`n")
    $sandboxed = $entitled -match 'com\.apple\.security\.app-sandbox'
    $withNetwork = $entitled -match 'com\.apple\.security\.network\.client'
    $asAsked = $sandboxed -and ($withNetwork -eq ($Reading -eq "with-net"))
    $networkWord = if ($Reading -eq "with-net") { "with" } else { "without" }
    Add-Check $checks "the signature of the program carries the sandbox entitlement, $networkWord the network's" $asAsked "app-sandbox: $sandboxed; network.client: $withNetwork"
    $engineEntitled = (Invoke-Bounded -Path "/usr/bin/codesign" -Arguments @("-d", "--entitlements", ":-", (Join-Path $programs $script:EngineName)) -TimeoutMilliseconds 30000 -Label "entitlements-engine").Lines -join "`n"
    $engineKeys = @([regex]::Matches($engineEntitled, '<key>([^<]+)</key>') | ForEach-Object { $_.Groups[1].Value })
    Add-Check $checks "the engine's signature carries the sandbox and inherit entitlements and no other" (($engineKeys -contains "com.apple.security.app-sandbox") -and ($engineKeys -contains "com.apple.security.inherit") -and ($engineKeys.Count -eq 2)) ($engineKeys -join ", ")

    # The socket paths, measured before anything is bound.
    $suffix = "0123456789ab"
    Read-Line "-- the socket paths (sun_path: $socketPathLimit characters at most) --"
    Read-Line (Describe-SocketPath -What "the product's door" -Path "$productDoorFolder/main.sock")
    Read-Line (Describe-SocketPath -What "the product's browser door" -Path "$productDoorFolder/browser.sock")
    Read-Line (Describe-SocketPath -What "a run's door" -Path "/tmp/$identifier.$suffix.$uid/browser.sock")
    Read-Line (Describe-SocketPath -What "the door in the container's own tmp" -Path (Join-Path $containerTmp $identifier "main.sock"))
    Read-Line (Describe-SocketPath -What "the browser door in the container's own tmp" -Path (Join-Path $containerTmp $identifier "browser.sock"))
    Read-Line (Describe-SocketPath -What "a run's browser door in the container's own tmp" -Path (Join-Path $containerTmp "$identifier.$suffix" "browser.sock"))
    Read-Line (Describe-SocketPath -What "a run's browser door through the short name" -Path (Join-Path $shortRuntime "$identifier.$suffix" "browser.sock"))

    # The first start: the product's door.
    $first = Invoke-Start -Label "the first start: the product's door" -Programs $programs -DoorFolder $productDoorFolder
    $doorEnvironment = @{}
    $second = $null
    if ($first.DoorBound) {
        Read-Line "the product's door was bound under the sandbox: the short name into the container is not tried"
    } else {
        # The same door through a short name that leads into the container.
        if (Test-Path -LiteralPath $shortRuntime) {
            $existing = Get-Item -LiteralPath $shortRuntime -Force
            if ($null -eq $existing.LinkTarget) { throw "$shortRuntime is there and is not a link of this probe's" }
            Remove-Item -LiteralPath $shortRuntime -Force
        }
        if (-not (Test-Path -LiteralPath $containerTmp)) {
            Read-Line "the container's tmp $containerTmp is not there after the first start: the short name is not tried"
        } else {
            & /bin/ln -s $containerTmp $shortRuntime
            $shortLinkMade = $LASTEXITCODE -eq 0
            Read-Line "the short name $shortRuntime -> $containerTmp $(if ($shortLinkMade) { 'made' } else { 'could not be made' })"
            if ($shortLinkMade) {
                $second = Invoke-Start -Label "the second start: the door through the short name into the container (XDG_RUNTIME_DIR)" -Programs $programs -Environment @{ XDG_RUNTIME_DIR = $shortRuntime } -DoorFolder (Join-Path $shortRuntime $identifier)
                if ($second.DoorBound) { $doorEnvironment = @{ XDG_RUNTIME_DIR = $shortRuntime } }
            }
        }
    }
    $doorWorks = $first.DoorBound -or ($null -ne $second -and $second.DoorBound)
    $interfaceSeen = $first.InterfaceReady -or ($null -ne $second -and $second.InterfaceReady)
    $pageSeen = $first.PageLoaded -or ($null -ne $second -and $second.PageLoaded)
    $pageWord = if ($pageSeen) { "loaded" } else { "did not load" }
    $interfaceWord = if ($interfaceSeen) { "came up" } else { "did not come up" }
    $doorWord = if ($first.DoorBound) { "bound at the product's place" } elseif ($doorWorks) { "bound through the short name into the container alone" } else { "bound nowhere" }
    $clientWord = if ($first.ClientReached -or ($null -ne $second -and $second.ClientReached)) { "reached the engine" } else { "reached no engine" }
    Read-Line "-- the starts, in short: the page $pageWord; the interface $interfaceWord; the door $doorWord; the client from outside $clientWord --"

    # The system's log of the sandbox and of the container's data, since the probe began.
    $minutes = [Math]::Max(2, [Math]::Ceiling(([DateTime]::UtcNow - $started).TotalMinutes) + 1)
    $logLines = @(Get-SandboxLogLines -Since "${minutes}m")
    Read-Lines -Heading "the system's log of the sandbox and of the program's data (log show, the last $minutes minutes):" -Lines $(if ($logLines.Count -gt 0) { $logLines } else { @("(nothing matched)") }) -AtMost 40
    Set-Content -LiteralPath (Join-Path $folders "readings" "log-show.txt") -Value $logLines -Encoding UTF8

    # The self-driven scripts against the signed copy, with their runs inside the container. A
    # patience of 1 where no start showed the interface: every wait of theirs is then the
    # shortest, and what they read of a page or an engine that never comes is bounded. Each
    # script has a wall of its own as well (four minutes at the patience of the runners), past
    # which it is ended and what it printed is read as it stands.
    $scriptPatience = if ($interfaceSeen) { $Patience } else { 1 }
    $runsRoot = Join-Path $containerTmp "self-test-runs"
    $runsMade = $false
    try {
        if (Test-Path -LiteralPath $containerTmp) {
            $null = New-Item -ItemType Directory -Force -Path $runsRoot -ErrorAction Stop
            $runsMade = $true
        }
    } catch {
        Read-Line "the folder of the scripts' runs inside the container could not be made: $($_.Exception.Message)"
    }
    $scriptEnvironment = @{
        DLM_PROGRAMS_FOLDER = $programs
        DLM_SANDBOX_READING = "1"
    }
    if ($runsMade) { $scriptEnvironment["DLM_RUN_FOLDERS_ROOT"] = $runsRoot }
    foreach ($name in $doorEnvironment.Keys) { $scriptEnvironment[$name] = $doorEnvironment[$name] }
    $runsWord = if ($runsMade) { "under $runsRoot" } else { "under target/tmp, which the sandbox refuses the program" }
    $doorsWord = if ($doorEnvironment.Count -gt 0) { "; the doors through the short name" } else { "" }
    Read-Line "-- the self-driven scripts against the signed copy (patience $scriptPatience; the runs $runsWord$doorsWord) --"
    foreach ($selfTest in "smoke-self-test.ps1", "isolation-self-test.ps1") {
        $ran = Invoke-Bounded -Path $shell -Arguments @("-NoProfile", "-File", (Join-Path $PSScriptRoot $selfTest), "-Patience", "$scriptPatience") -Environment $scriptEnvironment -TimeoutMilliseconds ([Math]::Min((Get-Patient 30000), 300000)) -Label ($selfTest -replace '\.ps1$', '')
        foreach ($line in @($ran.Lines) + @($ran.Errors)) { Write-Host ("      " + $line) }
        $lines = @($ran.Lines | Where-Object { $_ -match '^(ok|FAIL) ' })
        $passed = @($lines | Where-Object { $_ -match '^ok' }).Count
        $failed = @($lines | Where-Object { $_ -match '^FAIL' }).Count
        $wall = if ($ran.EndedByForce) { " (ended by force at the wall)" } else { "" }
        Read-Lines -Heading "${selfTest}: exit code $($ran.ExitCode)$wall, $passed ok, $failed failed:" -Lines $lines -AtMost 20
        Stop-CopyProcesses -Programs $programs
    }
    $exitCode = 0
} catch {
    Add-Check $checks "the probe ran to its end" $false "$_"
} finally {
    Stop-CopyProcesses -Programs $programs
    if ($shortLinkMade -and (Test-Path -LiteralPath $shortRuntime)) { Remove-Item -LiteralPath $shortRuntime -Force -ErrorAction SilentlyContinue }
}

# The user's own places, judged; the container, listed; then the container of the reading removed
# (one that was there before the probe is left as it was).
Add-OwnFolderCheck $checks $ownBefore
if (-not $containerBefore -and (Test-Path -LiteralPath $container)) {
    try {
        Remove-Item -LiteralPath $container -Recurse -Force -ErrorAction Stop
    } catch {
        & /bin/rm -rf $container 2>$null
    }
}
$containerWord = if ($containerBefore) { "$container was there before the probe and is left as it was" } else { $container }
Add-Check $checks "the container of the reading was removed" ($containerBefore -or -not (Test-Path -LiteralPath $container)) $containerWord
Remove-Item Env:DLM_SANDBOX_READING -ErrorAction SilentlyContinue
if ($checks.Failed -gt 0) { $exitCode = 1 }
$verdict = Complete-CheckList $checks "sandbox probe, $Reading"
Write-StepSummary -Lines (@("### The App Sandbox, $title, on $system", "", '```text') + @($readings) + @('```', ""))
Write-ChecksSummary -List $checks -Title "The probe's own checks, $Reading"
Write-Host "the readings and the logs of this run are kept: $(Join-Path $folders 'readings')"
if ($exitCode -eq 0 -and (Test-Path -LiteralPath $copy)) {
    # The copy of the bundle (20 MiB) is not kept; the readings are.
    Remove-Item -LiteralPath $copy -Recurse -Force -ErrorAction SilentlyContinue
}
exit $exitCode
