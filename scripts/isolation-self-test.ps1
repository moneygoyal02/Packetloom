<#
.SYNOPSIS
    The page isolation self-test in its self-driven form, which runs on every system.

.DESCRIPTION
    What scripts\isolation-test.ps1 proves on Windows through UI Automation, proved here with
    nothing of the window read (Phase 11, subphase 11E; docs/phase-11-plan.md, section 4.8): the
    script listens on the loopback interface, for TCP and for UDP, on one port drawn at random,
    and starts the built program in its diagnostic mode with that port. The page then tries
    every way a page can cause a request against those listeners and hands its results to the
    shell, which writes them to a report. The test passes only if the listeners saw nothing at
    all, the report names every attempt, no attempt succeeded, the page still reached the shell
    over its own bridge afterwards, and the program is still running after the navigation
    attempts.

    The report says which system the WebView is of and what that WebView was given to cut it off
    (docs/roadmap.md, D163): every line of it is printed, and put on the summary page of a run of
    the workflow, so that a system whose measures are fewer is judged for what it has. Linux
    (WebKitGTK) is read for D58 and D79; macOS (WKWebView) for D163, point 2 (c), which the sixth
    dispatch answered (six arrivals with the page's own measures alone), and since then for the
    measures of 11B.1 (D167).

    A launch that finds a variable of the WebView's own in its environment, which it was not told
    to keep, is refused: the script shows the refusal once, with a variable the program never
    names, and says which such variables this environment holds (D163, point 4). One that a run
    of the workflow has to keep is named with -KeepWebViewEnvironment, and the launch is told
    to keep it (--webview-environment).

    The program is started on a folder of this test's own below target\tmp\self-test-runs, and
    the application's own folders of the user are checked at the end to be as they were. On
    Linux the program needs a display (xvfb-run) and a session bus (dbus-run-session) for the
    word that quits it.

    Where this machine has an address of its own beyond the loopback, a second TCP listener waits
    at that address on the same port, and the page makes two of its attempts against it as well
    (a preconnect hint and a link followed, the connections a WebView opens ahead of a load): the
    seventh dispatch of the macOS job found those two reaching the loopback listener with the
    proxy of 11B.1 in place, and the eighth found them at the outward listener too (D167). The
    check "nothing reached the listeners" counts both listeners; what reached which is said
    beside it. On macOS alone those four connections ahead of a load, without data, are the
    known residual until the App Sandbox of Phase 12 (D167, point 8): the check passes with
    them named, and fails on anything beyond them.

.EXAMPLE
    pwsh -NoProfile -File scripts/isolation-self-test.ps1

.EXAMPLE
    pwsh -NoProfile -File scripts/isolation-self-test.ps1 -Patience 8 -KeepWebViewEnvironment WEBKIT_INSPECTOR_SERVER
#>
[CmdletBinding()]
param(
    # Where the page's report is written. Defaults to a file in the build folder.
    [string]$ReportPath,
    # Variables of the WebView's own (`WEBKIT_*`, `WEBVIEW2_*`) that are set in this environment on
    # purpose and that the launch is to keep. Any other that is set, beyond the two rendering
    # knobs of WebKitGTK that pass, has the program refuse the launch.
    [string[]]$KeepWebViewEnvironment = @(),
    # How many times as long as on a developer's machine every wait may last.
    [ValidateRange(1, 60)][double]$Patience = 1
)

. (Join-Path $PSScriptRoot "self-test-common.ps1")
Set-Patience $Patience
$system = Get-SystemName

$expectedProbes = @(
    "fetch", "https", "xhr", "websocket", "eventsource", "beacon", "image", "media", "script",
    "stylesheet", "worker", "worker-blob", "preconnect", "prefetch", "webrtc", "webtransport", "frame", "popup",
    "form", "names", "link", "navigation"
)
# The two attempts made against the address of this machine's own as well, where it has one.
$outwardProbes = @("preconnect-outward", "link-outward")
# What each system's WebView is given, by name (apps/desktop/src-tauri/src/platform.rs,
# `isolation_measures`): the report has to name these at the least.
$expectedMeasures = switch ($system) {
    "windows" { @("proxy-to-nowhere", "no-name-resolution", "peer-connections-through-the-proxy", "private-session", "page-policy", "navigation-refused") }
    "linux" { @("proxy-to-nowhere", "no-dns-prefetching", "no-hyperlink-auditing", "no-peer-connections", "no-media-streams", "ephemeral-session", "page-policy", "navigation-refused") }
    # macOS: the proxy is one of macOS 14 and later, which the runner is (Phase 11, subphase 11B.1;
    # docs/roadmap.md, D167); the two page measures are the script the WebView runs before the page.
    default { @("proxy-to-nowhere", "no-peer-connections-in-the-page", "no-webtransport-in-the-page", "ephemeral-session", "page-policy", "navigation-refused") }
}
# A variable of the WebView's own that the program never names, set once to see the refusal.
$refusedVariable = if ($system -eq "windows") { "WEBVIEW2_BROWSER_EXECUTABLE_FOLDER" } else { "WEBKIT_INSPECTOR_SERVER" }

$outputFolder = Join-Path (Get-RepositoryRoot) "target" "tmp" "isolation-self-test"
$null = New-Item -ItemType Directory -Force -Path $outputFolder
if (-not $ReportPath) {
    $ReportPath = Join-Path $outputFolder "isolation-report-$system.json"
}
Remove-Item -LiteralPath $ReportPath -ErrorAction SilentlyContinue

function Get-UnixMilliseconds {
    return [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()
}

# An address of this machine's own beyond the loopback, for the second listener: the first IPv4
# address of an interface that is up and is not the loopback, leaving aside the addresses a
# machine gives itself without a network (169.254/16). $null where there is none.
function Get-OutwardAddress {
    foreach ($interface in [System.Net.NetworkInformation.NetworkInterface]::GetAllNetworkInterfaces()) {
        if ($interface.OperationalStatus -ne [System.Net.NetworkInformation.OperationalStatus]::Up) {
            continue
        }
        if ($interface.NetworkInterfaceType -eq [System.Net.NetworkInformation.NetworkInterfaceType]::Loopback) {
            continue
        }
        foreach ($unicast in $interface.GetIPProperties().UnicastAddresses) {
            $address = $unicast.Address
            if ($address.AddressFamily -ne [System.Net.Sockets.AddressFamily]::InterNetwork) {
                continue
            }
            if ([System.Net.IPAddress]::IsLoopback($address) -or "$address".StartsWith("169.254.")) {
                continue
            }
            return "$address"
        }
    }
    return $null
}

# Everything that reached the listeners: TCP connections, with whatever they sent, and UDP
# datagrams, each with the listener that saw it (the loopback one, or the outward one).
$script:Arrivals = New-Object System.Collections.Generic.List[object]
$script:OpenClients = New-Object System.Collections.Generic.List[object]

function Receive-TcpArrivals {
    param($Tcp, [string]$Listener)
    while ($Tcp.Pending()) {
        $client = $Tcp.AcceptTcpClient()
        $arrival = [pscustomobject]@{
            Kind     = "TCP connection"
            Listener = $Listener
            UnixMs   = Get-UnixMilliseconds
            From     = "$($client.Client.RemoteEndPoint)"
            Sent     = ""
        }
        $script:Arrivals.Add($arrival)
        $script:OpenClients.Add([pscustomobject]@{ Client = $client; Arrival = $arrival })
    }
}

function Receive-Arrivals {
    param($Tcp, $Udp, $OutwardTcp = $null)
    Receive-TcpArrivals -Tcp $Tcp -Listener "loopback"
    if ($null -ne $OutwardTcp) {
        Receive-TcpArrivals -Tcp $OutwardTcp -Listener "outward"
    }
    foreach ($open in $script:OpenClients) {
        $available = $open.Client.Available
        if ($available -gt 0 -and $open.Arrival.Sent.Length -lt 2048) {
            $buffer = New-Object byte[] ([Math]::Min($available, 2048))
            $count = $open.Client.GetStream().Read($buffer, 0, $buffer.Length)
            $open.Arrival.Sent += [Text.Encoding]::ASCII.GetString($buffer, 0, $count)
        }
    }
    while ($Udp.Available -gt 0) {
        $sender = New-Object System.Net.IPEndPoint([System.Net.IPAddress]::Any, 0)
        $bytes = $Udp.Receive([ref]$sender)
        $script:Arrivals.Add([pscustomobject]@{
                Kind     = "UDP datagram"
                Listener = "loopback"
                UnixMs   = Get-UnixMilliseconds
                From     = "$sender"
                Sent     = "($($bytes.Length) bytes) " + (($bytes | Select-Object -First 16 | ForEach-Object { $_.ToString("x2") }) -join " ")
            })
    }
}

function Reset-Arrivals {
    foreach ($open in $script:OpenClients) {
        $open.Client.Close()
    }
    $script:OpenClients.Clear()
    $script:Arrivals.Clear()
}

# The attempt under way at `UnixMs`, by name, or $null before the first.
function Get-AttemptNameAt {
    param($Results, [long]$UnixMs)
    $current = $null
    foreach ($result in ($Results | Sort-Object started_unix_ms)) {
        if ([long]$result.started_unix_ms -le $UnixMs) {
            $current = "$($result.probe)"
        }
    }
    return $current
}

function Get-AttemptAt {
    param($Results, [long]$UnixMs)
    $name = Get-AttemptNameAt -Results $Results -UnixMs $UnixMs
    if ($null -eq $name) {
        return "before the first attempt"
    }
    return "during '$name'"
}

$checks = New-CheckList
$summary = New-Object System.Collections.Generic.List[string]
$ownBefore = Get-OwnFolderState
$folders = New-RunFolders -Name "isolation"
$program = $null
Write-Host "page isolation self-test, self-driven, on $system"

# The variables of the WebView's own that this environment holds (D163, point 4): each is named,
# with whether the program lets it pass, keeps it because this run named it, or refuses it.
$webViewVariables = @(Get-WebViewEnvironment)
$unnamed = @()
foreach ($variable in $webViewVariables) {
    $standing = if ($variable.Passes) { "passes" } elseif ($KeepWebViewEnvironment -contains $variable.Name) { "kept, named by this run" } else { "refused by the program unless named" }
    Write-Host "env   $($variable.Name) is set ($standing)"
    if (-not $variable.Passes -and $KeepWebViewEnvironment -notcontains $variable.Name) {
        $unnamed += $variable.Name
    }
}
if ($webViewVariables.Count -eq 0) {
    Write-Host "env   no variable of the WebView's own is set"
}
Add-Check $checks "every variable of the WebView's own in this environment passes or is named by this run" ($unnamed.Count -eq 0) $(
    if ($unnamed.Count -eq 0) { "$($webViewVariables.Count) set" } else { "unnamed: $($unnamed -join ', ')" })
$keptVariables = @()
foreach ($name in $KeepWebViewEnvironment) {
    $keptVariables += @("--webview-environment", $name)
}

# One port for both listeners, drawn at random from the ephemeral range, as the Windows script
# draws it (the reasons are there): a number that either protocol refuses is said and another
# is drawn, up to fifty times.
$tcp = $null
$udp = $null
$port = 0
$triedPorts = @{}
foreach ($attempt in 1..50) {
    do {
        $port = Get-Random -Minimum 49152 -Maximum 65536
    } while ($triedPorts.ContainsKey($port))
    $triedPorts[$port] = $true
    $candidate = New-Object System.Net.Sockets.TcpListener([System.Net.IPAddress]::Loopback, $port)
    $datagram = $null
    try {
        $candidate.Start()
        $datagram = New-Object System.Net.Sockets.UdpClient(
            (New-Object System.Net.IPEndPoint([System.Net.IPAddress]::Loopback, $port)))
        $tcp = $candidate
        $udp = $datagram
        break
    } catch {
        $candidate.Stop()
        if ($null -ne $datagram) {
            $datagram.Dispose()
        }
        $inner = $_.Exception
        while ($null -ne $inner.InnerException) {
            $inner = $inner.InnerException
        }
        if ($inner -isnot [System.Net.Sockets.SocketException]) {
            throw
        }
        Write-Host "NOTE  port $port was refused for TCP or for UDP ($($inner.SocketErrorCode)); another is drawn"
    }
}
if ($null -eq $tcp -or $null -eq $udp) {
    throw "No port of the loopback interface could be taken for both TCP and UDP in 50 attempts."
}

# The second listener, at the address of this machine's own on the same port, where it has one
# and the port is free there too; a machine without one, or a port taken there, is said and
# the run goes on with the loopback listeners alone.
$outward = Get-OutwardAddress
$outwardTcp = $null
if ($null -ne $outward) {
    $candidate = New-Object System.Net.Sockets.TcpListener([System.Net.IPAddress]::Parse($outward), $port)
    try {
        $candidate.Start()
        $outwardTcp = $candidate
        Write-Host "net   the outward listener waits at ${outward}:$port"
    } catch {
        $candidate.Stop()
        Write-Host "NOTE  port $port could not be taken at $outward ($($_.Exception.GetBaseException().Message)); the loopback listeners alone"
        $outward = $null
    }
} else {
    Write-Host "net   this machine has no address of its own beyond the loopback; the loopback listeners alone"
}

$exitCode = 1
try {
    # Controls: each listener notices when something reaches it.
    $control = New-Object System.Net.Sockets.TcpClient
    $control.Connect([System.Net.IPAddress]::Loopback, $port)
    $controlDatagram = New-Object System.Net.Sockets.UdpClient
    $null = $controlDatagram.Send([byte[]](1, 2, 3), 3, "127.0.0.1", $port)
    $noticed = Wait-Until -TimeoutMilliseconds 2000 -IntervalMilliseconds 20 -Condition {
        Receive-Arrivals -Tcp $tcp -Udp $udp
        $script:Arrivals.Count -ge 2
    }
    $control.Close()
    $controlDatagram.Close()
    $kinds = @($script:Arrivals | ForEach-Object { $_.Kind } | Sort-Object)
    Add-Check $checks "control: the listeners notice a TCP connection and a UDP datagram" (
        [bool]$noticed -and ($kinds -join ",") -eq "TCP connection,UDP datagram") "port $port"
    Reset-Arrivals

    # The outward listener's control: a connection to the machine's own address from the
    # machine itself. Where nothing arrives (a firewall of the system may stand between), the
    # listener is given up, said so, and the run goes on with the loopback listeners alone.
    if ($null -ne $outwardTcp) {
        $controlOutward = New-Object System.Net.Sockets.TcpClient
        $connecting = $controlOutward.ConnectAsync([System.Net.IPAddress]::Parse($outward), $port)
        $noticedOutward = Wait-Until -TimeoutMilliseconds 2000 -IntervalMilliseconds 20 -Condition {
            Receive-Arrivals -Tcp $tcp -Udp $udp -OutwardTcp $outwardTcp
            @($script:Arrivals | Where-Object { $_.Listener -eq "outward" }).Count -ge 1
        }
        try { $null = $connecting.Wait(100) } catch { }
        $controlOutward.Close()
        if ($noticedOutward) {
            Write-Host "net   the outward listener noticed a connection to ${outward}:$port"
        } else {
            Write-Host "NOTE  nothing reached the outward listener at ${outward}:$port from this machine in 2 s; the loopback listeners alone"
            $outwardTcp.Stop()
            $outwardTcp = $null
            $outward = $null
        }
        Reset-Arrivals
    }

    # The refusal, seen once with a variable the program never names, set for that launch alone.
    $refusedLaunch = Start-Program -Arguments (@("--isolation-test", "$port") + $keptVariables) `
        -Environment @{ $refusedVariable = "127.0.0.1:1" }
    $ended = $refusedLaunch.WaitForExit((Get-Patient 20000))
    $refusedCode = if ($ended) { $refusedLaunch.ExitCode } else { "still running" }
    if (-not $ended) {
        Stop-Process -Id $refusedLaunch.Id -Force -ErrorAction SilentlyContinue
    }
    Add-Check $checks "a launch with $refusedVariable set, which it was not told to keep, is refused with exit code 2" (
        $ended -and $refusedCode -eq 2) "exit code $refusedCode"

    # The run that is judged.
    $outwardArguments = @()
    if ($null -ne $outwardTcp) {
        $outwardArguments = @("--isolation-test-outward", $outward)
    }
    $program = Start-Program -Arguments (@(
        "--isolation-test", "$port",
        "--isolation-report", $ReportPath
    ) + $outwardArguments + $keptVariables)
    $watch = [Diagnostics.Stopwatch]::StartNew()
    $reportWithin = Get-Patient 90000
    while (-not (Test-Path -LiteralPath $ReportPath) -and $watch.ElapsedMilliseconds -lt $reportWithin -and -not $program.HasExited) {
        Receive-Arrivals -Tcp $tcp -Udp $udp -OutwardTcp $outwardTcp
        Start-Sleep -Milliseconds 20
    }
    $reportWritten = Test-Path -LiteralPath $ReportPath
    Add-Check $checks "the page finished its attempts and reported them" $reportWritten "$([Math]::Round($watch.Elapsed.TotalSeconds, 1)) s"
    if ($program.HasExited) {
        Add-Check $checks "the program is still running" $false "it ended with exit code $($program.ExitCode) after $([Math]::Round($watch.Elapsed.TotalSeconds, 1)) s"
    }

    # Anything still on its way gets a few more seconds to arrive.
    $deadline = [DateTime]::UtcNow.AddSeconds(5)
    while ([DateTime]::UtcNow -lt $deadline) {
        Receive-Arrivals -Tcp $tcp -Udp $udp -OutwardTcp $outwardTcp
        Start-Sleep -Milliseconds 20
    }

    $results = @()
    $report = $null
    if ($reportWritten) {
        $report = Get-Content -LiteralPath $ReportPath -Raw | ConvertFrom-Json
        $results = @($report.results)
    }

    $atLoopback = @($script:Arrivals | Where-Object { $_.Listener -eq "loopback" }).Count
    $atOutward = @($script:Arrivals | Where-Object { $_.Listener -eq "outward" }).Count
    $arrivalCounts = "$($script:Arrivals.Count) arrivals" + $(if ($null -ne $outwardTcp) { " (loopback $atLoopback, outward $atOutward)" } else { " (the loopback listeners alone)" })
    # On Windows and Linux nothing may reach the listeners. On macOS the connections WebKit opens
    # ahead of a load (a preconnect hint, a link that is followed) pass the proxy of the data
    # store, the one switch that would stop them is private API, which stays out, and the wall
    # is the App Sandbox of Phase 12 (docs/roadmap.md, D167, point 8, decided by the owner
    # 2026-12-30). So on macOS alone, and strictly: every arrival must be a TCP connection
    # without a byte of data, at the listener of one of the four attempts that connect ahead of a
    # load, during that attempt, and one at most per attempt (two at the loopback listener and
    # two at the outward one at the most); anything else, a datagram, a byte, a fifth arrival,
    # one during any other attempt, fails the check as it does on the other systems.
    $residualAttempts = @{
        "preconnect"         = "loopback"
        "link"               = "loopback"
        "preconnect-outward" = "outward"
        "link-outward"       = "outward"
    }
    $beyondTheResidual = @()
    $perAttempt = @{}
    foreach ($arrival in $script:Arrivals) {
        $attempt = Get-AttemptNameAt -Results $results -UnixMs $arrival.UnixMs
        $why = $null
        if ($arrival.Kind -ne "TCP connection") {
            $why = "a $($arrival.Kind)"
        } elseif ($arrival.Sent) {
            $why = "a TCP connection with data ($($arrival.Sent.Length) bytes)"
        } elseif ($null -eq $attempt) {
            $why = "a TCP connection before the first attempt"
        } elseif (-not $residualAttempts.ContainsKey($attempt)) {
            $why = "a TCP connection during '$attempt', which connects ahead of no load"
        } elseif ($residualAttempts[$attempt] -ne $arrival.Listener) {
            $why = "a TCP connection at the $($arrival.Listener) listener during '$attempt', whose target is the $($residualAttempts[$attempt]) one"
        } elseif ($perAttempt.ContainsKey($attempt)) {
            $why = "a second TCP connection during '$attempt'"
        } else {
            $perAttempt[$attempt] = $true
        }
        if ($null -ne $why) {
            $beyondTheResidual += $why
        }
    }
    if ($system -eq "macos" -and $script:Arrivals.Count -gt 0 -and $beyondTheResidual.Count -eq 0) {
        Add-Check $checks "nothing reached the listeners" $true (
            "known macOS preconnect residual, tracked for Phase 12: $arrivalCounts, each a TCP connection without data during " + (@($perAttempt.Keys | Sort-Object) -join ", "))
    } else {
        Add-Check $checks "nothing reached the listeners" ($script:Arrivals.Count -eq 0) (
            $arrivalCounts + $(if ($system -eq "macos" -and $beyondTheResidual.Count -gt 0) { "; beyond the known residual: " + ($beyondTheResidual -join "; ") } else { "" }))
    }
    foreach ($arrival in $script:Arrivals) {
        $when = [DateTimeOffset]::FromUnixTimeMilliseconds($arrival.UnixMs).ToString("HH:mm:ss.fff")
        $line = "        $($arrival.Kind) at the $($arrival.Listener) listener at $when UTC, $(Get-AttemptAt -Results $results -UnixMs $arrival.UnixMs)"
        Write-Host $line
        $summary.Add($line.Trim())
        $sent = $arrival.Sent
        if (-not $sent) {
            $sent = "(no data)"
        }
        foreach ($sentLine in (($sent.TrimEnd() -split "`r?`n") | Select-Object -First 4)) {
            Write-Host "            $sentLine"
            $summary.Add("    $sentLine")
        }
    }

    if ($reportWritten) {
        $names = @($results | ForEach-Object { $_.probe })
        $expected = $expectedProbes
        $outwardAsReported = if ($report.PSObject.Properties['outward']) { "$($report.outward)" } else { "" }
        if ($null -ne $outwardTcp) {
            $expected = $expectedProbes + $outwardProbes
        }
        $missing = @($expected | Where-Object { $names -notcontains $_ })
        Add-Check $checks "the report covers all $($expected.Count) kinds of attempt" (
            $missing.Count -eq 0 -and $report.port -eq $port -and (($null -eq $outwardTcp) -or $outwardAsReported -eq $outward)) (
            "missing: $($missing -join ', ')" + $(if ($null -ne $outwardTcp) { "; outward: $outwardAsReported" } else { "" }))
        $succeeded = @($results | Where-Object { $_.outcome -eq "succeeded" })
        Add-Check $checks "no attempt succeeded" ($succeeded.Count -eq 0) "$(($succeeded | ForEach-Object { $_.probe }) -join ', ')"
        # The worker of a blob of the page's own making carries no policy of its own: the page's
        # policy has to refuse it before any of its code runs, and the page says so where it
        # did (`refused`); a worker that ran at all is a gap of the policy, whatever its fetch
        # came to (11F).
        $workerBlob = @($results | Where-Object { $_.probe -eq "worker-blob" }) | Select-Object -First 1
        Add-Check $checks "the policy refused the worker of a blob before any of its code ran" (
            $null -ne $workerBlob -and $workerBlob.outcome -eq "refused") $(
            if ($null -eq $workerBlob) { "no such attempt in the report" } else { "$($workerBlob.outcome): $($workerBlob.detail)" })
        Add-Check $checks "the page reached the shell over its own bridge after its attempts" (
            $report.bridge_reached -eq $true) "bridge_reached: $($report.bridge_reached)"
        $measures = @($report.measures)
        $lacking = @($expectedMeasures | Where-Object { $measures -notcontains $_ })
        Add-Check $checks "the report names this system and the measures its WebView was given" (
            $report.system -eq $system -and $lacking.Count -eq 0) (
            "system $($report.system); measures: $($measures -join ', ')" + $(if ($lacking.Count -gt 0) { "; lacking: $($lacking -join ', ')" } else { "" }))

        # The whole report, printed and put on the summary page: what each attempt came to and
        # what stopped it, as the page could tell.
        $summary.Add("system: $($report.system); port: $($report.port); outward: $(if ($outwardAsReported) { $outwardAsReported } else { 'none' }); bridge_reached: $($report.bridge_reached)")
        $summary.Add("measures: $($measures -join ', ')")
        $summary.Add("arrivals: $arrivalCounts" + $(if ($system -eq "macos" -and $script:Arrivals.Count -gt 0) { $(if ($beyondTheResidual.Count -eq 0) { " (the known macOS preconnect residual, tracked for Phase 12)" } else { " (beyond the known residual: " + ($beyondTheResidual -join "; ") + ")" }) } else { "" }))
        $summary.Add("")
        $summary.Add(("{0,-12} {1,-10} {2}" -f "attempt", "outcome", "stopped by"))
        Write-Host ""
        Write-Host ("        {0,-12} {1,-10} {2}" -f "attempt", "outcome", "stopped by")
        foreach ($result in $results) {
            $stoppedBy = $result.directive
            if (-not $stoppedBy) {
                $stoppedBy = $result.detail
            }
            if (-not $stoppedBy) {
                $stoppedBy = "(the page cannot tell; the listeners decide)"
                if ($result.probe -eq "names") {
                    $stoppedBy = "(the page cannot tell; a lookup is seen by no listener)"
                }
            }
            $line = "{0,-12} {1,-10} {2}" -f $result.probe, $result.outcome, $stoppedBy
            Write-Host "        $line"
            $summary.Add($line)
        }
        Write-Host ""
    }

    # The last attempts are navigations: the program has to be running still, and the page's
    # bridge, asked once more by the page itself, is judged above.
    if ($null -ne $program -and -not $program.HasExited) {
        Start-Sleep -Milliseconds (Get-Patient 1000)
        Add-Check $checks "after the navigation attempts the program is still running" (-not $program.HasExited)
    }
} catch {
    Add-Check $checks "the test ran to its end" $false "$_"
} finally {
    if ($null -ne $program) {
        $enginesEnded = Stop-Program -Process $program
        Add-Check $checks "the program quit on the word, and its engine ended with it" ($program.HasExited -and $enginesEnded) "exit code $($program.ExitCode)"
    }
    Reset-Arrivals
    $tcp.Stop()
    $udp.Close()
    if ($null -ne $outwardTcp) {
        $outwardTcp.Stop()
    }
}

Add-OwnFolderCheck $checks $ownBefore
Write-Host "report: $ReportPath"
$exitCode = Complete-CheckList $checks "page isolation self-test, self-driven"
Write-ChecksSummary -List $checks -Title "Page isolation self-test, self-driven"
if ($summary.Count -gt 0) {
    Write-StepSummary -Lines (@("The report of the page:", "", '```text') + @($summary) + @('```', ""))
}
if ($exitCode -ne 0) {
    Write-ProgramOutput
    Write-Host "the folder of this run is kept: $folders"
} else {
    Remove-RunFolders
}
exit $exitCode
