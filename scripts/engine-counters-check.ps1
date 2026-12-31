<#
.SYNOPSIS
    The counters of the resource monitor against the system's own reading of the engine
    process (Phase 11, subphase 11H).

.DESCRIPTION
    What `stats.get` says of the engine's process (`api.md` section 1.30: its processor time,
    its private memory, the bytes it read and wrote) is read from the system by the engine
    itself (`platform-services`, `system.rs`; on Linux and macOS since subphase 11G). Here the
    same process is read by this script, with the system's own tools, at the same moment, and
    the two readings are held to each other within 5 per cent, as the plan's section 9 asks
    (docs/phase-11-plan.md): the built engine is started on a folder of this test's own, has
    forty files of two mebibytes fetched from a server of the script's own on the loopback
    interface (work for the processor, the memory and the I/O), is left to come to rest, and
    is then asked for one sample through the command-line client while the script reads:

    - on Windows, `Get-Process` (the processor time, the private bytes) and `Win32_Process`
      (the bytes read and written: every I/O, as the engine counts them);
    - on Linux, `/proc/<pid>/stat` (the processor time, in ticks of the system's clock, the
      user's and the system's each cut to whole ticks: the pair is held within 5 per cent or
      two ticks), `/proc/<pid>/status` (`RssAnon`, the private part of the resident set) and
      `/proc/<pid>/io` (`rchar` and `wchar`, every I/O): the kernel's own counters, read by this
      script and not by the engine;
    - on macOS, `ps` (the processor time) and `top` (`MEM`, the physical footprint, which is
      what the engine reads through `proc_pid_rusage` and what `top` prints in whole units: the
      pair is held within 5 per cent or one of those units). The bytes the engine read from
      the disk and wrote to it (the disk's own traffic there, `api.md` section 1.30) have no
      reading of the system's that a user may take without `fs_usage` and root; the engine's
      numbers are printed beside the files' bytes and judged only to be there.

    The readings are taken while the engine idles, so that the moment between the sample and
    the script's own reading moves nothing. Every number of both sides is printed.

.EXAMPLE
    pwsh -NoProfile -File scripts/engine-counters-check.ps1 -Patience 8
#>
[CmdletBinding()]
param(
    # How many times as long as on a developer's machine every wait may last.
    [ValidateRange(1, 60)][double]$Patience = 1,
    # How many files of two mebibytes the engine fetches for its work.
    [ValidateRange(1, 200)][int]$Downloads = 40
)

. (Join-Path $PSScriptRoot "self-test-common.ps1")
Set-Patience $Patience
$system = Get-SystemName

$checks = New-CheckList
$folders = New-RunFolders -Name "counters"
$downloadsFolder = Join-Path $folders "downloads"
$null = New-Item -ItemType Directory -Force -Path $downloadsFolder
$engine = $null
$server = $null
Write-Host "the counters of the monitor against the system's reading, on $system"

# Runs a program with its arguments, waits for its end, and returns what it said (as Invoke-Cli
# does for the client of this run).
function Invoke-Native {
    param(
        [Parameter(Mandatory)][string]$Path,
        [string[]]$Arguments = @(),
        [hashtable]$Environment = @{}
    )
    $outFile = [IO.Path]::GetTempFileName()
    $errFile = [IO.Path]::GetTempFileName()
    try {
        $process = Start-Native -Path $Path -Arguments $Arguments -Environment $Environment `
            -StandardOutput $outFile -StandardError $errFile
        $null = $process.WaitForExit((Get-Patient 30000))
        if (-not $process.HasExited) {
            Stop-Process -Id $process.Id -Force -ErrorAction SilentlyContinue
            $null = $process.WaitForExit(5000)
        }
        if ($process.HasExited) {
            $process.WaitForExit()
        }
        return [pscustomobject]@{
            ExitCode = $process.ExitCode
            Lines    = @(Get-Content -LiteralPath $outFile -Encoding UTF8)
            Errors   = @(Get-Content -LiteralPath $errFile -Encoding UTF8)
        }
    } finally {
        Remove-Item -LiteralPath $outFile, $errFile -ErrorAction SilentlyContinue
    }
}

# The system's own reading of the process `Id`: the processor time in milliseconds, the private
# memory in bytes, the bytes read and written, and the unit each is read in (what a difference
# below it cannot mean anything), with the words of the source.
function Get-SystemReading {
    param([Parameter(Mandatory)][int]$Id)
    if ($script:OnWindows) {
        $process = Get-Process -Id $Id -ErrorAction Stop
        $counters = Get-CimInstance Win32_Process -Filter "ProcessId = $Id" -ErrorAction Stop
        return [pscustomobject]@{
            ProcessorMs     = [double]$process.TotalProcessorTime.TotalMilliseconds
            ProcessorUnitMs = 15.625
            PrivateBytes    = [double]$process.PrivateMemorySize64
            PrivateUnit     = 4096
            ReadBytes       = [double]$counters.ReadTransferCount
            WrittenBytes    = [double]$counters.WriteTransferCount
            IoRead          = $true
            Source          = "Get-Process (TotalProcessorTime, PrivateMemorySize64) and Win32_Process (ReadTransferCount, WriteTransferCount)"
        }
    }
    if ($script:OnMacOs) {
        # `ps` prints the processor time as [[hh:]mm:]ss.cc.
        $cputime = ((& /bin/ps -o cputime= -p $Id) -join "").Trim()
        $parts = $cputime -split ":"
        $seconds = 0.0
        foreach ($part in $parts) {
            $seconds = $seconds * 60 + [double]::Parse($part, [Globalization.CultureInfo]::InvariantCulture)
        }
        # `top` prints the physical footprint of the process as a whole number with a unit:
        # 27M, 1234K, 2G, with a + or - after it where it moved since the last sample.
        $top = @(& /usr/bin/top -l 1 -pid $Id -stats mem 2>$null)
        $memText = ($top | Where-Object { $_ -match '^\s*\d+[KMGB]' } | Select-Object -Last 1)
        $memText = "$memText".Trim()
        $footprint = -1.0
        $unit = 1.0
        if ($memText -match '^(\d+)([KMGB])') {
            $number = [double]$Matches[1]
            switch ($Matches[2]) {
                "B" { $unit = 1 }
                "K" { $unit = 1024 }
                "M" { $unit = 1024 * 1024 }
                "G" { $unit = 1024 * 1024 * 1024 }
            }
            $footprint = $number * $unit
        }
        return [pscustomobject]@{
            ProcessorMs     = $seconds * 1000.0
            ProcessorUnitMs = 10
            PrivateBytes    = $footprint
            PrivateUnit     = $unit
            ReadBytes       = -1.0
            WrittenBytes    = -1.0
            IoRead          = $false
            Source          = "ps (cputime $cputime) and top (MEM $memText)"
        }
    }
    # Linux: the kernel's own counters, in the files of the process.
    $stat = (Get-Content -LiteralPath "/proc/$Id/stat" -Raw).Trim()
    # The second field, the name, may hold spaces; the fields after it begin after the last `)`.
    $afterName = $stat.Substring($stat.LastIndexOf(")") + 2) -split "\s+"
    # The fields of stat(5) from the third on: state(3) ... utime(14) stime(15); here from 0.
    $utime = [double]$afterName[11]
    $stime = [double]$afterName[12]
    # The clock's ticks a second, from the system; a hundred where it does not say.
    $ticksPerSecond = 100.0
    $clockTicks = ((& getconf CLK_TCK 2>$null) -join "").Trim()
    if ($clockTicks -match '^\d+$') {
        $ticksPerSecond = [double]$clockTicks
    }
    $status = Get-Content -LiteralPath "/proc/$Id/status"
    $rssAnon = -1.0
    foreach ($line in $status) {
        if ($line -match '^RssAnon:\s+(\d+) kB') {
            $rssAnon = [double]$Matches[1] * 1024
        }
    }
    $io = Get-Content -LiteralPath "/proc/$Id/io"
    $rchar = -1.0
    $wchar = -1.0
    foreach ($line in $io) {
        if ($line -match '^rchar:\s+(\d+)') { $rchar = [double]$Matches[1] }
        if ($line -match '^wchar:\s+(\d+)') { $wchar = [double]$Matches[1] }
    }
    # The two times are kept in whole ticks each, cut down and not rounded, so their sum can
    # stand two ticks below the time the engine reads to the microsecond (`getrusage`): the
    # tenth dispatch of the macOS job read 254 ms by the engine against 24 ticks, and the unit
    # the pair is held within is therefore two ticks, where it is more than 5 per cent.
    return [pscustomobject]@{
        ProcessorMs     = ($utime + $stime) * 1000.0 / $ticksPerSecond
        ProcessorUnitMs = 2 * 1000.0 / $ticksPerSecond
        PrivateBytes    = $rssAnon
        PrivateUnit     = 1024
        ReadBytes       = $rchar
        WrittenBytes    = $wchar
        IoRead          = $true
        Source          = "/proc/$Id/stat (utime $utime, stime $stime ticks), /proc/$Id/status (RssAnon), /proc/$Id/io (rchar, wchar)"
    }
}

# Whether two readings of one counter agree: within 5 per cent of the system's, or within one
# unit of the coarser reading where that is more.
function Test-Agreement {
    param([double]$Engine, [double]$System, [double]$Unit)
    $allowed = [Math]::Max([Math]::Abs($System) * 0.05, $Unit)
    return ([Math]::Abs($Engine - $System) -le $allowed)
}

function Format-Pair {
    param([string]$Name, [double]$Engine, [double]$System, [string]$Unit)
    $difference = if ($System -ne 0) { [Math]::Round(($Engine - $System) * 100.0 / $System, 2) } else { 0 }
    return "$Name`: the engine says $Engine $Unit, the system $System $Unit ($difference %)"
}

$exitCode = 1
try {
    $server = Start-FileServer
    $expectedDigest = Get-FileDigest

    # The engine on the folder of this run, reached by the client at the run's endpoint.
    $stamp = [DateTime]::UtcNow.ToString("HHmmssfff")
    $engine = Start-Native -Path (Get-BuiltProgram -Name "packetloom-engine") -Arguments @("run", "--folders", $folders) `
        -StandardOutput (Join-Path $folders "program-engine-$stamp.out") `
        -StandardError (Join-Path $folders "program-engine-$stamp.err")
    $answered = Wait-WhileServing -Server $server -TimeoutMilliseconds (Get-Patient 30000) -Condition {
        if ($engine.HasExited) { return "exited" }
        $status = Invoke-Cli -Arguments @("status", "--json")
        if ($status.ExitCode -eq 0) { return "answered" }
        return $null
    }
    Add-Check $checks "the engine of the run answers the command-line client" ($answered -eq "answered") $(
        if ($engine.HasExited) { "the engine ended with exit code $($engine.ExitCode)" } else { "$answered" })
    if ($answered -ne "answered") {
        throw "the engine did not answer"
    }
    $null = Invoke-Cli -Arguments @("settings", "set", '{"engine":{"proxy":{"kind":"none"}}}')

    # The work: the downloads, each the file under an address of its own.
    $ids = @()
    for ($number = 1; $number -le $Downloads; $number += 1) {
        $added = Invoke-Cli -Arguments @("add", "$($server.Url)?n=$number", "--folder", $downloadsFolder, "--name", "file-$number.bin", "--json")
        if ($null -ne $added.Json -and $null -ne $added.Json.id) {
            $ids += [int]$added.Json.id
        }
        Update-FileServer -Server $server
    }
    Add-Check $checks "the downloads of the work were put on record" ($ids.Count -eq $Downloads) "$($ids.Count) of $Downloads"
    $script:LastCounts = "(not listed)"
    $atRest = Wait-WhileServing -Server $server -TimeoutMilliseconds (Get-Patient 120000) -Condition {
        $counts = Invoke-Cli -Arguments @("request", "downloads.counts", "--json")
        if ($null -ne $counts.Json) {
            $script:LastCounts = "completed $($counts.Json.completed), failed $($counts.Json.failed), downloading $($counts.Json.downloading), queued $($counts.Json.queued)"
            $atWork = [int]$counts.Json.queued + [int]$counts.Json.connecting + [int]$counts.Json.downloading + [int]$counts.Json.waiting_retry + [int]$counts.Json.verifying + [int]$counts.Json.processing
            if ($atWork -eq 0) { return "at rest" }
        }
        return $null
    }
    $completed = 0
    foreach ($number in 1..$Downloads) {
        $file = Join-Path $downloadsFolder "file-$number.bin"
        if ((Test-Path -LiteralPath $file) -and ((Get-DigestOfFile -Path $file) -eq $expectedDigest)) {
            $completed += 1
        }
    }
    Add-Check $checks "the work was done: every file completed with the server's bytes" ($atRest -eq "at rest" -and $completed -eq $Downloads) "$completed of $Downloads whole; $($script:LastCounts)"

    # At rest for a moment, so that nothing moves between the two readings; then the engine's
    # sample and the system's reading, one after the other.
    Start-Sleep -Milliseconds 2000
    $engines = @(Get-RunningEngines)
    Add-Check $checks "one engine of this run is running" ($engines.Count -eq 1) "$($engines.Count) engine(s)"
    $id = $engines[0].Id
    $sample = Invoke-Cli -Arguments @("stats", "--json")
    $reading = Get-SystemReading -Id $id
    $engineSample = $sample.Json
    Add-Check $checks "the monitor answered a sample with the process's counters" (
        $null -ne $engineSample -and $null -ne $engineSample.processor_ms -and $null -ne $engineSample.private_bytes -and $null -ne $engineSample.read_bytes -and $null -ne $engineSample.written_bytes) $(
        if ($null -ne $engineSample) { "processor_ms $($engineSample.processor_ms), private_bytes $($engineSample.private_bytes), read_bytes $($engineSample.read_bytes), written_bytes $($engineSample.written_bytes)" } else { "exit code $($sample.ExitCode); $($sample.Said)" })
    Write-Host "        the system's reading: $($reading.Source)"

    $processorAgrees = Test-Agreement -Engine ([double]$engineSample.processor_ms) -System $reading.ProcessorMs -Unit $reading.ProcessorUnitMs
    Add-Check $checks "the processor time of the engine agrees with the system's reading within 5 per cent" $processorAgrees (
        Format-Pair -Name "processor time" -Engine ([double]$engineSample.processor_ms) -System ([Math]::Round($reading.ProcessorMs, 1)) -Unit "ms")
    $memoryAgrees = Test-Agreement -Engine ([double]$engineSample.private_bytes) -System $reading.PrivateBytes -Unit $reading.PrivateUnit
    Add-Check $checks "the private memory of the engine agrees with the system's reading within 5 per cent (or one unit of the coarser reading)" $memoryAgrees (
        Format-Pair -Name "private memory" -Engine ([double]$engineSample.private_bytes) -System $reading.PrivateBytes -Unit "bytes")
    if ($reading.IoRead) {
        $readAgrees = Test-Agreement -Engine ([double]$engineSample.read_bytes) -System $reading.ReadBytes -Unit 1
        $writtenAgrees = Test-Agreement -Engine ([double]$engineSample.written_bytes) -System $reading.WrittenBytes -Unit 1
        Add-Check $checks "the bytes read and written agree with the system's reading within 5 per cent" ($readAgrees -and $writtenAgrees) (
            (Format-Pair -Name "read" -Engine ([double]$engineSample.read_bytes) -System $reading.ReadBytes -Unit "bytes") + "; " +
            (Format-Pair -Name "written" -Engine ([double]$engineSample.written_bytes) -System $reading.WrittenBytes -Unit "bytes"))
    } else {
        # The disk's own traffic (docs/api.md, section 1.30; D170, point 3): what the process
        # asked for and the cache answered is not in it, and what the cache still holds of the
        # files is not in it yet. The numbers are judged to be there and printed beside the
        # files' bytes for the record, with no reading of the system's to hold them to.
        $filesBytes = [double]$Downloads * $script:FileLength
        $said = ($null -ne $engineSample.read_bytes -and $null -ne $engineSample.written_bytes -and
            [double]$engineSample.read_bytes -ge 0 -and [double]$engineSample.written_bytes -ge 0)
        Add-Check $checks "the bytes read and written are said, as the disk's own traffic on this system" $said (
            "read $($engineSample.read_bytes), written $($engineSample.written_bytes) (the files of the work: $filesBytes bytes); no reading of the system's a user may take here, so the pair is not held to one")
    }
} catch {
    Add-Check $checks "the test ran to its end" $false "$_"
} finally {
    if ($null -ne $engine -and -not $engine.HasExited) {
        try {
            $null = Invoke-Cli -Arguments @("shutdown")
        } catch {
            Write-Warning "the engine could not be asked to end: $_"
        }
        $null = $engine.WaitForExit((Get-Patient 15000))
        if (-not $engine.HasExited) {
            Write-Warning "the engine did not end on the request; it is ended by force"
            Stop-ProcessGently -Id $engine.Id
        }
    }
    if ($null -ne $server) {
        Stop-FileServer -Server $server
    }
}

$exitCode = Complete-CheckList $checks "the counters of the monitor against the system's reading"
Write-ChecksSummary -List $checks -Title "The counters of the monitor against the system's reading"
if ($exitCode -ne 0) {
    Write-ProgramOutput
    Write-Host "the folder of this run is kept: $folders"
} else {
    Remove-RunFolders
}
exit $exitCode
