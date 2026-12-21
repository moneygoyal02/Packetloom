<#
.SYNOPSIS
    The sixth run of the end-to-end test: the built program with real browsers, through the
    extension and the bridge (Phase 7, subphase 7F).

.DESCRIPTION
    What scripts\desktop-e2e.ps1 does for the window, this does for the way in from a browser
    (docs/phase-7-plan.md, sections 5 and 16; docs/api.md, sections 1.19 and 1.20). It is a
    script of its own so that it can run without the five runs of that one, and it keeps to a
    folder of its own below target\tmp\desktop-runs as they do.

      - The program starts on the folder of this run, with a test server on the loopback
        interface that serves pages and files to a browser. A page of the server signs the
        browser in with a cookie and sends it to a file a second later; the engine, which has no
        session of the browser's, asks the same address without the cookie and is answered, by
        the address: the file, 401, the page of a sign-in with status 200, or the file three
        seconds late.
      - The Browsers page of the settings lists the four browsers: those of this machine with
        their state, the others as not found. Each browser of this machine is registered from
        the page and removed again: the key of the user's hive names the manifest the engine
        wrote into the data folder of this run, which names the bridge beside the engine and the
        extension's origin and nothing else; after the removal both are gone, and a host of
        another program beside ours is left as it was. The rule for the local network is
        switched on from the page, since the server of this run is on this machine.
      - For the browsers, the run registers a host manifest of its own, which names a copy of
        the bridge in the folder of this run with the file of a test run beside it and no shell
        (the owner's note on D125): that bridge reaches the engine of this run, and
        target\release stays as it is built. A message to that bridge says that the engine of
        the run is running.
      - Each browser that is driven (Microsoft Edge and Brave, where they are installed) starts
        with a profile of this run's own, made for it in the run's folder, and loads the
        unpacked extension of this build from the command line; the user's own profiles are not
        touched. The browser is sent to the pages of the server through its own debugging port
        on the loopback interface, and is ended by force at the end, it alone.
      - A download the engine is given as the browser was is taken: the browser's own is
        cancelled and erased, the engine completes the file, with the digest of the server's,
        and the window lists it. A download behind the login, one that is a page to the engine,
        and one whose server answers the engine too late stay with the browser, which completes
        them; the engine asked once, and of the download nothing is on record, in the window or
        on the disk. With capture switched off on the page, a download stays with the browser
        and the engine asks nothing. A bridge that answers nothing leaves the download with the
        browser after the extension's wait.
      - Links handed to the bridge, as the browser's menu hands them, open the window's dialog
        for many addresses with them, and nothing is added.
      - When the program has quit, every key of the user's hive this run wrote is gone, what was
        there before is as it was, and the application's folder of the user is as it was.

    The menu of the browser is not driven: no key is pressed and the pointer is not moved by
    this script. Google Chrome no longer loads an unpacked extension from the command line and
    is checked by hand (Decision F of the plan).

    The program's window opens once, and each browser that is driven opens a window of its own
    for the time of its part. Nothing is installed and no elevation is needed. The program has
    to be built already (pnpm build), with the extension's packages; without -SkipBuild the
    test server is built first.

.EXAMPLE
    powershell -ExecutionPolicy Bypass -File scripts\desktop-e2e-browsers.ps1 -SkipBuild

.EXAMPLE
    powershell -ExecutionPolicy Bypass -File scripts\desktop-e2e-browsers.ps1 -Browsers edge -Patience 8
#>
[CmdletBinding()]
param(
    # How many times as long as on a developer's machine every wait may last.
    [ValidateRange(1, 60)][double]$Patience = 1,
    # The browsers to drive, of those that are installed: each loads the unpacked extension of
    # this build from its command line.
    [ValidateSet("edge", "brave")][string[]]$Browsers = @("edge", "brave"),
    # Use the test server as it was built before.
    [switch]$SkipBuild,
    # The browsers start the bridge of the run through a batch file that keeps what the bridge
    # writes to its standard error, which a bridge of a test run writes its reasons to, and the
    # arguments it was given; both are printed when a check fails. Without it the manifest names
    # the bridge itself.
    [switch]$BridgeErrors
)

. (Join-Path $PSScriptRoot "engine-common.ps1")
Set-Patience $Patience
$startedAt = [DateTime]::UtcNow

$argumentsVariable = "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS"
if ([Environment]::GetEnvironmentVariable($argumentsVariable)) {
    throw "$argumentsVariable is set. The WebView would not be the one the program starts on its own. Clear it first."
}
Assert-ProgramNotRunning
$programPath = Get-ProgramPath
$programs = Build-EnginePrograms -Profile release -SkipBuild:$SkipBuild
$release = Split-Path -Parent $programPath
$bridgeProgram = Join-Path $release "packetloom-bridge.exe"
if (-not (Test-Path -LiteralPath $bridgeProgram)) {
    throw "The bridge has not been built beside the program ($bridgeProgram). Run: pnpm build"
}
$packageFolder = Join-Path (Get-RepositoryRoot) "apps\browser-extension\dist"

# --- What this run knows of the browsers ----------------------------------------------------------

# The name of the host the extension asks for, the id the unpacked extension has in the browsers
# built on Chromium (from the key of its manifest), and the key below the user's hive that the
# tests of the program write under (crates/platform-services/src/browsers.rs).
$script:HostName = "in.moneygoyal.packetloom"
$script:ExtensionId = "fgjcnmflifiimjdbalikfhmbafimdcbf"
$script:ExtensionOrigin = "chrome-extension://$script:ExtensionId/"
$script:TestsKey = "Software\in.moneygoyal.packetloom.tests"
# The keys below `Software` in which the browsers look for the hosts of the user on Windows.
# Brave looks in Google Chrome's, not in its own (docs/roadmap.md, D129): the two are registered
# together. Brave's own key is watched all the same, for nothing of the run to be written there.
$script:Vendors = [ordered]@{
    chrome  = "Google\Chrome"
    edge    = "Microsoft\Edge"
    brave   = "Google\Chrome"
    firefox = "Mozilla"
}
$script:Watched = @("Google\Chrome", "Microsoft\Edge", "BraveSoftware\Brave-Browser", "Mozilla")
# The manifest of each browser in the data folder: Brave's is Chrome's.
$script:ManifestOf = @{ chrome = "chrome"; edge = "edge"; brave = "chrome"; firefox = "firefox" }
$script:Browsers4 = @("chrome", "edge", "brave", "firefox")
$script:Labels = @{
    chrome  = "Google Chrome"
    edge    = "Microsoft Edge"
    brave   = "Brave"
    firefox = "Mozilla Firefox"
}
# Where each browser that can be driven is installed, and the package of the extension it loads.
$script:BrowserPrograms = @{
    edge  = @("${env:ProgramFiles(x86)}\Microsoft\Edge\Application\msedge.exe", "$env:ProgramFiles\Microsoft\Edge\Application\msedge.exe")
    brave = @("$env:ProgramFiles\BraveSoftware\Brave-Browser\Application\brave.exe", "$env:LOCALAPPDATA\BraveSoftware\Brave-Browser\Application\brave.exe")
}
$script:PackageOf = @{ edge = "edge"; brave = "chrome" }

# The program of a browser that is installed, or $null.
function Find-BrowserProgram {
    param([Parameter(Mandatory)][string]$Browser)
    foreach ($candidate in $script:BrowserPrograms[$Browser]) {
        if ($candidate -and (Test-Path -LiteralPath $candidate)) {
            return $candidate
        }
    }
    return $null
}

# The key below HKEY_CURRENT_USER that tells `Browser` where the manifest of our host is.
function Get-HostKeyPath {
    param([Parameter(Mandatory)][string]$Browser)
    return "Software\$($script:Vendors[$Browser])\NativeMessagingHosts\$script:HostName"
}

# What the user's hive says of our host and of the keys around it, for each key of a vendor that
# is watched: whether its key of the hosts is there, the value of our host's key, or $null where
# it is not there, and the other hosts. And whether the key of the program's tests is there.
function Get-HiveState {
    $state = [ordered]@{}
    $user = [Microsoft.Win32.Registry]::CurrentUser
    foreach ($vendor in $script:Watched) {
        $hosts = $user.OpenSubKey("Software\$vendor\NativeMessagingHosts")
        $own = $user.OpenSubKey("Software\$vendor\NativeMessagingHosts\$script:HostName")
        $value = $null
        if ($null -ne $own) {
            $value = [string]$own.GetValue("")
            $own.Close()
        }
        $others = @()
        if ($null -ne $hosts) {
            $others = @($hosts.GetSubKeyNames() | Where-Object { $_ -ne $script:HostName } | Sort-Object)
            $hosts.Close()
        }
        # The key of the vendor and the one above it, which a registration makes where they
        # are not there yet: whether each is there.
        $vendorKeys = @("Software\$vendor", "Software\$($vendor.Split('\')[0])" | Select-Object -Unique)
        $there = @(foreach ($path in $vendorKeys) {
                $key = $user.OpenSubKey($path)
                if ($null -ne $key) {
                    $key.Close()
                    $path
                }
            })
        $state[$vendor] = [pscustomobject]@{ HostsKey = ($null -ne $hosts); Own = $value; Others = ($others -join ","); Vendor = ($there -join ",") }
    }
    $tests = $user.OpenSubKey($script:TestsKey)
    $state["tests"] = [pscustomobject]@{ HostsKey = ($null -ne $tests); Own = $null; Others = ""; Vendor = "" }
    if ($null -ne $tests) {
        $tests.Close()
    }
    return $state
}

function Format-HiveState {
    param([Parameter(Mandatory)]$State)
    $parts = foreach ($name in $State.Keys) {
        $one = $State[$name]
        $own = if ($null -eq $one.Own) { "no key of ours" } else { "our key: $($one.Own)" }
        "${name}: key of hosts $(if ($one.HostsKey) { 'there' } else { 'not there' }), $own$(if ($one.Others) { ", others: $($one.Others)" })$(if ($name -ne 'tests') { ", keys of the vendor there: $(if ($one.Vendor) { $one.Vendor } else { 'none' })" })"
    }
    return ($parts -join "; ")
}

# Tells a browser where a manifest of our host is, in the user's hive: what the engine writes on
# registration, written here for the run's own manifest.
function Set-HostKey {
    param([Parameter(Mandatory)][string]$Browser, [Parameter(Mandatory)][string]$Manifest)
    $key = [Microsoft.Win32.Registry]::CurrentUser.CreateSubKey((Get-HostKeyPath -Browser $Browser))
    try {
        $key.SetValue("", $Manifest, [Microsoft.Win32.RegistryValueKind]::String)
    } finally {
        $key.Close()
    }
}

# Puts the user's hive back as it was before the run: our host's key as it was, or gone; and a
# key of the hosts that the run made and that holds nothing, gone. Says what it did.
function Restore-Hive {
    param([Parameter(Mandatory)]$Before)
    $done = New-Object System.Collections.Generic.List[string]
    foreach ($vendor in $script:Watched) {
        try {
            Restore-VendorKeys -Vendor $vendor -Was $Before[$vendor] -Done $done
        } catch {
            $done.Add("could not put back what is below ${vendor}: $_")
        }
    }
    # Whatever went wrong above, no key of our host is left that names a file of this run.
    $user = [Microsoft.Win32.Registry]::CurrentUser
    $run = Get-RunFolders
    foreach ($vendor in $script:Watched) {
        $ownPath = "Software\$vendor\NativeMessagingHosts\$script:HostName"
        $own = $user.OpenSubKey($ownPath)
        if ($null -eq $own) {
            continue
        }
        $named = "$($own.GetValue(''))"
        $own.Close()
        if ($named.StartsWith($run, [StringComparison]::OrdinalIgnoreCase)) {
            $user.DeleteSubKey($ownPath, $false)
            $done.Add("removed a key of our host below $vendor that named a file of this run, which was left")
        }
    }
    return $done.ToArray()
}

# Puts back what is below the key of one vendor (Restore-Hive), and adds what it did to `Done`.
# `Was` is what Get-HiveState said of that vendor before the run.
function Restore-VendorKeys {
    param(
        [Parameter(Mandatory)][string]$Vendor,
        [Parameter(Mandatory)]$Was,
        [Parameter(Mandatory)][AllowEmptyCollection()][System.Collections.Generic.List[string]]$Done
    )
    $user = [Microsoft.Win32.Registry]::CurrentUser
    $hostsPath = "Software\$Vendor\NativeMessagingHosts"
    $ownPath = "$hostsPath\$script:HostName"
    $own = $user.OpenSubKey($ownPath)
    if ($null -ne $own) {
        $own.Close()
        if ($null -eq $Was.Own) {
            $user.DeleteSubKey($ownPath, $false)
            $Done.Add("removed the key of our host below $Vendor")
        }
    }
    if ($null -ne $Was.Own) {
        $key = $user.CreateSubKey($ownPath)
        $key.SetValue("", $Was.Own, [Microsoft.Win32.RegistryValueKind]::String)
        $key.Close()
        $Done.Add("put the key of our host below $Vendor back as it was")
    }
    $hosts = $user.OpenSubKey($hostsPath)
    if ($null -ne $hosts) {
        $hostsEmpty = $hosts.SubKeyCount -eq 0 -and $hosts.ValueCount -eq 0
        $hosts.Close()
        if (-not $Was.HostsKey -and $hostsEmpty) {
            $user.DeleteSubKey($hostsPath, $false)
            $Done.Add("removed the empty key of the hosts below $Vendor, which the run made")
        }
    }
    # The key of the vendor, and the one above it, where the run made them and they hold
    # nothing: the lower first.
    $vendorKeysBefore = @("$($Was.Vendor)".Split(",") | Where-Object { $_ })
    foreach ($vendorPath in @("Software\$Vendor", "Software\$($Vendor.Split('\')[0])" | Select-Object -Unique)) {
        if ($vendorKeysBefore -contains $vendorPath) {
            continue
        }
        $vendorKey = $user.OpenSubKey($vendorPath)
        if ($null -ne $vendorKey) {
            $vendorEmpty = $vendorKey.SubKeyCount -eq 0 -and $vendorKey.ValueCount -eq 0
            $vendorKey.Close()
            if ($vendorEmpty) {
                $user.DeleteSubKey($vendorPath, $false)
                $Done.Add("removed the empty key $vendorPath, which the run made")
            }
        }
    }
}

# The suffix of the doors of a run that keeps to `Folder`, as the program computes it
# (platform_services::endpoint::run_suffix): twelve hexadecimal digits of a 64-bit FNV-1a hash
# of the folder's path, as the program was given it.
function Get-RunSuffix {
    param([Parameter(Mandatory)][string]$Folder)
    $hash = [System.Numerics.BigInteger]::Parse("14695981039346656037")
    $prime = [System.Numerics.BigInteger]::Parse("1099511628211")
    $modulus = [System.Numerics.BigInteger]::Pow(2, 64)
    foreach ($byte in [Text.Encoding]::UTF8.GetBytes($Folder)) {
        $hash = [System.Numerics.BigInteger]::op_ExclusiveOr($hash, [System.Numerics.BigInteger]$byte)
        $hash = [System.Numerics.BigInteger]::Remainder([System.Numerics.BigInteger]::Multiply($hash, $prime), $modulus)
    }
    $low = [System.Numerics.BigInteger]::Remainder($hash, [System.Numerics.BigInteger]::Pow(2, 48))
    return ([uint64]$low).ToString("x12")
}

# Hands one message to a bridge as a browser does, with the extension's origin as its caller,
# and returns what it answered: its exit code, the answer read as JSON, and what it wrote to its
# standard error (a bridge of a test run logs there).
function Invoke-Bridge {
    param(
        [Parameter(Mandatory)][string]$Program,
        [Parameter(Mandatory)][hashtable]$Message,
        [int]$TimeoutMilliseconds = 10000
    )
    $start = New-Object System.Diagnostics.ProcessStartInfo
    $start.FileName = $Program
    $start.Arguments = $script:ExtensionOrigin
    $start.UseShellExecute = $false
    $start.RedirectStandardInput = $true
    $start.RedirectStandardOutput = $true
    $start.RedirectStandardError = $true
    $start.CreateNoWindow = $true
    $process = [System.Diagnostics.Process]::Start($start)
    $errors = $process.StandardError.ReadToEndAsync()
    $body = [Text.Encoding]::UTF8.GetBytes(($Message | ConvertTo-Json -Compress -Depth 5))
    # Four bytes of length, in the order of this machine, then the message.
    $length = [BitConverter]::GetBytes([int]$body.Length)
    $stdin = $process.StandardInput.BaseStream
    $stdin.Write($length, 0, 4)
    $stdin.Write($body, 0, $body.Length)
    $stdin.Flush()
    $process.StandardInput.Close()
    $copy = New-Object System.IO.MemoryStream
    $process.StandardOutput.BaseStream.CopyTo($copy)
    if (-not $process.WaitForExit((Get-Patient $TimeoutMilliseconds))) {
        $process.Kill()
        throw "The bridge did not end within $TimeoutMilliseconds ms."
    }
    $bytes = $copy.ToArray()
    $answer = $null
    if ($bytes.Length -gt 4) {
        $answer = [Text.Encoding]::UTF8.GetString($bytes, 4, $bytes.Length - 4) | ConvertFrom-Json
    }
    return [pscustomobject]@{ ExitCode = $process.ExitCode; Answer = $answer; Errors = $errors.Result }
}

# Writes a host manifest of the run's own: the host, the program, and the extension's origin.
function Write-HostManifest {
    param([Parameter(Mandatory)][string]$Path, [Parameter(Mandatory)][string]$Program)
    $manifest = [ordered]@{
        name            = $script:HostName
        description     = "Packetloom: the bridge of a test run"
        path            = $Program
        type            = "stdio"
        allowed_origins = @($script:ExtensionOrigin)
    }
    [IO.File]::WriteAllText($Path, ($manifest | ConvertTo-Json -Depth 3), (New-Object System.Text.UTF8Encoding($false)))
}

# --- The browsers themselves ----------------------------------------------------------------------

# Starts a browser on a profile of this run's own, made for it, with the unpacked extension of
# this build and its debugging port on the loopback interface; its downloads go into a folder of
# the run's. Returns what the script needs of it.
function Start-TestBrowser {
    param(
        [Parameter(Mandatory)][string]$Browser,
        [Parameter(Mandatory)][string]$Program,
        [Parameter(Mandatory)][string]$Folder
    )
    $profileFolder = Join-Path $Folder "$Browser-profile"
    $downloads = Join-Path $Folder "$Browser-downloads"
    $null = New-Item -ItemType Directory -Force -Path (Join-Path $profileFolder "Default")
    $null = New-Item -ItemType Directory -Force -Path $downloads
    # The folder for its downloads, and no question where to save one: a profile that is made
    # for the run is given its preferences before the browser first reads them.
    $preferences = @{
        download = @{ default_directory = $downloads; prompt_for_download = $false; directory_upgrade = $true }
        savefile = @{ default_directory = $downloads }
    } | ConvertTo-Json -Depth 4
    [IO.File]::WriteAllText((Join-Path $profileFolder "Default\Preferences"), $preferences, (New-Object System.Text.UTF8Encoding($false)))
    $extension = Join-Path $packageFolder $script:PackageOf[$Browser]
    if (-not (Test-Path -LiteralPath (Join-Path $extension "manifest.json"))) {
        throw "The package of the extension for $($script:Labels[$Browser]) has not been built ($extension). Run: pnpm build"
    }
    $arguments = @(
        "--user-data-dir=`"$profileFolder`"",
        "--no-first-run",
        "--no-default-browser-check",
        "--disable-sync",
        "--remote-debugging-port=0",
        "--load-extension=`"$extension`"",
        "about:blank"
    )
    $null = Start-Process -FilePath $Program -ArgumentList ($arguments -join " ") -PassThru
    $portFile = Join-Path $profileFolder "DevToolsActivePort"
    $port = Wait-Until -TimeoutMilliseconds 30000 -IntervalMilliseconds 200 -Condition {
        if (Test-Path -LiteralPath $portFile) {
            $first = @(Get-Content -LiteralPath $portFile -ErrorAction SilentlyContinue)[0]
            if ($first -match '^\d+$') { $first }
        }
    }
    if (-not $port) {
        throw "$($script:Labels[$Browser]) did not open its debugging port."
    }
    return [pscustomobject]@{
        Name      = $Browser
        Label     = $script:Labels[$Browser]
        Profile   = $profileFolder
        Downloads = $downloads
        Debugging = "http" + "://127.0.0.1:$port"
    }
}

# What a browser that was started for the run has open: its targets, each as its kind and its
# address. Windows PowerShell hands a list of JSON back as one object, which is taken apart here.
function Get-BrowserTargets {
    param([Parameter(Mandatory)]$Browser)
    try {
        $list = Invoke-RestMethod -Uri "$($Browser.Debugging)/json/list" -TimeoutSec 5
    } catch {
        return @()
    }
    $targets = New-Object System.Collections.Generic.List[object]
    foreach ($target in @($list)) {
        foreach ($one in @($target)) {
            $properties = $one.PSObject.Properties
            if ($null -ne $properties["type"] -and $null -ne $properties["url"]) {
                $targets.Add([pscustomobject]@{ Kind = "$($one.type)"; Address = "$($one.url)" })
            }
        }
    }
    return $targets.ToArray()
}

# Opens an address in a new tab of a browser that was started for the run.
function Open-BrowserTab {
    param([Parameter(Mandatory)]$Browser, [Parameter(Mandatory)][string]$Address)
    $null = Invoke-RestMethod -Method Put -Uri "$($Browser.Debugging)/json/new?$Address" -TimeoutSec 10
}

# The processes of a browser that was started for the run: those whose command line names its
# profile. The browser the user has open is none of them.
function Get-TestBrowserProcesses {
    param([Parameter(Mandatory)]$Browser)
    $name = if ($Browser.Name -eq "edge") { "msedge.exe" } else { "brave.exe" }
    return @(Get-CimInstance Win32_Process -Filter "Name='$name'" -ErrorAction SilentlyContinue |
            Where-Object { $_.CommandLine -and $_.CommandLine.Contains($Browser.Profile) })
}

# Every process of a browser this run started, by the folder of the run in its command line:
# the browsers of the user name another folder, and none of them is touched.
function Stop-BrowsersOfTheRun {
    param([Parameter(Mandatory)][string]$Folder)
    $ours = @(Get-CimInstance Win32_Process -ErrorAction SilentlyContinue |
            Where-Object { ($_.Name -eq "msedge.exe" -or $_.Name -eq "brave.exe") -and $_.CommandLine -and $_.CommandLine.Contains($Folder) })
    foreach ($process in $ours) {
        Stop-Process -Id $process.ProcessId -Force -ErrorAction SilentlyContinue
    }
    return $ours.Count
}

function Stop-TestBrowser {
    param([Parameter(Mandatory)]$Browser)
    foreach ($process in (Get-TestBrowserProcesses -Browser $Browser)) {
        Stop-Process -Id $process.ProcessId -Force -ErrorAction SilentlyContinue
    }
    $null = Wait-Until -TimeoutMilliseconds 10000 -IntervalMilliseconds 200 -Condition {
        @(Get-TestBrowserProcesses -Browser $Browser).Count -eq 0
    }
}

# Waits until the browser's own download of `Name` is complete in its folder: the file there,
# of the size the server serves, and nothing of it left that is still being written.
function Wait-BrowserDownload {
    param([Parameter(Mandatory)]$Browser, [Parameter(Mandatory)][string]$Name, [Parameter(Mandatory)][long]$Size)
    $file = Join-Path $Browser.Downloads $Name
    return Wait-Until -TimeoutMilliseconds 30000 -IntervalMilliseconds 200 -Condition {
        $partial = @(Get-ChildItem -LiteralPath $Browser.Downloads -Filter "*.crdownload" -ErrorAction SilentlyContinue)
        (Test-Path -LiteralPath $file) -and (Get-Item -LiteralPath $file).Length -eq $Size -and $partial.Count -eq 0
    }
}

# What the engine of the run has on record of a name: the rows whose name or address holds it.
function Get-EngineRows {
    param([Parameter(Mandatory)][string]$Text)
    $listed = Invoke-Cli -Arguments @("--json", "list", "--text", $Text)
    if ($listed.ExitCode -ne 0 -or $null -eq $listed.Json) {
        throw "The engine of the run could not be asked for its list: $($listed.Errors -join ' ')"
    }
    return @($listed.Json.rows)
}

# The files of the engine's folders of the run (its data, with the partial files, and the
# folder for downloads) whose names begin with `Name`.
function Get-RunFilesNamed {
    param([Parameter(Mandatory)][string]$Name)
    $found = @()
    foreach ($below in "data", "downloads") {
        $folder = Join-Path $folders $below
        if (Test-Path -LiteralPath $folder) {
            $found += @(Get-ChildItem -LiteralPath $folder -Recurse -File -ErrorAction SilentlyContinue |
                    Where-Object { $_.Name.StartsWith($Name) })
        }
    }
    return $found
}

# The requests the test server had for a path: by the browser, with the cookie of its sign-in,
# and by the engine, without it.
function Get-PathRequests {
    param([Parameter(Mandatory)]$Server, [Parameter(Mandatory)][string]$Path)
    $log = (Send-ServerLine -Server $Server -Line "log") | ConvertFrom-Json
    $of = @($log.requests | Where-Object { $_.path -eq $Path })
    return [pscustomobject]@{
        Browser = @($of | Where-Object { $_.signed_in }).Count
        Engine  = @($of | Where-Object { -not $_.signed_in }).Count
    }
}

# Whether a browser is installed for this user, by the signs the engine looks for (its program
# in a folder of programs, or its folder of the user's data; crates/platform-services/src/browsers.rs).
function Test-BrowserThere {
    param([Parameter(Mandatory)][string]$Browser)
    $programs = @{
        chrome  = "Google\Chrome\Application\chrome.exe"
        edge    = "Microsoft\Edge\Application\msedge.exe"
        brave   = "BraveSoftware\Brave-Browser\Application\brave.exe"
        firefox = "Mozilla Firefox\firefox.exe"
    }
    $data = @{
        chrome  = Join-Path "$env:LOCALAPPDATA" "Google\Chrome\User Data"
        edge    = Join-Path "$env:LOCALAPPDATA" "Microsoft\Edge\User Data"
        brave   = Join-Path "$env:LOCALAPPDATA" "BraveSoftware\Brave-Browser\User Data"
        firefox = Join-Path "$env:APPDATA" "Mozilla\Firefox\Profiles"
    }
    foreach ($folder in @($env:ProgramFiles, ${env:ProgramFiles(x86)}, $env:LOCALAPPDATA)) {
        if ($folder -and (Test-Path -LiteralPath (Join-Path $folder $programs[$Browser]))) {
            return $true
        }
    }
    return (Test-Path -LiteralPath $data[$Browser])
}

$checks = New-CheckList
Add-PatienceCheck $checks $PSBoundParameters
$ownBefore = Get-OwnFolderState
$hiveBefore = Get-HiveState
Add-Check $checks "before the run the user's hive holds no key of the program's tests" (
    -not $hiveBefore["tests"].HostsKey) (Format-HiveState $hiveBefore)
$folders = New-RunFolders -Name "e2e-browsers"
# What the server serves: two mebibytes, under every name.
$fileSize = 2 * 1024 * 1024
$driven = @(foreach ($name in $Browsers) {
        $path = Find-BrowserProgram -Browser $name
        if ($path) {
            [pscustomobject]@{ Name = $name; Program = $path }
        } else {
            Write-Host "note: $($script:Labels[$name]) is not installed on this machine and is not driven"
        }
    })

# Named before anything can fail, for what is said about a run that stopped early.
$server = $null
$program = $null
$window = $null
$running = New-Object System.Collections.Generic.List[object]
$hiveRestored = @()
try {
    # --- The test server and the program --------------------------------------------------------
    $server = Start-FaultServer -Path $programs.Server -Arguments @("--size", "$fileSize", "--seed", "7007")
    $base = "http" + "://$($server.Info.address)"
    Add-Check $checks "the test server listens on the loopback interface and says what it serves" (
        "$($server.Info.address)" -match '^127\.0\.0\.1:\d+$' -and [long]$server.Info.size -eq $fileSize) "$($server.Info.size) bytes at $($server.Info.address)"

    $program = Start-Program
    $window = Wait-MainWindow -ProcessId $program.Id
    if ($null -eq $window) {
        throw "The program showed no window."
    }
    $status = Wait-EngineStatus -Window $window
    Add-Check $checks "the program shows its window and its page connects to the engine" ($null -ne $status) "$status"

    # The folder for downloads, and the way to the server whatever proxy this machine is set to:
    # through the command-line client, as a user would set them on their pages.
    $destination = Join-Path $folders "downloads"
    $null = New-Item -ItemType Directory -Force -Path $destination
    $patch = @{ engine = @{ download_folder = $destination; proxy = @{ kind = "none" } } } | ConvertTo-Json -Compress -Depth 4
    $set = Invoke-Cli -Arguments @("settings", "set", $patch)
    Add-Check $checks "the folder for downloads is set through the command-line client" ($set.ExitCode -eq 0) "exit $($set.ExitCode)"

    # --- The Browsers page and the registration ---------------------------------------------------
    Open-Settings -Window $window
    Open-SettingsPage -Window $window -Name "Browsers"
    $bridgeSaid = Wait-PageText -Window $window -Pattern '^The bridge the browsers start: '
    Add-Check $checks "the Browsers page names the bridge beside the engine as the program the browsers start" (
        "$bridgeSaid" -eq "The bridge the browsers start: $bridgeProgram") "$bridgeSaid"
    $here = @($script:Browsers4 | Where-Object { Test-BrowserThere -Browser $_ })
    $said = @(foreach ($browser in $script:Browsers4) {
            $label = $script:Labels[$browser]
            $pattern = if ($here -contains $browser) { '^Not registered: ' } else { '^Not found on this computer\.$' }
            $text = Wait-GroupText -Window $window -Group $label -Pattern $pattern
            [pscustomobject]@{ Browser = $browser; Said = "$text"; AsExpected = ($null -ne $text) }
        })
    Add-Check $checks "the page lists the four browsers: those of this machine as not registered, the others as not found" (
        @($said | Where-Object { -not $_.AsExpected }).Count -eq 0) (($said | ForEach-Object { "$($_.Browser): $($_.Said)" }) -join "; ")

    foreach ($browser in $here) {
        $label = $script:Labels[$browser]
        $before = Get-HiveState
        Invoke-GroupButton -Window $window -Group $label -Name "Register with $label"
        $registered = Wait-GroupText -Window $window -Group $label -Pattern '^Registered: '
        if ($browser -eq "brave" -or $browser -eq "chrome") {
            $partner = if ($browser -eq "brave") { "chrome" } else { "brave" }
            if ($here -contains $partner) {
                $alongside = Wait-GroupText -Window $window -Group $script:Labels[$partner] -Pattern '^Registered: '
                Add-Check $checks "$label and $($script:Labels[$partner]) are registered together, since Brave reads Google Chrome's key" (
                    $null -ne $alongside) "$($script:Labels[$partner]): $alongside"
            }
        }
        $during = Get-HiveState
        $vendor = $script:Vendors[$browser]
        $manifestPath = Join-Path $folders "data\browsers\$($script:ManifestOf[$browser]).json"
        $manifest = $null
        if (Test-Path -LiteralPath $manifestPath) {
            $manifest = Get-Content -LiteralPath $manifestPath -Raw -Encoding UTF8 | ConvertFrom-Json
        }
        $callers = if ($browser -eq "firefox") { "$($manifest.allowed_extensions)" } else { "$($manifest.allowed_origins)" }
        $expected = if ($browser -eq "firefox") { "packetloom@moneygoyal.in" } else { $script:ExtensionOrigin }
        Add-Check $checks "$label is registered from the page: its key in the user's hive names the manifest in the data folder of the run, which names the bridge beside the engine and the extension and nothing else" (
            $null -ne $registered -and $during[$vendor].Own -eq $manifestPath -and $null -ne $manifest -and
            "$($manifest.name)" -eq $script:HostName -and "$($manifest.path)" -eq $bridgeProgram -and
            "$($manifest.type)" -eq "stdio" -and $callers -eq $expected -and
            $null -eq $during["BraveSoftware\Brave-Browser"].Own) "key below ${vendor}: $($during[$vendor].Own); manifest: path $($manifest.path), callers $callers"
        Invoke-GroupButton -Window $window -Group $label -Name "Remove from $label"
        $removed = Wait-GroupText -Window $window -Group $label -Pattern '^Not registered: '
        $after = Get-HiveState
        Add-Check $checks "$label's registration is removed from the page: the key and the manifest are gone, and the hosts of other programs beside it are as they were" (
            $null -ne $removed -and $null -eq $after[$vendor].Own -and -not (Test-Path -LiteralPath $manifestPath) -and
            $after[$vendor].Others -eq $before[$vendor].Others) "before: $(Format-HiveState $before); after: $(Format-HiveState $after)"
    }

    # The server of this run is on this machine: the user's rule lets captures through to it.
    Set-PageBoxTicked -Window $window -Name "Also from this computer and the local network (opt-in)"
    $rules = (Invoke-Cli -Arguments @("--json", "settings", "get")).Json.browser.rules
    Add-Check $checks "the rule for the local network is switched on from the page, and the engine has it" (
        $rules.local_network -eq $true) "$($rules | ConvertTo-Json -Compress)"
    Close-Settings -Window $window

    # --- The bridge of this run -------------------------------------------------------------------
    # A copy of the bridge in the folder of the run, with the file of a test run beside it and no
    # shell, so that it reaches the engine of this run; target\release stays as it is built.
    $bridgeFolder = Join-Path $folders "bridge"
    $null = New-Item -ItemType Directory -Force -Path $bridgeFolder
    $runBridge = Join-Path $bridgeFolder "packetloom-bridge.exe"
    Copy-Item -LiteralPath $bridgeProgram -Destination $runBridge
    $suffix = Get-RunSuffix -Folder $folders
    [IO.File]::WriteAllText((Join-Path $bridgeFolder "packetloom-bridge.test-run"), "$suffix`n", [Text.Encoding]::ASCII)
    $runManifest = Join-Path $bridgeFolder "$script:HostName.json"
    $started = $runBridge
    if ($BridgeErrors) {
        $started = Join-Path $bridgeFolder "bridge-with-errors.bat"
        $wrapper = @(
            '@echo %* >> "%~dp0bridge-calls.log"',
            '@"%~dp0packetloom-bridge.exe" %* 2>> "%~dp0bridge-errors.log"'
        ) -join "`r`n"
        [IO.File]::WriteAllText($started, $wrapper + "`r`n", [Text.Encoding]::ASCII)
    }
    Write-HostManifest -Path $runManifest -Program $started
    $ping = Invoke-Bridge -Program $runBridge -Message @{ v = 1; id = "p1"; type = "ping" }
    Add-Check $checks "a copy of the bridge in the folder of the run, with the file of a test run and without the shell beside it, reaches the engine of the run" (
        $ping.ExitCode -eq 0 -and $ping.Answer.running -eq $true -and
        -not (Test-Path -LiteralPath (Join-Path $bridgeFolder "packetloom.exe"))) "suffix $suffix; answer: $($ping.Answer | ConvertTo-Json -Compress)"
    Add-Check $checks "target\release holds no file of a test run beside its bridge" (
        -not (Test-Path -LiteralPath (Join-Path $release "packetloom-bridge.test-run")))
    # A host that answers nothing: it says that it was started, waits ten seconds and ends.
    $silent = Join-Path $bridgeFolder "silent.bat"
    $silentCalls = Join-Path $bridgeFolder "silent-calls.log"
    [IO.File]::WriteAllText($silent, "@echo %* >> `"%~dp0silent-calls.log`"`r`n@ping -n 11 127.0.0.1 > nul`r`n", [Text.Encoding]::ASCII)
    $silentManifest = Join-Path $bridgeFolder "silent.json"
    Write-HostManifest -Path $silentManifest -Program $silent

    # --- The browsers -----------------------------------------------------------------------------
    foreach ($one in $driven) {
        $label = $script:Labels[$one.Name]
        $mark = $one.Name
        Set-HostKey -Browser $one.Name -Manifest $runManifest
        $browser = Start-TestBrowser -Browser $one.Name -Program $one.Program -Folder $folders
        $running.Add($browser)
        $worker = Wait-Until -TimeoutMilliseconds 30000 -IntervalMilliseconds 250 -Condition {
            Get-BrowserTargets -Browser $browser |
                Where-Object { $_.Kind -eq "service_worker" -and $_.Address.StartsWith($script:ExtensionOrigin) } |
                Select-Object -First 1
        }
        Add-Check $checks "$label starts on a profile of this run's own and loads the unpacked extension of this build, with the id the bridge accepts" (
            $null -ne $worker) "$(if ($null -ne $worker) { $worker.Address })"
        if ($null -eq $worker) {
            Stop-TestBrowser -Browser $browser
            continue
        }

        # Taken: the engine is given the file as the browser was.
        $name = "taken-$mark.zip"
        Open-BrowserTab -Browser $browser -Address "$base/browser/go/plain/$name"
        $row = Wait-Until -TimeoutMilliseconds 30000 -IntervalMilliseconds 250 -Condition {
            Get-EngineRows -Text $name | Where-Object { $_.file_name -eq $name -and $_.state -eq "completed" } | Select-Object -First 1
        }
        $file = Join-Path $destination $name
        $digest = ""
        if (Test-Path -LiteralPath $file) {
            $digest = (Get-FileHash -Algorithm SHA256 -LiteralPath $file).Hash.ToLowerInvariant()
        }
        # The browser's own download is cancelled and erased: nothing of it in its folder.
        $erased = Wait-Until -TimeoutMilliseconds 5000 -IntervalMilliseconds 250 -Condition {
            @(Get-ChildItem -LiteralPath $browser.Downloads -File -ErrorAction SilentlyContinue).Count -eq 0
        }
        $inBrowser = @(Get-ChildItem -LiteralPath $browser.Downloads -File -ErrorAction SilentlyContinue | ForEach-Object { $_.Name })
        $asked = Get-PathRequests -Server $server -Path "/browser/plain/$name"
        $from = if ($null -ne $row) { "$($row.origin.browser)" } else { "" }
        Add-Check $checks "${label}: a download the engine is given as the browser was is taken: the engine completes the file with the server's digest and the browser on its record, and the browser's own download is cancelled and erased" (
            $null -ne $row -and $digest -eq "$($server.Info.sha256)" -and $from -eq $mark -and $erased -and
            $asked.Browser -ge 1 -and $asked.Engine -ge 1) "state $(if ($null -ne $row) { $row.state } else { 'not on record' }), from $from; digest $digest; in the browser's folder: $($inBrowser -join ', '); asked by the browser $($asked.Browser), by the engine $($asked.Engine)"
        $listed = Wait-PageText -Window $window -Pattern ([regex]::Escape($name))
        Add-Check $checks "${label}: the window lists the download that was taken" ($null -ne $listed) "$listed"

        # Left to the browser: the engine is not given the file, and is told so within the wait.
        $cases = [ordered]@{
            login = "behind a login the engine is not past (401)"
            page  = "that the server answers the engine with the page of a sign-in"
            slow  = "whose server answers the engine three seconds late"
        }
        foreach ($case in $cases.Keys) {
            $name = "$case-$mark.zip"
            Open-BrowserTab -Browser $browser -Address "$base/browser/go/$case/$name"
            $kept = Wait-BrowserDownload -Browser $browser -Name $name -Size $fileSize
            $clean = Wait-Until -TimeoutMilliseconds 10000 -IntervalMilliseconds 250 -Condition {
                @(Get-EngineRows -Text $name).Count -eq 0 -and @(Get-RunFilesNamed -Name $name).Count -eq 0
            }
            $asked = Get-PathRequests -Server $server -Path "/browser/$case/$name"
            $shown = @(Get-PageTexts -Window $window | Where-Object { $_ -match [regex]::Escape($name) })
            Add-Check $checks "${label}: a download $($cases[$case]) stays with the browser, which completes it; the engine asked once, and nothing of it is on record, in the window or on the disk" (
                $kept -and $clean -and $asked.Engine -eq 1 -and $shown.Count -eq 0) "kept by the browser: $([bool]$kept); asked by the browser $($asked.Browser), by the engine $($asked.Engine); on record: $(@(Get-EngineRows -Text $name).Count); files of the engine: $(@(Get-RunFilesNamed -Name $name).Count); in the window: $($shown.Count)"
        }

        # Capture switched off on the page: the engine refuses, and asks nothing.
        Open-Settings -Window $window
        Open-SettingsPage -Window $window -Name "Browsers"
        Clear-PageBox -Window $window -Name "Take over downloads that a browser begins"
        Close-Settings -Window $window
        $name = "off-$mark.zip"
        Open-BrowserTab -Browser $browser -Address "$base/browser/go/plain/$name"
        $kept = Wait-BrowserDownload -Browser $browser -Name $name -Size $fileSize
        $asked = Get-PathRequests -Server $server -Path "/browser/plain/$name"
        Add-Check $checks "${label}: with capture switched off on the page, a download stays with the browser and the engine asks nothing" (
            $kept -and $asked.Engine -eq 0 -and @(Get-EngineRows -Text $name).Count -eq 0) "kept: $([bool]$kept); asked by the browser $($asked.Browser), by the engine $($asked.Engine)"
        Open-Settings -Window $window
        Open-SettingsPage -Window $window -Name "Browsers"
        Set-PageBoxTicked -Window $window -Name "Take over downloads that a browser begins"
        Close-Settings -Window $window

        # A bridge that answers nothing: the browser keeps the download after the extension's wait.
        Set-HostKey -Browser $one.Name -Manifest $silentManifest
        $name = "silent-$mark.zip"
        $asking = [Diagnostics.Stopwatch]::StartNew()
        Open-BrowserTab -Browser $browser -Address "$base/browser/go/plain/$name"
        $kept = Wait-BrowserDownload -Browser $browser -Name $name -Size $fileSize
        $took = $asking.ElapsedMilliseconds
        $asked = Get-PathRequests -Server $server -Path "/browser/plain/$name"
        $startedSilent = @(Get-Content -LiteralPath $silentCalls -ErrorAction SilentlyContinue).Count
        Add-Check $checks "${label}: a bridge that answers nothing, which the browser started, leaves the download with the browser after the extension's wait, and the engine asks nothing" (
            $kept -and $startedSilent -ge 1 -and $asked.Engine -eq 0 -and @(Get-EngineRows -Text $name).Count -eq 0) "kept: $([bool]$kept) after $took ms from the opening of the page (which sends the browser on after one second); the silent host was started $startedSilent time(s) in all; asked by the engine $($asked.Engine)"
        Remove-Item -LiteralPath $silentCalls -ErrorAction SilentlyContinue
        Set-HostKey -Browser $one.Name -Manifest $runManifest

        Stop-TestBrowser -Browser $browser
        $left = @(Get-TestBrowserProcesses -Browser $browser).Count
        Add-Check $checks "${label} is ended, it alone: no process of its profile is left" ($left -eq 0) "left: $left"
    }

    # --- Links a browser offers -------------------------------------------------------------------
    # As the browser's menu hands them to the bridge: the window comes to the front, from being
    # minimised, with its dialog for many addresses, and nothing is added. The window takes the
    # keys when it comes, as it does for a user who has just chosen the entry of the menu; what
    # had them before gets them back afterwards.
    $holder = Get-HolderOfTheKeys
    Set-WindowMinimized -Window $window
    $links = @("$base/browser/plain/link-one.zip", "$base/browser/plain/link-two.zip")
    $offer = Invoke-Bridge -Program $runBridge -Message @{ v = 1; id = "a1"; type = "add_urls"; browser = "edge"; urls = $links; page = "$base/browser/" }
    $front = Wait-Until -TimeoutMilliseconds 10000 -IntervalMilliseconds 200 -Condition {
        "$(Get-WindowVisualState -Window $window)" -ne "Minimized"
    }
    $field = Wait-PageElement -Window $window -Name "Addresses" -Kind "Edit"
    # The addresses in the field, as the dialog reads them: a key that somebody pressed elsewhere
    # while the window came to the front would stand beside them, and is said.
    $held = "$(Get-PageFieldText -Window $window -Name "Addresses")"
    $offered = @([regex]::Matches($held, 'https?://[^\s]+') | ForEach-Object { $_.Value -replace '^.*?(https?://)', '$1' })
    $typedBeside = ($held -replace 'https?://[^\s]+', '' -replace '\s', '')
    $note = Wait-PageText -Window $window -Pattern '^Microsoft Edge offered 2 links\.'
    Add-Check $checks "links handed to the bridge, as a browser's menu hands them, bring the window to the front with its dialog for many addresses, which holds them" (
        $offer.Answer.accepted -eq $true -and $front -and $null -ne $field -and ($offered -join " ") -eq ($links -join " ") -and $null -ne $note) "answer: $($offer.Answer | ConvertTo-Json -Compress); window: $(Get-WindowVisualState -Window $window); addresses in the field: $($offered -join ' | ')$(if ($typedBeside) { "; typed beside them while the window had the keys: $($typedBeside.Length) character(s)" }); $note"
    Invoke-PageButton -Window $window -Name "Cancel"
    $closed = Wait-Until -TimeoutMilliseconds 5000 -IntervalMilliseconds 100 -Condition {
        $null -eq (Find-PageElement -Window $window -Name "Addresses" -Kind "Edit")
    }
    Add-Check $checks "nothing of the links is added, and the dialog closes" (
        $closed -and @(Get-EngineRows -Text "link-").Count -eq 0) "on record: $(@(Get-EngineRows -Text 'link-').Count)"
    if ($null -ne $holder) {
        $null = Set-HolderOfTheKeys -Holder $holder
    }

    # --- The end ----------------------------------------------------------------------------------
    $exit = Request-ProgramQuit
    $gone = Wait-Until -TimeoutMilliseconds 15000 -Condition { $program.HasExited }
    Add-Check $checks "the program quits in order" ($exit -eq 0 -and $gone) "exit code of the request $exit"
} catch {
    Add-Check $checks "the test ran to its end" $false "$_"
    $shown = $null
    if ($null -ne $program -and -not $program.HasExited) {
        $shown = Get-MainWindow -ProcessId $program.Id
    }
    Write-PageDiagnostics -Program $program -Window $shown
} finally {
    foreach ($browser in $running) {
        Stop-TestBrowser -Browser $browser
    }
    # One whose start failed is not in the list.
    $stray = Stop-BrowsersOfTheRun -Folder $folders
    if ($stray -gt 0) {
        Write-Warning "$stray process(es) of a browser of this run were ended by force at the end."
    }
    Stop-ProgramQuietly
    if ($null -ne $server) {
        $null = Stop-FaultServer -Server $server
    }
    $hiveRestored = Restore-Hive -Before $hiveBefore
}

# Everything the run wrote into the user's hive is gone, and what was there before is as it was.
$hiveAfter = Get-HiveState
$same = $true
foreach ($name in $hiveBefore.Keys) {
    $was = $hiveBefore[$name]
    $now = $hiveAfter[$name]
    if ($was.HostsKey -ne $now.HostsKey -or "$($was.Own)" -ne "$($now.Own)" -or $was.Others -ne $now.Others -or $was.Vendor -ne $now.Vendor) {
        $same = $false
    }
}
Add-Check $checks "the user's hive is as it was before the run: no key of our host that was not there, no key of the tests, and the hosts of other programs as they were" (
    $same -and -not $hiveAfter["tests"].HostsKey) "after: $(Format-HiveState $hiveAfter); put back: $(if ($hiveRestored.Count -gt 0) { $hiveRestored -join '; ' } else { 'nothing was left to put back' })"
Add-OwnFolderCheck $checks $ownBefore

$exitCode = Complete-CheckList $checks "end-to-end test with the browsers"
if ($exitCode -ne 0) {
    foreach ($kept in "bridge-calls.log", "bridge-errors.log") {
        $path = Join-Path $folders "bridge\$kept"
        if (Test-Path -LiteralPath $path) {
            Write-Host "what the bridge of the run was given and wrote ($kept):"
            foreach ($line in (Get-Content -LiteralPath $path)) {
                Write-Host "    $(Hide-UserFolder $line)"
            }
        }
    }
    Write-ProgramLog -Since $startedAt
    Write-Host "the folder of this run is kept: $(Hide-UserFolder $folders)"
} else {
    $null = Wait-WebViewEnded
    Remove-RunFolders
}
exit $exitCode
