<#
.SYNOPSIS
    A second real user at the engine's endpoint, on Linux: refused at the folder, and refused
    at the door once the folder is opened.

.DESCRIPTION
    What the tests of the endpoint prove with a test double of a peer of another user
    (platform-services, endpoint.rs: `a_client_of_another_user_is_refused_at_the_door`,
    `a_client_speaks_to_no_server_of_another_user`), proved here with a real second user of the
    system (Phase 11, subphase 11F; docs/phase-11-plan.md, section 4.9; docs/security.md,
    section 6). The script runs on Linux alone, where the job may make a user: it starts the
    built engine on a folder of this test's own, with the runtime folder of the endpoint named
    (`XDG_RUNTIME_DIR`) in a place every user may enter, so that the folder the engine makes for
    its doors is the one that keeps the second user out; makes a user with `useradd`; and runs
    the command-line client as that user, pointed at the same run and the same runtime folder,
    through `sudo`.

    Three readings: (1) the folder of the endpoint is of mode 0700 and the socket and the lock
    of mode 0600, all of the user who runs the engine; (2) the second user's client is refused
    at the folder by the system (`Permission denied`), with nothing of it reaching the engine;
    (3) with the folder and the socket opened by hand (0755, 0666), as a mistake or another
    program might leave them, the second user's client connects and is refused at the door by
    the engine, which reads whose process connected (`SO_PEERCRED`) and says so in its log, and
    by the client itself, which reads whose process serves before it speaks. Between and after,
    the engine goes on serving the user who runs it. The user and every folder the script made
    are removed at the end, whatever the readings.

    Nothing of it is a check of what the second user may do with a folder of the engine's data,
    which is the system's own protection of the first user's home folder.

.EXAMPLE
    pwsh -NoProfile -File scripts/endpoint-second-user-test.ps1 -Patience 8
#>
[CmdletBinding()]
param(
    # How many times as long as on a developer's machine every wait may last.
    [ValidateRange(1, 60)][double]$Patience = 1
)

. (Join-Path $PSScriptRoot "self-test-common.ps1")
Set-Patience $Patience
$system = Get-SystemName

if ($system -ne "linux") {
    Write-Host "the second user at the endpoint is tried on Linux alone (this is $system): nothing to do"
    exit 0
}
# `useradd` and `userdel` are found by `sudo` on its own path (/usr/sbin).
foreach ($tool in @("sudo", "stat", "id")) {
    if (-not (Get-Command $tool -ErrorAction SilentlyContinue)) {
        Write-Host "FAIL  $tool is not on this system"
        exit 1
    }
}

$checks = New-CheckList
$folders = New-RunFolders -Name "second-user"
$secondUser = "packetloom-second"
# The base of this run outside the home folder, which every user may enter: the runtime folder
# the engine names its doors under, and a copy of the client the second user may run.
$base = Join-Path "/tmp" ("packetloom-second-user-{0}" -f [Guid]::NewGuid().ToString("N").Substring(0, 8))
$runtime = Join-Path $base "runtime"
$bin = Join-Path $base "bin"
$engine = $null
$keeper = $null
$userMade = $false
$engineLog = Join-Path $folders "logs" "engine.log"
Write-Host "a second user at the endpoint, on $system"

# Runs a program with its arguments and the environment given, waits for its end, and returns
# what it said, as Invoke-Cli does for the client of this run.
function Invoke-Native {
    param(
        [Parameter(Mandatory)][string]$Path,
        [string[]]$Arguments = @(),
        [hashtable]$Environment = @{},
        [string]$WorkingDirectory = ""
    )
    $outFile = [IO.Path]::GetTempFileName()
    $errFile = [IO.Path]::GetTempFileName()
    try {
        $process = Start-Native -Path $Path -Arguments $Arguments -Environment $Environment `
            -WorkingDirectory $WorkingDirectory -StandardOutput $outFile -StandardError $errFile
        $null = $process.WaitForExit((Get-Patient 30000))
        if (-not $process.HasExited) {
            Stop-Process -Id $process.Id -Force -ErrorAction SilentlyContinue
            $null = $process.WaitForExit(5000)
        }
        if ($process.HasExited) {
            $process.WaitForExit()
        }
        $out = @(Get-Content -LiteralPath $outFile -Encoding UTF8)
        $err = @(Get-Content -LiteralPath $errFile -Encoding UTF8)
        $said = @()
        if ($out.Count -gt 0) {
            $said += "stdout: " + ($out -join " ")
        }
        if ($err.Count -gt 0) {
            $said += "stderr: " + ($err -join " ")
        }
        if ($said.Count -eq 0) {
            $said += "the program wrote nothing to its standard output or error"
        }
        return [pscustomobject]@{
            ExitCode = $process.ExitCode
            Lines    = $out
            Errors   = $err
            Said     = ($said -join "; ")
        }
    } finally {
        Remove-Item -LiteralPath $outFile, $errFile -ErrorAction SilentlyContinue
    }
}

# The client of this run, as the user who runs this script.
function Invoke-OwnCli {
    param([Parameter(Mandatory)][string[]]$Arguments)
    return Invoke-Native -Path (Get-CliPath) -Arguments (@("--folders", $folders) + $Arguments) `
        -Environment @{ XDG_RUNTIME_DIR = $runtime }
}

# The client of this run, as the second user: the copy of the client the second user may run,
# pointed at the same run and the same runtime folder, from a folder that user may enter.
function Invoke-SecondUserCli {
    param([Parameter(Mandatory)][string[]]$Arguments)
    $client = Join-Path $bin (Split-Path -Leaf (Get-CliPath))
    return Invoke-Native -Path (Get-Command sudo).Source -WorkingDirectory "/tmp" -Arguments (@(
        "--non-interactive", "-H", "-u", $secondUser, "env", "XDG_RUNTIME_DIR=$runtime", $client, "--folders", $folders
    ) + $Arguments)
}

# The mode and the owner of a path, as `stat` prints them: "700 1001".
function Get-ModeAndOwner {
    param([Parameter(Mandatory)][string]$Path)
    return ((& stat -c '%a %u' $Path) -join "").Trim()
}

function Get-EngineLogLines {
    if (Test-Path -LiteralPath $engineLog) {
        return @(Get-Content -LiteralPath $engineLog -Encoding UTF8)
    }
    return @()
}

$exitCode = 1
try {
    $null = New-Item -ItemType Directory -Force -Path $runtime, $bin
    & chmod 755 $base $runtime $bin
    Copy-Item -LiteralPath (Get-CliPath) -Destination $bin
    & chmod 755 (Join-Path $bin (Split-Path -Leaf (Get-CliPath)))
    $ownId = ((& id -u) -join "").Trim()

    # The engine on the folder of this run, its doors under the runtime folder named here.
    $stamp = [DateTime]::UtcNow.ToString("HHmmssfff")
    $engine = Start-Native -Path (Get-BuiltProgram -Name "packetloom-engine") -Arguments @("run", "--folders", $folders) `
        -Environment @{ XDG_RUNTIME_DIR = $runtime } `
        -StandardOutput (Join-Path $folders "program-engine-$stamp.out") `
        -StandardError (Join-Path $folders "program-engine-$stamp.err")
    $socket = Wait-Until -TimeoutMilliseconds (Get-Patient 30000) -Condition {
        if ($engine.HasExited) {
            return "exited"
        }
        $found = @(Get-ChildItem -LiteralPath $runtime -Directory -Force -ErrorAction SilentlyContinue |
            ForEach-Object { Join-Path $_.FullName "main.sock" } | Where-Object { Test-Path -LiteralPath $_ })
        if ($found.Count -eq 1) {
            return $found[0]
        }
        return $null
    }
    if ($socket -eq "exited" -or -not $socket) {
        throw "the engine bound no door under $runtime (exited: $($engine.HasExited))"
    }
    $doorFolder = Split-Path -Parent $socket
    $lock = Join-Path $doorFolder "main.lock"
    # A client of this user's that stays connected for a minute, so that the engine does not end
    # by itself for want of anybody while the second user is tried.
    $keeper = Start-Native -Path (Get-CliPath) -Arguments @("--folders", $folders, "stats", "--follow", "60") `
        -Environment @{ XDG_RUNTIME_DIR = $runtime } `
        -StandardOutput (Join-Path $folders "program-keeper-$stamp.out") `
        -StandardError (Join-Path $folders "program-keeper-$stamp.err")

    # (1) The folder, the socket and the lock: the user's alone.
    $folderMode = Get-ModeAndOwner $doorFolder
    $socketMode = Get-ModeAndOwner $socket
    $lockMode = Get-ModeAndOwner $lock
    Add-Check $checks "the folder of the endpoint is of mode 0700 and the socket and the lock of mode 0600, all of the user who runs the engine" (
        $folderMode -eq "700 $ownId" -and $socketMode -eq "600 $ownId" -and $lockMode -eq "600 $ownId") "folder $folderMode, socket $socketMode, lock $lockMode (user $ownId)"
    $status = Invoke-OwnCli -Arguments @("status", "--json")
    Add-Check $checks "the engine answers the client of the user who runs it" ($status.ExitCode -eq 0) "exit code $($status.ExitCode); $($status.Said)"

    # The second user.
    $made = Invoke-Native -Path (Get-Command sudo).Source -Arguments @(
        "--non-interactive", "useradd", "--create-home", "--shell", "/usr/sbin/nologin", $secondUser)
    if ($made.ExitCode -ne 0) {
        throw "the second user could not be made: $($made.Said)"
    }
    $userMade = $true
    $secondId = Invoke-Native -Path (Get-Command id).Source -Arguments @("-u", $secondUser)
    Add-Check $checks "a second user of the system was made for this run" ($secondId.ExitCode -eq 0 -and $secondId.Lines.Count -eq 1) "$secondUser is user $($secondId.Lines -join '')"

    # (2) Refused at the folder: the system lets nobody but the owner into a folder of mode 0700.
    $linesBefore = @(Get-EngineLogLines).Count
    $atTheFolder = Invoke-SecondUserCli -Arguments @("status")
    $deniedByTheSystem = $atTheFolder.ExitCode -eq 2 -and (($atTheFolder.Errors -join " ") -match "could not be reached: Permission denied")
    Add-Check $checks "the second user's client is refused at the folder of the endpoint by the system" $deniedByTheSystem "exit code $($atTheFolder.ExitCode); $($atTheFolder.Said)"
    Start-Sleep -Milliseconds 300
    $newLines = @(Get-EngineLogLines | Select-Object -Skip $linesBefore)
    $reachedTheDoor = @($newLines | Where-Object { $_ -match "connection to the endpoint" }).Count
    Add-Check $checks "nothing of that attempt reached the engine's door" ($reachedTheDoor -eq 0) "$reachedTheDoor line(s) of the door in the engine's log since the attempt"

    # (3) Refused at the door: with the folder and the socket opened by hand, the second user's
    # client connects, and is refused by the engine and by itself.
    & chmod 755 $doorFolder
    & chmod 666 $socket
    $linesBefore = @(Get-EngineLogLines).Count
    $atTheDoor = Invoke-SecondUserCli -Arguments @("status")
    $deniedByTheClient = $atTheDoor.ExitCode -eq 2 -and (($atTheDoor.Errors -join " ") -match "served by a process of another user")
    Add-Check $checks "with the folder and the socket opened by hand, the second user's client connects and refuses to speak to a server of another user" $deniedByTheClient "exit code $($atTheDoor.ExitCode); $($atTheDoor.Said)"
    $refusedByTheEngine = Wait-Until -TimeoutMilliseconds (Get-Patient 5000) -Condition {
        $since = @(Get-EngineLogLines | Select-Object -Skip $linesBefore)
        $line = @($since | Where-Object { $_ -match "a connection to the endpoint was refused" -and $_ -match "a process of another user connected to the endpoint" }) | Select-Object -First 1
        if ($line) {
            return $line
        }
        return $null
    }
    Add-Check $checks "the engine refused that connection at the door, by the user of the process that connected, and said so in its log" ([bool]$refusedByTheEngine) $(
        if ($refusedByTheEngine) { "$refusedByTheEngine" } else { "no such line in the engine's log within the wait" })
    & chmod 700 $doorFolder
    & chmod 600 $socket

    # The engine goes on serving the user who runs it, after both attempts.
    $status = Invoke-OwnCli -Arguments @("status", "--json")
    Add-Check $checks "the engine goes on answering the client of the user who runs it after both attempts" (
        $status.ExitCode -eq 0 -and -not $engine.HasExited) "exit code $($status.ExitCode); $($status.Said)"
} catch {
    Add-Check $checks "the test ran to its end" $false "$_"
} finally {
    if ($null -ne $engine -and -not $engine.HasExited) {
        try {
            $null = Invoke-OwnCli -Arguments @("shutdown")
        } catch {
            Write-Warning "the engine could not be asked to end: $_"
        }
        $null = $engine.WaitForExit((Get-Patient 15000))
        if (-not $engine.HasExited) {
            Write-Warning "the engine did not end on the request; it is ended by force"
            Stop-ProcessGently -Id $engine.Id
        }
    }
    if ($null -ne $keeper -and -not $keeper.HasExited) {
        Stop-Process -Id $keeper.Id -Force -ErrorAction SilentlyContinue
    }
    if ($userMade) {
        $removed = Invoke-Native -Path (Get-Command sudo).Source -Arguments @("--non-interactive", "userdel", "--remove", $secondUser)
        if ($removed.ExitCode -ne 0) {
            Write-Warning "the second user could not be removed: $($removed.Said)"
        }
    }
    if (Test-Path -LiteralPath $base) {
        Remove-Item -LiteralPath $base -Recurse -Force -ErrorAction SilentlyContinue
    }
}

$exitCode = Complete-CheckList $checks "a second user at the endpoint"
Write-ChecksSummary -List $checks -Title "A second user at the endpoint"
if ($exitCode -ne 0) {
    Write-ProgramOutput
    Write-Host "the folder of this run is kept: $folders"
} else {
    Remove-RunFolders
}
exit $exitCode
