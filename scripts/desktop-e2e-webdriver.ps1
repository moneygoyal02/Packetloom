<#
.SYNOPSIS
    The end-to-end run through the window on Linux, through WebDriver: the first piece.

.DESCRIPTION
    What scripts\desktop-e2e.ps1 proves on Windows through UI Automation, begun on Linux through
    WebDriver (Phase 11, subphase 11E; docs/phase-11-plan.md, section 4.8; docs/roadmap.md,
    D79): `tauri-driver` in front of WebKitWebDriver starts the built program with the
    arguments of a run that keeps to a folder of its own, and this script reads the page through
    the session, as a user would see it, and drives the engine through the command-line client.

    This first piece: the program starts under the driver; the launch names the variable of the
    WebView's own that WebKitWebDriver sets in the program's environment (the program refuses a
    launch that finds one it was not told to keep, D163, point 4: the refusal in the log of the
    run says which, and the launch is made again naming it with --webview-environment, and
    nothing else); the window has the program's title; the page says that the engine is
    connected; the run keeps to its folder; a download added through the client appears on the
    page's list and completes; the session's end ends the program and its engine; and the
    application's own folders of the user are as they were.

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

# Starts a session on the built program with `Arguments`: the session's id, or the driver's
# words where none could be started.
function New-ProgramSession {
    param([string[]]$Arguments)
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
    try {
        $value = Invoke-WebDriver -Method Post -Path "/session" -Body $capabilities
        return [pscustomobject]@{ Id = "$($value.sessionId)"; Error = $null }
    } catch {
        return [pscustomobject]@{ Id = $null; Error = "$_" }
    }
}

function Get-PageText {
    param([Parameter(Mandatory)][string]$SessionId)
    return "$(Invoke-WebDriver -Method Post -Path "/session/$SessionId/execute/sync" -Body @{ script = "return document.body.innerText;"; args = @() })"
}

# The variable of the WebView's own that a refused launch named, from the log of the run.
function Get-RefusedVariable {
    $log = Join-Path $folders "logs" "dlm.log"
    if (-not (Test-Path -LiteralPath $log)) {
        return $null
    }
    foreach ($line in @(Get-Content -LiteralPath $log -Encoding UTF8)) {
        if ($line -match 'refusal=([A-Za-z0-9_]+) is set in the environment') {
            return $Matches[1]
        }
    }
    return $null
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
    # tauri-driver gives the native driver is given here too, for a driver that leaves it out.
    $driver = Start-Native -Path $driverPath -Arguments @("--port", "$Port", "--native-port", "$NativePort") `
        -StandardOutput (Join-Path $folders "tauri-driver.out") -StandardError (Join-Path $folders "tauri-driver.err") `
        -Environment @{ DLM_DIAGNOSTICS = "1"; TAURI_AUTOMATION = "true" }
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
    $arguments = @("--folders", $folders) + $keptVariables

    # The first launch under the driver: refused where the driver sets a variable of the
    # WebView's own in the program's environment, which the log of the run then names; the
    # launch is made again naming that one, and nothing else.
    $first = New-ProgramSession -Arguments $arguments
    $named = $null
    if ($null -eq $first.Id) {
        $named = Get-RefusedVariable
        Add-Check $checks "a launch the driver refuses names the variable of the WebView's own the driver sets" (
            $null -ne $named) $(if ($null -ne $named) { $named } else { "no refusal in the log; the driver said: $($first.Error)" })
        if ($null -ne $named) {
            $summary.Add("WebKitWebDriver sets $named in the program's environment; the launch keeps it by naming it (--webview-environment $named).")
            Write-Host "env   the driver sets $named; the launch is made again naming it"
            $arguments += @("--webview-environment", $named)
            $session = New-ProgramSession -Arguments $arguments
        } else {
            $session = $first
        }
    } else {
        $session = $first
        Add-Check $checks "the driver sets no variable of the WebView's own that the launch had to name" $true "the first launch was taken"
        $summary.Add("WebKitWebDriver set no variable of the WebView's own that the launch had to name.")
    }
    Add-Check $checks "the program starts under the driver, on the folder of this run" ($null -ne $session.Id) $(
        if ($null -ne $session.Id) { "session $($session.Id)" } else { $session.Error })
    if ($null -eq $session.Id) {
        throw "no session could be started"
    }
    $id = $session.Id

    $title = "$(Invoke-WebDriver -Method Get -Path "/session/$id/title")"
    Add-Check $checks "the window has the program's title" ($title -like "*Packetloom*") "title: $title"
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
        @(Get-NamedProcesses -Name "packetloom" | Where-Object { $_.CommandLine.Contains($folders) }).Count -eq 0
    }
    $enginesGone = Wait-Until -TimeoutMilliseconds (Get-Patient 15000) -Condition { @(Get-RunningEngines).Count -eq 0 }
    Add-Check $checks "the session's end ended the program and its engine" ([bool]$programsGone -and [bool]$enginesGone)
} catch {
    Add-Check $checks "the test ran to its end" $false "$_"
} finally {
    if ($null -ne $session -and $null -ne $session.Id) {
        try { $null = Invoke-WebDriver -Method Delete -Path "/session/$($session.Id)" } catch { }
    }
    foreach ($left in @(Get-NamedProcesses -Name "packetloom" | Where-Object { $_.CommandLine.Contains($folders) })) {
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
