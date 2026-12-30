<#
.SYNOPSIS
    The end-to-end run through the window on Linux, through WebDriver: the first piece.

.DESCRIPTION
    What scripts\desktop-e2e.ps1 proves on Windows through UI Automation, begun on Linux through
    WebDriver (Phase 11, subphase 11E; docs/phase-11-plan.md, section 4.8; docs/roadmap.md,
    D79): `tauri-driver` in front of WebKitWebDriver starts the built program with the
    arguments of a run that keeps to a folder of its own, and this script reads the page through
    the session, as a user would see it, and drives the engine through the command-line client.

    This first piece: the program starts under the driver; the launch names the variables of the
    WebView's own that WebKitWebDriver sets in the program's environment (the program refuses a
    launch that finds one it was not told to keep, D163, point 4: the newest refusal in the log
    of the run says which, and the launch is made again naming every one found so far with
    --webview-environment, and nothing else, up to -MostLaunches times); the page carries the
    title of the bundled document; the page says that the engine is connected; the run keeps to its folder; a
    download added through the client appears on the page's list and completes; the session's
    end ends the program and its engine; and the application's own folders of the user are as
    they were.

    The driver's word in the program's environment (TAURI_WEBVIEW_AUTOMATION, which tauri-driver
    sets through the native driver) has the program start its WebView without the private mode,
    on the folder of the run, since a WebView in the private mode is one no driver can control on
    WebKitGTK (window.rs; D166). A launch that gives no session is written up for the summary
    page of the run: the driver's words, the newest lines of the run's log, whether a program of
    the run is still running, and what the drivers wrote to their standard error.

    What it needs on the machine: `tauri-driver` (cargo install tauri-driver) and WebKitWebDriver
    (the package webkit2gtk-driver), a display (xvfb-run) and a session bus (dbus-run-session).
    Nothing is installed by the script.

.EXAMPLE
    dbus-run-session -- xvfb-run -a -- pwsh -NoProfile -File scripts/desktop-e2e-webdriver.ps1 -Patience 8
#>
[CmdletBinding()]
param(
    # Variables of the WebView's own that are set in this environment on purpose and that the
    # launch is to keep, beside the one the driver sets, which the script finds by itself.
    [string[]]$KeepWebViewEnvironment = @(),
    # The port tauri-driver listens on, and the one it starts the native driver on.
    [int]$Port = 4444,
    [int]$NativePort = 4445,
    # How many launches under the driver are made at most, each naming the variables the
    # refusals before it found.
    [ValidateRange(1, 10)][int]$MostLaunches = 5,
    # How many times as long as on a developer's machine every wait may last.
    [ValidateRange(1, 60)][double]$Patience = 1
)

. (Join-Path $PSScriptRoot "self-test-common.ps1")
Set-Patience $Patience
$system = Get-SystemName

$checks = New-CheckList
$summary = New-Object System.Collections.Generic.List[string]
$ownBefore = Get-OwnFolderState
$folders = New-RunFolders -Name "webdriver"
$downloads = Join-Path $folders "downloads"
$null = New-Item -ItemType Directory -Force -Path $downloads
$driver = $null
$server = $null
$session = $null
$base = "http://127.0.0.1:$Port"
Write-Host "end to end through WebDriver, on $system"

function Find-OnPath {
    param([Parameter(Mandatory)][string]$Name)
    $found = Get-Command $Name -ErrorAction SilentlyContinue
    if ($null -ne $found) {
        return $found.Source
    }
    $cargoBin = Join-Path ([Environment]::GetFolderPath([Environment+SpecialFolder]::UserProfile)) ".cargo" "bin" $Name
    if (Test-Path -LiteralPath $cargoBin) {
        return $cargoBin
    }
    return $null
}

# One request of the WebDriver protocol: the answer's `value`, or a throw with what the driver
# said, which the WebDriver protocol puts into the body of an error.
function Invoke-WebDriver {
    param(
        [Parameter(Mandatory)][string]$Method,
        [Parameter(Mandatory)][string]$Path,
        $Body = $null
    )
    $request = @{ Method = $Method; Uri = "$base$Path"; TimeoutSec = (Get-Patient 60) }
    if ($null -ne $Body) {
        $request.Body = ($Body | ConvertTo-Json -Depth 12 -Compress)
        $request.ContentType = "application/json"
    }
    try {
        $answer = Invoke-RestMethod @request
        return $answer.value
    } catch {
        $said = "$($_.Exception.Message)"
        if ($_.ErrorDetails -and $_.ErrorDetails.Message) {
            $said = "$($_.ErrorDetails.Message)"
        }
        throw "WebDriver $Method $Path failed: $said"
    }
}

# The programs of this run that are running: started by the driver with the run's folder named.
function Get-RunningPrograms {
    return @(Get-NamedProcesses -Name $script:ProgramName | Where-Object { $_.CommandLine.Contains($folders) })
}

# Starts a session on the built program with `Arguments`: the session's id, or the driver's
# words where none could be started. `RefusalsBefore` is how many refusals the log of the run
# held before this launch: a launch the program refuses ends before the driver can connect to
# it, and WebKitWebDriver then answers nothing at all (its attempts to connect stop without a
# word once the program is gone), so the request is given up here as soon as the log holds a
# refusal more and no program of this run is running, rather than at the request's timeout.
function New-ProgramSession {
    param([string[]]$Arguments, [int]$RefusalsBefore = 0)
    $capabilities = @{
        capabilities = @{
            alwaysMatch = @{
                "tauri:options" = @{
                    application = (Get-ProgramPath)
                    args        = @($Arguments)
                }
            }
        }
    }
    $client = [System.Net.Http.HttpClient]::new()
    $cancel = [System.Threading.CancellationTokenSource]::new()
    try {
        $client.Timeout = [TimeSpan]::FromMilliseconds((Get-Patient 30000))
        $content = [System.Net.Http.StringContent]::new(
            ($capabilities | ConvertTo-Json -Depth 12 -Compress), [System.Text.Encoding]::UTF8, "application/json")
        $request = $client.PostAsync("$base/session", $content, $cancel.Token)
        $refused = $null
        while (-not $request.IsCompleted) {
            $refusals = @(Get-RefusedVariables)
            if ($refusals.Count -gt $RefusalsBefore -and @(Get-RunningPrograms).Count -eq 0) {
                # Refused, and the program gone: a moment for an answer, then the request is given up.
                try { $null = $request.Wait((Get-Patient 2000)) } catch { }
                if (-not $request.IsCompleted) {
                    $cancel.Cancel()
                    $refused = $refusals[-1]
                    break
                }
            }
            Start-Sleep -Milliseconds 250
        }
        if ($null -ne $refused) {
            return [pscustomobject]@{ Id = $null; Error = "the launch was refused for $refused, and the driver answered nothing" }
        }
        if ($request.IsFaulted -or $request.IsCanceled) {
            $reason = if ($request.Exception) { $request.Exception.GetBaseException().Message } else { "no answer" }
            return [pscustomobject]@{ Id = $null; Error = "WebDriver POST /session failed: $reason" }
        }
        $answer = $request.Result
        $body = $answer.Content.ReadAsStringAsync().Result
        # The answer's `value`: a session's id, or the error and the message of the protocol.
        $value = $null
        try { $value = ($body | ConvertFrom-Json).value } catch { }
        $sessionId = if ($null -ne $value -and $value.PSObject.Properties['sessionId']) { "$($value.sessionId)" } else { "" }
        if ($answer.IsSuccessStatusCode -and $sessionId) {
            return [pscustomobject]@{ Id = $sessionId; Error = $null }
        }
        $said = "HTTP $([int]$answer.StatusCode): $body"
        if ($null -ne $value -and $value.PSObject.Properties['error']) {
            $message = if ($value.PSObject.Properties['message']) { "$($value.message)" } else { "" }
            $said = "$($value.error): $message"
        }
        return [pscustomobject]@{ Id = $null; Error = "WebDriver POST /session failed: $said" }
    } catch {
        return [pscustomobject]@{ Id = $null; Error = "WebDriver POST /session failed: $_" }
    } finally {
        $cancel.Dispose()
        $client.Dispose()
    }
}

function Get-PageText {
    param([Parameter(Mandatory)][string]$SessionId)
    return "$(Invoke-WebDriver -Method Post -Path "/session/$SessionId/execute/sync" -Body @{ script = "return document.body.innerText;"; args = @() })"
}

# The title the bundled document gives the page (apps/desktop/index.html). What WebDriver reads
# as the title is the document's (`document.title`), not the window's: the window is named after
# the product by the program (window.rs, `product_name`), which no WebDriver reads; the second
# reading of the Linux job (ci #126) compared the one with the other.
function Get-DocumentTitle {
    $index = Join-Path (Get-RepositoryRoot) "apps" "desktop" "index.html"
    $html = Get-Content -LiteralPath $index -Raw -Encoding UTF8
    if ($html -match '<title>([^<]*)</title>') {
        return $Matches[1].Trim()
    }
    throw "no <title> in $index"
}

# The variables of the WebView's own that the refused launches of this run named, from the log of
# the run, the oldest first: every launch writes to the same log, so the newest is the last.
function Get-RefusedVariables {
    $log = Join-Path $folders "logs" "dlm.log"
    if (-not (Test-Path -LiteralPath $log)) {
        return @()
    }
    $found = @()
    foreach ($line in @(Get-Content -LiteralPath $log -Encoding UTF8 -ErrorAction SilentlyContinue)) {
        if ($line -match 'refusal=([A-Za-z0-9_]+) is set in the environment') {
            $found += $Matches[1]
        }
    }
    return $found
}

# What a launch that gave no session leaves to read, printed and put on the summary page of the
# run: the driver's words, whether a program of this run is still running, the newest lines of
# the run's log, and what tauri-driver and WebKitWebDriver wrote to their standard error (the
# native driver inherits tauri-driver's, and the program the native driver's, so the one file
# holds all three; the native driver's standard output is closed by tauri-driver).
function Write-LaunchDiagnostics {
    param([Parameter(Mandatory)][string]$Said)
    $lines = New-Object System.Collections.Generic.List[string]
    $lines.Add("the driver said: $Said")
    $running = @(Get-RunningPrograms)
    if ($running.Count -gt 0) {
        $lines.Add("the program of this run is still running: process " + (@($running | ForEach-Object { $_.Id }) -join ", "))
    } else {
        $lines.Add("no program of this run is running: it ended, or never started (it is the native driver's child, whose exit code no driver reports; a launch the program refuses ends with exit code 2 and says why in the log)")
    }
    $log = Join-Path $folders "logs" "dlm.log"
    if (Test-Path -LiteralPath $log) {
        $tail = @(Get-Content -LiteralPath $log -Tail 40 -Encoding UTF8 -ErrorAction SilentlyContinue)
        $lines.Add("---- logs/dlm.log (last $($tail.Count) lines)")
        foreach ($line in $tail) {
            $lines.Add("    $line")
        }
    } else {
        $lines.Add("---- logs/dlm.log: not written")
    }
    foreach ($name in @("tauri-driver.err", "tauri-driver.out")) {
        $file = Join-Path $folders $name
        $tail = @(if (Test-Path -LiteralPath $file) { Get-Content -LiteralPath $file -Tail 40 -Encoding UTF8 -ErrorAction SilentlyContinue })
        $lines.Add("---- $name (last $($tail.Count) lines)")
        foreach ($line in $tail) {
            $lines.Add("    $line")
        }
    }
    $hidden = @($lines | ForEach-Object { Hide-UserFolder $_ })
    foreach ($line in $hidden) {
        Write-Host "      $line"
    }
    Write-StepSummary -Lines (@("#### A launch under the driver that gave no session, on $system", "", '```text') + $hidden + @('```', ""))
}

$exitCode = 1
try {
    $driverPath = Find-OnPath -Name "tauri-driver"
    $nativeDriver = if ($system -eq "linux") { Find-OnPath -Name "WebKitWebDriver" } else { $null }
    Add-Check $checks "tauri-driver and the native driver of this system are there" (
        $null -ne $driverPath -and ($system -ne "linux" -or $null -ne $nativeDriver)) "tauri-driver: $driverPath; native: $nativeDriver"
    if ($null -eq $driverPath -or ($system -eq "linux" -and $null -eq $nativeDriver)) {
        throw "the drivers are not there; nothing can be started"
    }

    # The driver, with the switch that makes the program honour its diagnostic arguments in its
    # environment, which the driver hands down to the program; the word of automation that
    # tauri-driver gives the native driver (TAURI_WEBVIEW_AUTOMATION, the name Tauri 2 reads, and
    # TAURI_AUTOMATION of Tauri 1 beside it; tauri-driver 2.2.0, src/webdriver.rs) is given here
    # too, for a driver that leaves it out: the program reads it with the switch, and lets the
    # driver control its WebView.
    $driver = Start-Native -Path $driverPath -Arguments @("--port", "$Port", "--native-port", "$NativePort") `
        -StandardOutput (Join-Path $folders "tauri-driver.out") -StandardError (Join-Path $folders "tauri-driver.err") `
        -Environment @{ DLM_DIAGNOSTICS = "1"; TAURI_WEBVIEW_AUTOMATION = "true" }
    $ready = Wait-Until -TimeoutMilliseconds (Get-Patient 20000) -IntervalMilliseconds 250 -Condition {
        if ($driver.HasExited) {
            return $false
        }
        try {
            $null = Invoke-RestMethod -Method Get -Uri "$base/status" -TimeoutSec 5
            return $true
        } catch {
            return $false
        }
    }
    Add-Check $checks "tauri-driver answers on its port" ([bool]$ready) "port $Port$(if ($driver.HasExited) { "; the driver ended with exit code $($driver.ExitCode)" })"
    if (-not $ready) {
        throw "the driver did not answer"
    }

    $server = Start-FileServer
    $keptVariables = @()
    foreach ($name in $KeepWebViewEnvironment) {
        $keptVariables += @("--webview-environment", $name)
    }

    # The launches under the driver, up to $MostLaunches: a launch is refused where the driver
    # sets a variable of the WebView's own in the program's environment that the launch did not
    # name, and the newest refusal in the log of the run names it; the next launch names every
    # variable found so far, and nothing else. A launch that gives no session and no new refusal
    # is the last, whatever the count: what it left is written up for the summary page.
    $named = @()
    $launches = 0
    $attempt = $null
    while ($launches -lt $MostLaunches) {
        $launches += 1
        $arguments = @("--folders", $folders) + $keptVariables
        foreach ($name in $named) {
            $arguments += @("--webview-environment", $name)
        }
        $refusalsBefore = @(Get-RefusedVariables).Count
        $attempt = New-ProgramSession -Arguments $arguments -RefusalsBefore $refusalsBefore
        if ($null -ne $attempt.Id) {
            break
        }
        $refusals = @(Get-RefusedVariables)
        $newest = if ($refusals.Count -gt $refusalsBefore) { $refusals[-1] } else { $null }
        if ($null -eq $newest -or $named -contains $newest) {
            break
        }
        $named += $newest
        if ($launches -lt $MostLaunches) {
            $summary.Add("Launch $launches was refused: WebKitWebDriver sets $newest in the program's environment; the next launch names it (--webview-environment $newest).")
            Write-Host "env   launch $launches was refused for $newest; the next launch names it"
        } else {
            $summary.Add("Launch $launches was refused: WebKitWebDriver sets $newest in the program's environment; no launch is left to name it (-MostLaunches $MostLaunches).")
            Write-Host "env   launch $launches was refused for $newest; no launch is left to name it"
        }
    }
    $session = $attempt
    if ($named.Count -gt 0) {
        Add-Check $checks "a launch the driver refuses names the variable of the WebView's own the driver sets" $true (
            "$($named -join ', '); $launches launch(es)")
    } else {
        Add-Check $checks "the driver sets no variable of the WebView's own that the launch had to name" ($null -ne $session.Id) $(
            if ($null -ne $session.Id) { "the first launch was taken" } else { "no refusal in the log; the driver said: $($session.Error)" })
        if ($null -ne $session.Id) {
            $summary.Add("WebKitWebDriver set no variable of the WebView's own that the launch had to name.")
        }
    }
    Add-Check $checks "the program starts under the driver, on the folder of this run" ($null -ne $session.Id) $(
        if ($null -ne $session.Id) { "session $($session.Id), launch $launches" } else { $session.Error })
    if ($null -eq $session.Id) {
        Write-LaunchDiagnostics -Said "$($session.Error)"
        throw "no session could be started in $launches launch(es)"
    }
    $id = $session.Id
    $summary.Add("The program started under the driver at launch $launches (session $id).")

    $expectedTitle = Get-DocumentTitle
    $title = "$(Invoke-WebDriver -Method Get -Path "/session/$id/title")"
    Add-Check $checks "the page carries the title of the bundled document" ($title -eq $expectedTitle) "title: $title; index.html: $expectedTitle"
    $script:pageText = ""
    $connected = Wait-WhileServing -Server $server -TimeoutMilliseconds (Get-Patient 60000) -Condition {
        $script:pageText = Get-PageText -SessionId $id
        $script:pageText -like "*Engine: connected*"
    }
    Add-Check $checks "the page says that the engine is connected" ([bool]$connected) $(
        if ($connected) { "" } else { "the page reads: " + ($script:pageText -replace "\s+", " ").Substring(0, [Math]::Min(200, $script:pageText.Length)) })
    Add-Check $checks "the run keeps its database and its log in the folder of this run" (
        (Test-Path -LiteralPath (Join-Path $folders "data" "dlm.sqlite3")) -and (Test-Path -LiteralPath (Join-Path $folders "logs" "dlm.log")))

    # A download through the client appears on the page's list, and completes.
    $added = Invoke-Cli -Arguments @("add", $server.Url, "--folder", $downloads, "--name", "file.bin", "--json")
    $downloadId = $null
    if ($null -ne $added.Json -and $null -ne $added.Json.id) {
        $downloadId = [int]$added.Json.id
    }
    Add-Check $checks "a download is added through the client" ($null -ne $downloadId) $(
        if ($null -ne $downloadId) { "download $downloadId" } else { "exit code $($added.ExitCode): $(($added.Errors + $added.Lines) -join ' ')" })
    $listed = Wait-WhileServing -Server $server -TimeoutMilliseconds (Get-Patient 60000) -Condition {
        $script:pageText = Get-PageText -SessionId $id
        $script:pageText -like "*file.bin*"
    }
    Add-Check $checks "the page lists the download" ([bool]$listed)
    $state = "(not added)"
    if ($null -ne $downloadId) {
        $script:LastState = "(not listed)"
        $ended = Wait-WhileServing -Server $server -TimeoutMilliseconds (Get-Patient 60000) -Condition {
            $rows = Invoke-Cli -Arguments @("list", "--length", "10", "--json")
            if ($null -ne $rows.Json) {
                $row = @($rows.Json.rows | Where-Object { $_.id -eq $downloadId }) | Select-Object -First 1
                if ($null -ne $row) {
                    $script:LastState = $row.state
                    if ($row.state -in @("completed", "failed", "needs_attention", "stopped")) {
                        return $row.state
                    }
                }
            }
            return $null
        }
        $state = if ($ended) { $ended } else { "still $($script:LastState) after the wait" }
    }
    $file = Join-Path $downloads "file.bin"
    $digest = if (Test-Path -LiteralPath $file) { Get-DigestOfFile -Path $file } else { "" }
    Add-Check $checks "the download completed, and the file has the bytes the server holds" (
        $state -eq "completed" -and $digest -eq (Get-FileDigest)) "state $state; served $($server.Served) request(s)"
    $pageAfter = Get-PageText -SessionId $id
    $summary.Add("")
    $summary.Add("The page, as the session reads it after the download:")
    foreach ($line in (($pageAfter -split "`r?`n") | Where-Object { $_.Trim() } | Select-Object -First 40)) {
        $summary.Add("    $line")
    }

    # The session's end ends the program, and its engine with it.
    $null = Invoke-WebDriver -Method Delete -Path "/session/$id"
    $session = $null
    $programsGone = Wait-Until -TimeoutMilliseconds (Get-Patient 15000) -Condition {
        @(Get-RunningPrograms).Count -eq 0
    }
    $enginesGone = Wait-Until -TimeoutMilliseconds (Get-Patient 15000) -Condition { @(Get-RunningEngines).Count -eq 0 }
    Add-Check $checks "the session's end ended the program and its engine" ([bool]$programsGone -and [bool]$enginesGone)
} catch {
    Add-Check $checks "the test ran to its end" $false "$_"
} finally {
    if ($null -ne $session -and $null -ne $session.Id) {
        try { $null = Invoke-WebDriver -Method Delete -Path "/session/$($session.Id)" } catch { }
    }
    foreach ($left in @(Get-RunningPrograms)) {
        Write-Warning "the program of this run ($($left.Id)) is still running and is ended"
        Stop-ProcessGently -Id $left.Id
    }
    foreach ($engine in @(Get-RunningEngines)) {
        Write-Warning "an engine of this run ($($engine.Id)) is still running and is ended by force"
        Stop-ProcessGently -Id $engine.Id
    }
    if ($null -ne $driver -and -not $driver.HasExited) {
        Stop-ProcessGently -Id $driver.Id
    }
    foreach ($native in @(Get-NamedProcesses -Name "WebKitWebDriver")) {
        Stop-ProcessGently -Id $native.Id
    }
    Stop-FileServer -Server $server
}

Add-OwnFolderCheck $checks $ownBefore
$exitCode = Complete-CheckList $checks "end to end through WebDriver"
Write-ChecksSummary -List $checks -Title "End to end through WebDriver"
if ($summary.Count -gt 0) {
    Write-StepSummary -Lines (@('```text') + @($summary) + @('```', ""))
}
if ($exitCode -ne 0) {
    Write-ProgramOutput
    foreach ($name in @("tauri-driver.out", "tauri-driver.err")) {
        $file = Join-Path $folders $name
        if (Test-Path -LiteralPath $file) {
            $content = @(Get-Content -LiteralPath $file -Tail 40 -Encoding UTF8)
            if ($content.Count -gt 0) {
                Write-Host "---- $name (last $($content.Count) lines)"
                foreach ($line in $content) {
                    Write-Host "    $line"
                }
            }
        }
    }
    Write-Host "the folder of this run is kept: $folders"
} else {
    Remove-RunFolders
}
exit $exitCode
