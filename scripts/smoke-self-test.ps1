<#
.SYNOPSIS
    The smoke test in its self-driven form, which runs on every system.

.DESCRIPTION
    What scripts\smoke-test.ps1 proves on Windows through UI Automation, as far as it can be
    proved with nothing of the window read (Phase 11, subphase 11E; docs/phase-11-plan.md,
    section 4.8): the built program starts on a folder of this test's own, its engine runs beside
    it, its page loads and connects to the engine (the timing report the program writes once its
    interface is ready), the engine answers the command-line client at the endpoint of the run,
    a download from a server of this script's own on the loopback interface is added through the
    client and completes with the bytes the server holds, the window was handed the events of
    that download (the delivery report, which counts what crossed the pipe to the page while the
    window was open: docs/roadmap.md, D163, point 3), the program quits on the word and its
    engine ends with it, and the application's own folders of the user are as they were.

    What this form cannot judge, the Windows script keeps judging there: the tray's icon, the
    dialogs of the system, what the window shows. On Linux the program needs a display
    (xvfb-run) and a session bus (dbus-run-session) for the word that quits it.

.EXAMPLE
    pwsh -NoProfile -File scripts/smoke-self-test.ps1 -Patience 8
#>
[CmdletBinding()]
param(
    # Variables of the WebView's own that are set in this environment on purpose and that the
    # launch is to keep (see scripts/isolation-self-test.ps1).
    [string[]]$KeepWebViewEnvironment = @(),
    # How many times as long as on a developer's machine every wait may last.
    [ValidateRange(1, 60)][double]$Patience = 1
)

. (Join-Path $PSScriptRoot "self-test-common.ps1")
Set-Patience $Patience
$system = Get-SystemName

$checks = New-CheckList
$ownBefore = Get-OwnFolderState
$folders = New-RunFolders -Name "smoke"
$downloads = Join-Path $folders "downloads"
$null = New-Item -ItemType Directory -Force -Path $downloads
$timingReport = Join-Path $folders "timing-report.json"
$deliveryReport = Join-Path $folders "delivery-report.json"
$program = $null
$listener = $null
Write-Host "smoke test, self-driven, on $system"

$keptVariables = @()
foreach ($name in $KeepWebViewEnvironment) {
    $keptVariables += @("--webview-environment", $name)
}
foreach ($variable in @(Get-WebViewEnvironment)) {
    $standing = if ($variable.Passes) { "passes" } elseif ($KeepWebViewEnvironment -contains $variable.Name) { "kept, named by this run" } else { "refused by the program unless named" }
    Write-Host "env   $($variable.Name) is set ($standing)"
}

# The file the download fetches: two mebibytes drawn once from a seeded generator, so that the
# server holds no file and the script knows the digest of the whole.
$fileLength = 2 * 1024 * 1024
$content = New-Object byte[] $fileLength
(New-Object System.Random 4747).NextBytes($content)
$sha256 = [System.Security.Cryptography.SHA256]::Create()
$script:LastState = "(not listed)"
$expectedDigest = ([BitConverter]::ToString($sha256.ComputeHash($content)) -replace "-", "").ToLowerInvariant()

# A server of this script's own on the loopback interface, which answers the one file, whole or
# from a byte on (a range of the form `bytes=<first>-`), and nothing else.
function Start-FileServer {
    foreach ($attempt in 1..20) {
        $port = Get-Random -Minimum 49152 -Maximum 65536
        $candidate = New-Object System.Net.HttpListener
        $candidate.Prefixes.Add("http://127.0.0.1:$port/")
        try {
            $candidate.Start()
            return [pscustomobject]@{ Listener = $candidate; Port = $port; Served = 0 }
        } catch {
            $candidate.Close()
        }
    }
    throw "No port of the loopback interface could be taken for the file server in 20 attempts."
}

function Send-Answer {
    param($Server, $Context)
    $request = $Context.Request
    $response = $Context.Response
    try {
        if ($request.Url.AbsolutePath -ne "/file.bin") {
            $response.StatusCode = 404
            $response.Close()
            return
        }
        $from = 0
        $range = $request.Headers["Range"]
        if ($range -and $range -match '^bytes=(\d+)-$') {
            $from = [int]$Matches[1]
            $response.StatusCode = 206
            $response.AddHeader("Content-Range", "bytes $from-$($fileLength - 1)/$fileLength")
        } else {
            $response.StatusCode = 200
        }
        $response.AddHeader("Accept-Ranges", "bytes")
        $response.ContentType = "application/octet-stream"
        $response.ContentLength64 = $fileLength - $from
        if ($request.HttpMethod -ne "HEAD") {
            $response.OutputStream.Write($content, $from, $fileLength - $from)
        }
        $response.Close()
        $Server.Served += 1
    } catch {
        try { $response.Abort() } catch { }
    }
}

# Answers what has arrived at the server, without blocking: called from every wait loop.
function Update-FileServer {
    param($Server)
    while ($true) {
        if ($null -eq $Server.Pending) {
            $Server | Add-Member -NotePropertyName Pending -NotePropertyValue $Server.Listener.GetContextAsync() -Force
        }
        if (-not $Server.Pending.IsCompleted) {
            return
        }
        $task = $Server.Pending
        $Server.Pending = $null
        if ($task.IsCompletedSuccessfully) {
            Send-Answer -Server $Server -Context $task.Result
        }
    }
}

function Wait-WhileServing {
    param([Parameter(Mandatory)]$Server, [Parameter(Mandatory)][int]$TimeoutMilliseconds, [Parameter(Mandatory)][scriptblock]$Condition)
    $deadline = [DateTime]::UtcNow.AddMilliseconds($TimeoutMilliseconds)
    while ($true) {
        Update-FileServer -Server $Server
        $result = & $Condition
        if ($result) {
            return $result
        }
        if ([DateTime]::UtcNow -ge $deadline) {
            return $null
        }
        Start-Sleep -Milliseconds 100
    }
}

$exitCode = 1
try {
    $server = Start-FileServer
    $server | Add-Member -NotePropertyName Pending -NotePropertyValue $null
    $listener = $server.Listener
    $url = "http://127.0.0.1:$($server.Port)/file.bin"

    # The program starts, and its interface is ready: the timing report says when.
    $program = Start-Program -Arguments (@(
        "--timing-report", $timingReport,
        "--delivery-report", $deliveryReport
    ) + $keptVariables)
    $watch = [Diagnostics.Stopwatch]::StartNew()
    $ready = Wait-WhileServing -Server $server -TimeoutMilliseconds (Get-Patient 60000) -Condition {
        (Test-Path -LiteralPath $timingReport) -or $program.HasExited
    }
    $timings = $null
    if (Test-Path -LiteralPath $timingReport) {
        $timings = Get-Content -LiteralPath $timingReport -Raw | ConvertFrom-Json
    }
    $interfaceReady = $null -ne $timings -and $null -ne $timings.milliseconds.interface_ready
    Add-Check $checks "the program started, its page loaded and its interface connected to the engine" $interfaceReady $(
        if ($interfaceReady) {
            "engine ready at $([Math]::Round($timings.milliseconds.engine_ready)) ms, window at $([Math]::Round($timings.milliseconds.window_created)), page at $([Math]::Round($timings.milliseconds.page_loaded)), interface at $([Math]::Round($timings.milliseconds.interface_ready))"
        } elseif ($program.HasExited) {
            "the program ended with exit code $($program.ExitCode) after $([Math]::Round($watch.Elapsed.TotalSeconds, 1)) s"
        } else {
            "no timing report within $([Math]::Round($watch.Elapsed.TotalSeconds, 1)) s"
        })
    Add-Check $checks "it keeps its database and its log in the folder of this run" (
        (Test-Path -LiteralPath (Join-Path $folders "data" "dlm.sqlite3")) -and (Test-Path -LiteralPath (Join-Path $folders "logs" "dlm.log")))

    # The engine answers the command-line client at the endpoint of this run.
    $status = Invoke-Cli -Arguments @("status", "--json")
    $capabilities = @()
    if ($null -ne $status.Json -and $null -ne $status.Json.hello) {
        $capabilities = @($status.Json.hello.capabilities)
    }
    Add-Check $checks "the engine of the run answers the command-line client and serves downloads" (
        $status.ExitCode -eq 0 -and $capabilities -contains "downloads") $(
        if ($status.ExitCode -eq 0 -and $null -ne $status.Json) { "engine $($status.Json.hello.engine_version), capabilities: $($capabilities -join ', ')" } else { "exit code $($status.ExitCode): $(($status.Errors + $status.Lines) -join ' ')" })

    # A download from the server of this script, added through the client, completes with the
    # bytes the server holds.
    $added = Invoke-Cli -Arguments @("add", $url, "--folder", $downloads, "--name", "file.bin", "--json")
    $id = $null
    if ($null -ne $added.Json -and $null -ne $added.Json.id) {
        $id = [int]$added.Json.id
    }
    Add-Check $checks "a download from a server on the loopback interface is added through the client" ($null -ne $id) $(
        if ($null -ne $id) { "download $id" } else { "exit code $($added.ExitCode): $(($added.Errors + $added.Lines) -join ' ')" })
    $state = "(not added)"
    if ($null -ne $id) {
        $completed = Wait-WhileServing -Server $server -TimeoutMilliseconds (Get-Patient 60000) -Condition {
            $listed = Invoke-Cli -Arguments @("list", "--length", "10", "--json")
            if ($null -ne $listed.Json) {
                $row = @($listed.Json.rows | Where-Object { $_.id -eq $id }) | Select-Object -First 1
                if ($null -ne $row) {
                    $script:LastState = $row.state
                    if ($row.state -in @("completed", "failed", "needs_attention", "stopped")) {
                        return $row.state
                    }
                }
            }
            return $null
        }
        $state = if ($completed) { $completed } else { "still $($script:LastState) after the wait" }
    }
    $file = Join-Path $downloads "file.bin"
    $digest = ""
    if (Test-Path -LiteralPath $file) {
        $digest = ([BitConverter]::ToString($sha256.ComputeHash([IO.File]::ReadAllBytes($file))) -replace "-", "").ToLowerInvariant()
    }
    Add-Check $checks "the download completed, and the file has the bytes the server holds" (
        $state -eq "completed" -and $digest -eq $expectedDigest) "state $state; served $($server.Served) request(s); digest $(if ($digest -eq $expectedDigest) { 'matches' } else { 'differs or no file' })"
} catch {
    Add-Check $checks "the test ran to its end" $false "$_"
} finally {
    if ($null -ne $program) {
        $enginesEnded = Stop-Program -Process $program
        Add-Check $checks "the program quit on the word, and its engine ended with it" ($program.HasExited -and $enginesEnded) "exit code $($program.ExitCode)"
    }
    if ($null -ne $listener) {
        try { $listener.Stop(); $listener.Close() } catch { }
    }
}

# What crossed the pipe to the page while the window was open: the delivery report, written when
# the program ended (D163, point 3: the reading of a visible window on this system; a hidden or
# minimised window is read where a window can be minimised, which the runners cannot).
$delivered = @{}
if (Test-Path -LiteralPath $deliveryReport) {
    $report = Get-Content -LiteralPath $deliveryReport -Raw | ConvertFrom-Json
    foreach ($row in @($report.events)) {
        $delivered[$row.event] = [long]$row.delivered
    }
    Write-Host ("        {0,-28} {1,10} {2,14}" -f "event", "delivered", "not delivered")
    foreach ($row in @($report.events | Sort-Object event)) {
        Write-Host ("        {0,-28} {1,10} {2,14}" -f $row.event, $row.delivered, $row.not_delivered)
    }
    Write-Host "        subscriptions of the page: $($report.subscriptions)"
}
$followed = ($delivered["download.added"] -ge 1) -and ($delivered["download.updated"] -ge 1)
Add-Check $checks "the window was handed the events of the download while it was open" $followed $(
    if (Test-Path -LiteralPath $deliveryReport) { "added $($delivered['download.added']), updated $($delivered['download.updated']), progress $($delivered['download.progress'])" } else { "no delivery report" })

Add-OwnFolderCheck $checks $ownBefore
$exitCode = Complete-CheckList $checks "smoke test, self-driven"
Write-ChecksSummary -List $checks -Title "Smoke test, self-driven"
if ($exitCode -ne 0) {
    Write-ProgramOutput
    Write-Host "the folder of this run is kept: $folders"
} else {
    Remove-RunFolders
}
exit $exitCode
