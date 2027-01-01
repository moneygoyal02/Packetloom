# Runs one command and counts what it wrote: what the processes of the run wrote, by a job of
# Windows (every process the command starts is in the job), and beside it what the volume took
# from every program on the machine in that time. Appends one row to the tally (docs/roadmap.md,
# D54; docs/phase-8-plan.md, section 2.10) and prints the total of the tally against the line.
param(
    [Parameter(Mandatory)][string]$Step,
    [Parameter(Mandatory)][string]$Name,
    [Parameter(Mandatory)][string]$Tally,
    [double]$Line = 0,
    [Parameter(Mandatory)][string]$Command
)

$ErrorActionPreference = "Stop"

function Get-JobFunctions {
    $assemblyName = New-Object System.Reflection.AssemblyName "CountedRunJob"
    $assembly = [System.Reflection.Emit.AssemblyBuilder]::DefineDynamicAssembly(
        $assemblyName, [System.Reflection.Emit.AssemblyBuilderAccess]::Run)
    $module = $assembly.DefineDynamicModule("CountedRunJob")
    $type = $module.DefineType("CountedRunJob.Native", "Public,Class,Abstract,Sealed")
    $attributes = [System.Reflection.MethodAttributes]"Public,Static,PinvokeImpl,HideBySig"
    $declare = {
        param($Function, [Type]$Returns, [Type[]]$Parameters)
        $method = $type.DefinePInvokeMethod(
            $Function, "kernel32.dll", $attributes, [System.Reflection.CallingConventions]::Standard,
            $Returns, $Parameters,
            [System.Runtime.InteropServices.CallingConvention]::Winapi,
            [System.Runtime.InteropServices.CharSet]::Unicode)
        $method.SetImplementationFlags(
            $method.GetMethodImplementationFlags() -bor [System.Reflection.MethodImplAttributes]::PreserveSig)
    }
    # HANDLE CreateJobObjectW(LPSECURITY_ATTRIBUTES, LPCWSTR)
    & $declare "CreateJobObjectW" ([IntPtr]) @([IntPtr], [string])
    # BOOL AssignProcessToJobObject(HANDLE, HANDLE)
    & $declare "AssignProcessToJobObject" ([bool]) @([IntPtr], [IntPtr])
    # BOOL QueryInformationJobObject(HANDLE, int, LPVOID, DWORD, LPDWORD)
    & $declare "QueryInformationJobObject" ([bool]) @([IntPtr], [int], [byte[]], [uint32], [IntPtr])
    # BOOL CloseHandle(HANDLE)
    & $declare "CloseHandle" ([bool]) @([IntPtr])
    return $type.CreateType()
}

function Get-VolumeWrittenBytes {
    $disk = Get-CimInstance -ClassName Win32_PerfRawData_PerfDisk_LogicalDisk -Filter "Name='C:'"
    return [uint64]$disk.DiskWriteBytesPersec
}

$native = Get-JobFunctions
$job = $native::CreateJobObjectW([IntPtr]::Zero, $null)
if ($job -eq [IntPtr]::Zero) {
    throw "the job could not be created"
}

$volumeBefore = Get-VolumeWrittenBytes
$startedAt = Get-Date
$watch = [System.Diagnostics.Stopwatch]::StartNew()

$info = New-Object System.Diagnostics.ProcessStartInfo
$info.FileName = "$env:ComSpec"
$info.Arguments = "/c " + $Command
$info.UseShellExecute = $false
$process = [System.Diagnostics.Process]::Start($info)
if (-not $native::AssignProcessToJobObject($job, $process.Handle)) {
    throw "the process could not be put into the job"
}
$process.WaitForExit()
$exitCode = $process.ExitCode
$watch.Stop()
$volumeAfter = Get-VolumeWrittenBytes

# JOBOBJECT_BASIC_AND_IO_ACCOUNTING_INFORMATION (class 8): the basic accounting (48 bytes), then
# IO_COUNTERS (48 bytes). TotalProcesses is at 36, WriteTransferCount at 80.
$buffer = New-Object byte[] 96
if (-not $native::QueryInformationJobObject($job, 8, $buffer, 96, [IntPtr]::Zero)) {
    throw "the accounting of the job could not be read"
}
$processes = [BitConverter]::ToUInt32($buffer, 36)
$jobWritten = [BitConverter]::ToUInt64($buffer, 80)
$null = $native::CloseHandle($job)

$jobMib = [Math]::Round($jobWritten / 1MB, 1)
$volumeMib = [Math]::Round(($volumeAfter - $volumeBefore) / 1MB, 1)
$seconds = [int][Math]::Round($watch.Elapsed.TotalSeconds)
$row = "{0},{1},{2},{3},{4},{5},{6},{7}" -f $startedAt.ToString("yyyy-MM-ddTHH:mm:ss"), $Step, $Name, $exitCode, $seconds, $jobMib, $volumeMib, $processes
[IO.File]::AppendAllText($Tally, $row + "`n", (New-Object System.Text.UTF8Encoding($false)))

$rows = Import-Csv -Path $Tally
$soFarMib = ($rows | ForEach-Object { [double]$_.job_written_mib } | Measure-Object -Sum).Sum
$soFarGib = [Math]::Round($soFarMib / 1024, 2)
Write-Host ""
Write-Host "COUNTED  $Name  exit $exitCode  $seconds s  job $jobMib MiB  volume $volumeMib MiB  processes $processes"
Write-Host "SO FAR   $soFarGib GiB of the phase$(if ($Line -gt 0) { " (line $Line GiB)" })"
if ($Line -gt 0 -and $soFarGib -ge $Line) {
    Write-Host "THE LINE IS REACHED: stop and ask"
}
exit $exitCode
