# Helpers shared by the self-driven test scripts, which run on every system (Phase 11, subphase
# 11E; docs/phase-11-plan.md, section 4.8): the smoke test and the page isolation self-test in
# the form that needs no UI Automation, under PowerShell 7 on Windows, Linux and macOS.
#
# The scripts start the built program on a folder of their own, watch it from outside (its
# report files, its command-line client, the listeners of the test) and ask it to quit. They
# read nothing of the window: what the Windows scripts read through UI Automation is read here
# from what the program writes when it is asked to (`--timing-report`, `--delivery-report`,
# `--isolation-report`), and the Windows scripts keep running beside them, so that this form is
# held to those and not the other way round. Nothing is installed, and no elevation is needed.
#
# Every run of the program a script starts keeps to a folder below `target/tmp/self-test-runs`
# (New-RunFolders): its database, its log and the files of its WebView are there, and the
# application's folders of the user are neither read nor written, which each script checks at
# its end (Get-OwnFolderState, Add-OwnFolderCheck).

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$script:RepositoryRoot = Split-Path -Parent $PSScriptRoot
$script:ProgramName = "packetloom"
$script:EngineName = "packetloom-engine"
$script:CliName = "packetloom-cli"
$script:Identifier = "in.moneygoyal.packetloom"

# The system, as the program names it in its reports (`std::env::consts::OS`).
$script:OnWindows = [System.Runtime.InteropServices.RuntimeInformation]::IsOSPlatform([System.Runtime.InteropServices.OSPlatform]::Windows)
$script:OnMacOs = [System.Runtime.InteropServices.RuntimeInformation]::IsOSPlatform([System.Runtime.InteropServices.OSPlatform]::OSX)
$script:SystemName = if ($script:OnWindows) { "windows" } elseif ($script:OnMacOs) { "macos" } else { "linux" }
$script:ExecutableSuffix = if ($script:OnWindows) { ".exe" } else { "" }

function Get-RepositoryRoot {
    return $script:RepositoryRoot
}

function Get-SystemName {
    return $script:SystemName
}

# A built program of this repository, by its name: in `target/release`, as `pnpm build` leaves it.
function Get-BuiltProgram {
    param([Parameter(Mandatory)][string]$Name)
    $path = Join-Path $script:RepositoryRoot "target" "release" "$Name$script:ExecutableSuffix"
    if (-not (Test-Path -LiteralPath $path)) {
        throw "$Name has not been built ($path). Run: pnpm build"
    }
    return $path
}

function Get-ProgramPath {
    $path = Get-BuiltProgram -Name $script:ProgramName
    # The program starts its engine from beside its own executable (Phase 7).
    $null = Get-BuiltProgram -Name $script:EngineName
    return $path
}

function Get-CliPath {
    return Get-BuiltProgram -Name $script:CliName
}

# --- The folder of a script's runs ------------------------------------------------------------------

$script:RunFoldersRoot = Join-Path $script:RepositoryRoot "target" "tmp" "self-test-runs"
$script:RunFolders = $null

function New-RunFolders {
    param([Parameter(Mandatory)][ValidatePattern('^[a-z0-9-]+$')][string]$Name)
    $folder = Join-Path $script:RunFoldersRoot ("{0}-{1}" -f $Name, [Guid]::NewGuid().ToString("N").Substring(0, 8))
    $null = New-Item -ItemType Directory -Force -Path $folder
    $script:RunFolders = $folder
    return $folder
}

function Get-RunFolders {
    if (-not $script:RunFolders) {
        throw "This script has not named the folder its runs keep to (New-RunFolders). The program is not started on the folders of the user."
    }
    return $script:RunFolders
}

# Removes the folder of this script's runs, and refuses anything that is not below the folder for
# such folders.
function Remove-RunFolders {
    if (-not $script:RunFolders) {
        return
    }
    $folder = [IO.Path]::GetFullPath($script:RunFolders)
    $root = [IO.Path]::GetFullPath($script:RunFoldersRoot)
    if (-not $folder.StartsWith($root, [StringComparison]::Ordinal)) {
        throw "Refusing to remove $folder, which is not below $root."
    }
    for ($attempt = 1; $attempt -le 10; $attempt += 1) {
        try {
            Remove-Item -LiteralPath $folder -Recurse -Force -ErrorAction Stop
            break
        } catch {
            Start-Sleep -Milliseconds 500
        }
    }
    $script:RunFolders = $null
}

# --- The application's own folders of the user ------------------------------------------------------
#
# Where a run keeps its files that was not given a folder, on this system (platform-services,
# paths.rs: `layout_windows`, `layout_macos`, `layout_xdg`). No script starts such a run; the
# folders are looked at from outside, before and after, to show that none did.

function Get-OwnFolders {
    $userHome = [Environment]::GetFolderPath([Environment+SpecialFolder]::UserProfile)
    if ($script:OnWindows) {
        return @((Join-Path $env:LOCALAPPDATA $script:Identifier))
    }
    if ($script:OnMacOs) {
        $library = Join-Path $userHome "Library"
        return @(
            (Join-Path $library "Application Support" $script:Identifier),
            (Join-Path $library "Logs" $script:Identifier),
            (Join-Path $library "Caches" $script:Identifier)
        )
    }
    $dataHome = if ($env:XDG_DATA_HOME) { $env:XDG_DATA_HOME } else { Join-Path $userHome ".local" "share" }
    $stateHome = if ($env:XDG_STATE_HOME) { $env:XDG_STATE_HOME } else { Join-Path $userHome ".local" "state" }
    $cacheHome = if ($env:XDG_CACHE_HOME) { $env:XDG_CACHE_HOME } else { Join-Path $userHome ".cache" }
    return @(
        (Join-Path $dataHome $script:Identifier),
        (Join-Path $stateHome $script:Identifier),
        (Join-Path $cacheHome $script:Identifier)
    )
}

# What the application's own folders look like: for each, whether it is there, how many files it
# holds and when the newest of them was written.
function Get-OwnFolderState {
    $state = @{}
    foreach ($folder in Get-OwnFolders) {
        if (Test-Path -LiteralPath $folder) {
            $files = @(Get-ChildItem -LiteralPath $folder -Recurse -File -Force -ErrorAction SilentlyContinue)
            $newest = if ($files.Count -gt 0) { ($files | Sort-Object LastWriteTimeUtc | Select-Object -Last 1).LastWriteTimeUtc.Ticks } else { 0 }
            $state[$folder] = "there, $($files.Count) files, newest $newest"
        } else {
            $state[$folder] = "not there"
        }
    }
    return $state
}

function Add-OwnFolderCheck {
    param([Parameter(Mandatory)]$List, [Parameter(Mandatory)]$Before)
    $after = Get-OwnFolderState
    $changed = @()
    foreach ($folder in $Before.Keys) {
        if ($after[$folder] -ne $Before[$folder]) {
            $changed += "$folder was '$($Before[$folder])' and is '$($after[$folder])'"
        }
    }
    $said = ($Before.Values | Sort-Object -Unique) -join "; "
    Add-Check $List "the application's own folders of the user are as they were before this run" ($changed.Count -eq 0) $(
        if ($changed.Count -eq 0) { $said } else { $changed -join "; " })
}

# --- Starting the program and its client -----------------------------------------------------------

# How many times as long as on a developer's machine every wait of a script may last (see
# scripts/common.ps1, Set-Patience): a runner starts the system WebView for the first time in its
# life, and needs many times what that machine takes.
$script:PatienceFactor = 1.0

function Set-Patience {
    param([Parameter(Mandatory)][double]$Factor)
    $script:PatienceFactor = $Factor
}

function Get-Patient {
    param([Parameter(Mandatory)][int]$Milliseconds)
    return [int]($Milliseconds * $script:PatienceFactor)
}

function Wait-Until {
    param(
        [Parameter(Mandatory)][int]$TimeoutMilliseconds,
        [int]$IntervalMilliseconds = 100,
        [Parameter(Mandatory)][scriptblock]$Condition
    )
    $deadline = [DateTime]::UtcNow.AddMilliseconds($TimeoutMilliseconds)
    while ($true) {
        $result = & $Condition
        if ($result) {
            return $result
        }
        if ([DateTime]::UtcNow -ge $deadline) {
            return $null
        }
        Start-Sleep -Milliseconds $IntervalMilliseconds
    }
}

function ConvertTo-QuotedArgument {
    param([Parameter(Mandatory)][AllowEmptyString()][string]$Argument)
    if ($Argument -ne "" -and $Argument -notmatch '[\s"]') {
        return $Argument
    }
    $escaped = $Argument -replace '(\\*)"', '$1$1\"'
    $escaped = $escaped -replace '(\\+)$', '$1$1'
    return '"' + $escaped + '"'
}

# Starts a program of this repository with its arguments and returns the process. On Windows the
# arguments are joined into one line, quoted as the system reads them; elsewhere they are handed
# over one by one. What the program writes to its standard output and error goes to the two files
# named, so that a run that fails can show it.
function Start-Native {
    param(
        [Parameter(Mandatory)][string]$Path,
        [string[]]$Arguments = @(),
        [string]$StandardOutput,
        [string]$StandardError,
        # Variables set for this process alone, beside this script's own environment; a value of
        # $null takes a variable away. Nothing is set in the script's environment for a child:
        # Start-Process hands a child a copy of the environment that keeps a variable this
        # script removed, with an empty value (PowerShell 7.7), and an empty value still counts
        # as set to the program.
        [hashtable]$Environment = @{}
    )
    $start = @{ FilePath = $Path; PassThru = $true }
    if ($Environment.Count -gt 0) {
        $start.Environment = $Environment
    }
    if ($Arguments.Count -gt 0) {
        if ($script:OnWindows) {
            $start.ArgumentList = (@($Arguments | ForEach-Object { ConvertTo-QuotedArgument $_ })) -join " "
        } else {
            $start.ArgumentList = $Arguments
        }
    }
    if ($StandardOutput) {
        $start.RedirectStandardOutput = $StandardOutput
    }
    if ($StandardError) {
        $start.RedirectStandardError = $StandardError
    }
    if (-not $script:OnWindows) {
        $start.NoNewWindow = $true
    }
    $process = Start-Process @start
    # Reading the handle now is what makes the exit code readable after the process has ended.
    $null = $process.Handle
    return $process
}

# Starts the program on the folder of this script's runs, with the switch of the environment
# that makes it honour its diagnostic arguments, of which `--folders` is one, set for that
# process alone. Its standard streams go to files beside the run's folders.
function Start-Program {
    param([string[]]$Arguments = @(), [hashtable]$Environment = @{})
    $folders = Get-RunFolders
    $given = @{ DLM_DIAGNOSTICS = "1" }
    foreach ($name in $Environment.Keys) {
        $given[$name] = $Environment[$name]
    }
    $stamp = [DateTime]::UtcNow.ToString("HHmmssfff")
    return Start-Native -Path (Get-ProgramPath) -Arguments (@("--folders", $folders) + $Arguments) `
        -StandardOutput (Join-Path $folders "program-$stamp.out") `
        -StandardError (Join-Path $folders "program-$stamp.err") `
        -Environment $given
}

# Runs the command-line client against the engine of this script's run and returns what it said.
function Invoke-Cli {
    param([Parameter(Mandatory)][string[]]$Arguments)
    $folders = Get-RunFolders
    $outFile = [IO.Path]::GetTempFileName()
    $errFile = [IO.Path]::GetTempFileName()
    try {
        $process = Start-Native -Path (Get-CliPath) -Arguments (@("--folders", $folders) + $Arguments) `
            -StandardOutput $outFile -StandardError $errFile
        $null = $process.WaitForExit((Get-Patient 30000))
        if (-not $process.HasExited) {
            Stop-Process -Id $process.Id -Force -ErrorAction SilentlyContinue
        }
        $out = @(Get-Content -LiteralPath $outFile -Encoding UTF8)
        $err = @(Get-Content -LiteralPath $errFile -Encoding UTF8)
        $json = $null
        if ($Arguments -contains "--json" -and $out.Count -gt 0) {
            try {
                $json = ($out -join "`n") | ConvertFrom-Json
            } catch {
                $json = $null
            }
        }
        return [pscustomobject]@{
            ExitCode = $process.ExitCode
            Lines    = $out
            Errors   = $err
            Json     = $json
        }
    } finally {
        Remove-Item -LiteralPath $outFile, $errFile -ErrorAction SilentlyContinue
    }
}

# The processes of a name, with what each was started with, on every system: `ps` on Unix, since
# Get-Process reads no command line there.
function Get-NamedProcesses {
    param([Parameter(Mandatory)][string]$Name)
    if ($script:OnWindows) {
        return @(Get-CimInstance Win32_Process -Filter "Name = '$Name.exe'" -ErrorAction SilentlyContinue |
            ForEach-Object { [pscustomobject]@{ Id = [int]$_.ProcessId; CommandLine = "$($_.CommandLine)" } })
    }
    $listed = @(& /bin/ps -A -o pid=,args= 2>$null)
    $found = @()
    foreach ($line in $listed) {
        $trimmed = "$line".Trim()
        if ($trimmed -match '^(\d+)\s+(.*)$') {
            $commandLine = $Matches[2]
            $program = ($commandLine -split '\s+')[0]
            if ((Split-Path -Leaf $program) -eq $Name) {
                $found += [pscustomobject]@{ Id = [int]$Matches[1]; CommandLine = $commandLine }
            }
        }
    }
    return $found
}

# The engines of this script's run: started beside the program with the run's folder named.
function Get-RunningEngines {
    $folders = Get-RunFolders
    return @(Get-NamedProcesses -Name $script:EngineName | Where-Object { $_.CommandLine.Contains($folders) })
}

function Stop-ProcessGently {
    param([Parameter(Mandatory)][int]$Id, [int]$WaitMilliseconds = 5000)
    if (-not $script:OnWindows) {
        & /bin/kill -TERM $Id 2>$null
        $gone = Wait-Until -TimeoutMilliseconds $WaitMilliseconds -Condition {
            -not (Get-Process -Id $Id -ErrorAction SilentlyContinue)
        }
        if ($gone) {
            return
        }
    }
    Stop-Process -Id $Id -Force -ErrorAction SilentlyContinue
}

# Asks the program of this script's run to quit, as a second launch with `--quit` asks it (the
# one running instance is handed the word); where it does not end, it is ended as the system
# ends a program, and by force after that. The engine of the run ends with the program, which
# asks it to; one that is still there afterwards is ended by force, so that the next run does
# not find its folder held.
function Stop-Program {
    param([Parameter(Mandatory)]$Process)
    if (-not $Process.HasExited) {
        try {
            $request = Start-Program -Arguments @("--quit")
            $null = $request.WaitForExit((Get-Patient 10000))
            if (-not $request.HasExited) {
                Stop-Process -Id $request.Id -Force -ErrorAction SilentlyContinue
            }
        } catch {
            Write-Warning "The quit request failed: $_"
        }
        $null = $Process.WaitForExit((Get-Patient 10000))
        if (-not $Process.HasExited) {
            Write-Warning "$script:ProgramName did not end on the quit request; it is ended by the system's word."
            Stop-ProcessGently -Id $Process.Id -WaitMilliseconds (Get-Patient 5000)
            $null = $Process.WaitForExit((Get-Patient 5000))
        }
    }
    $enginesGone = Wait-Until -TimeoutMilliseconds (Get-Patient 15000) -Condition {
        @(Get-RunningEngines).Count -eq 0
    }
    if (-not $enginesGone) {
        foreach ($engine in @(Get-RunningEngines)) {
            Write-Warning "an engine of this run ($($engine.Id)) is still running and is ended by force"
            Stop-ProcessGently -Id $engine.Id
        }
    }
    return [bool]$enginesGone
}

# --- What the program wrote -------------------------------------------------------------------------

# The lines of the program's log and the engine's for this run, the newest last.
function Get-ProgramLogLines {
    param([int]$Tail = 60)
    $logs = Join-Path (Get-RunFolders) "logs"
    $lines = @()
    foreach ($name in @("dlm.log", "engine.log")) {
        $file = Join-Path $logs $name
        if (Test-Path -LiteralPath $file) {
            $lines += @(Get-Content -LiteralPath $file -Tail $Tail -Encoding UTF8 | ForEach-Object { "[$name] $_" })
        }
    }
    return $lines
}

# Prints what the program wrote to its log and its standard streams, for a run that failed.
function Write-ProgramOutput {
    $folders = Get-RunFolders
    foreach ($file in @(Get-ChildItem -LiteralPath $folders -File -Filter "program-*" -ErrorAction SilentlyContinue | Sort-Object Name)) {
        $content = @(Get-Content -LiteralPath $file.FullName -Tail 40 -Encoding UTF8 -ErrorAction SilentlyContinue)
        if ($content.Count -gt 0) {
            Write-Host "---- $($file.Name) (last $($content.Count) lines)"
            foreach ($line in $content) {
                Write-Host "    $line"
            }
        }
    }
    $log = @(Get-ProgramLogLines -Tail 60)
    if ($log.Count -gt 0) {
        Write-Host "---- the log of the run (last $($log.Count) lines)"
        foreach ($line in $log) {
            Write-Host "    $line"
        }
    }
}

# The variables of the WebView's own in this environment (`WEBKIT_*`, `WEBVIEW2_*`), which the
# program refuses to start with unless the launch names them (Phase 11, subphase 11B; D163,
# point 4), except the two rendering knobs of WebKitGTK that pass.
$script:PassingWebViewVariables = @("WEBKIT_DISABLE_COMPOSITING_MODE", "WEBKIT_DISABLE_DMABUF_RENDERER")

function Get-WebViewEnvironment {
    $found = @()
    foreach ($entry in [Environment]::GetEnvironmentVariables().GetEnumerator()) {
        $name = "$($entry.Key)"
        $upper = $name.ToUpperInvariant()
        if ($upper.StartsWith("WEBKIT_") -or $upper.StartsWith("WEBVIEW2_")) {
            $found += [pscustomobject]@{
                Name   = $name
                Value  = "$($entry.Value)"
                Passes = ($script:PassingWebViewVariables -contains $upper)
            }
        }
    }
    return @($found | Sort-Object Name)
}

# --- The checks and the summary page ----------------------------------------------------------------

function New-CheckList {
    return [pscustomobject]@{
        Passed   = 0
        Failed   = 0
        Failures = (New-Object System.Collections.Generic.List[string])
        Lines    = (New-Object System.Collections.Generic.List[string])
    }
}

function Add-Check {
    param(
        [Parameter(Mandatory)]$List,
        [Parameter(Mandatory)][string]$Name,
        [Parameter(Mandatory)][bool]$Passed,
        [string]$Detail = ""
    )
    $suffix = ""
    if ($Detail) {
        $suffix = "  ($Detail)"
    }
    if ($Passed) {
        $List.Passed += 1
        $line = "ok    $Name$suffix"
    } else {
        $List.Failed += 1
        $List.Failures.Add($Name)
        $line = "FAIL  $Name$suffix"
    }
    $List.Lines.Add($line)
    Write-Host $line
}

function Complete-CheckList {
    param(
        [Parameter(Mandatory)]$List,
        [Parameter(Mandatory)][string]$Title
    )
    $total = $List.Passed + $List.Failed
    if ($List.Failed -eq 0) {
        Write-Host "${Title}: passed ($total checks)"
        return 0
    }
    Write-Host "${Title}: $($List.Failed) of $total checks failed"
    return 1
}

# Appends lines to the summary page of the run of the workflow, where there is one; prints
# nothing elsewhere.
function Write-StepSummary {
    param([Parameter(Mandatory)][AllowEmptyString()][string[]]$Lines)
    if ($env:GITHUB_STEP_SUMMARY) {
        $Lines | Add-Content -LiteralPath $env:GITHUB_STEP_SUMMARY -Encoding UTF8
    }
}

# The checks of a list as a block of the summary page.
function Write-ChecksSummary {
    param([Parameter(Mandatory)]$List, [Parameter(Mandatory)][string]$Title)
    $lines = @("### $Title on $script:SystemName", "", '```text') + @($List.Lines) + @('```', "")
    Write-StepSummary -Lines $lines
}
