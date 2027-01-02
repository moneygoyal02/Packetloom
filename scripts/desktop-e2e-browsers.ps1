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
      - Each browser that is driven (Microsoft Edge, Brave and Mozilla Firefox, where they are
        installed) starts with a profile of this run's own, made for it in the run's folder;
        the user's own profiles are not touched. Edge and Brave load the unpacked extension of
        this build from the command line, and are sent to the pages of the server through their
        debugging port on the loopback interface. Firefox is given the add-on through its
        remote debugging protocol on the loopback interface, as a temporary add-on of that
        profile, and its one tab is sent to the pages the same way (docs/roadmap.md, D129; the
        code of that protocol is this script's alone). Each is ended by force at the end, it
        alone.
      - A download the engine is given as the browser was is taken: the browser's own is
        cancelled and erased, the engine completes the file, with the digest of the server's,
        and the window lists it. A download behind the login, one that is a page to the engine,
        and one whose server answers the engine too late stay with the browser, which completes
        them; the engine asked once, and of the download nothing is on record, in the window or
        on the disk. With capture switched off on the page, a download stays with the browser
        and the engine asks nothing. A bridge that answers nothing leaves the download with the
        browser after the extension's wait. Firefox begins a download before its extension is
        asked, so the file it is to give up comes to it slowly (`dribble`), and is still under
        way when the engine has answered.
      - With -Measure, M2 of the plan (docs/phase-7-plan.md, section 9) after the checks of
        Edge: that many downloads begun in Edge, each timed from the browser's request for the
        file, by the server's clock, to the engine's first request and to the engine's answer,
        by the moment of its log. With -MeasureSession, M4 of Phase 8 (docs/phase-8-plan.md,
        section 9) after the checks of the session in Edge: the same timing of downloads behind
        the server's sign-in, the host granted and a Cookie header of 4 KiB going with each.
      - The browser's session (Phase 8, subphase 8B; docs/phase-8-plan.md, section 4.1), last in
        each browser's part: the host of the server is granted the session, in Edge and Brave
        from the popup of the extension, opened as a tab and clicked through the debugging
        protocol as a user clicks, with the browser's own prompt answered through UI Automation;
        in Firefox by the record of grants in its profile, which Firefox reads when the add-on
        starts, so it is started again on the same profile. A download behind the login is then
        taken: the engine asks with the cookie of the browser's sign-in and completes the file.
        One whose server wants more of the browser than its session, the headers of its
        navigation, stays with the browser, with nothing on record or on the disk. Afterwards
        the value of the cookie, which exists nowhere but in
        the test server, is looked for in every file the run left, the WebView's and the
        extension's among them, and found in none.
      - Links handed to the bridge, as the browser's menu hands them, open the window's dialog
        for many addresses with them, and nothing is added.
      - Find media on this page (Phase 8, subphase 8G), in the browsers built on Chromium: the
        popup of the extension, opened as a tab while a page of the server with media elements
        is the active tab, is clicked through the debugging protocol; the extension's script
        reads the page, and the window comes to the front with the Media dialog, the page in its
        field and the addresses of the media listed; nothing is added.
      - When the program has quit, every key of the user's hive this run wrote is gone, taken
        back by the run as it went (the end puts back what a run that stopped early left, and
        says so), what was there before is as it was, and the application's folder of the user
        is as it was.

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
    # this build, Edge and Brave from their command line, Firefox through its debugging protocol.
    [ValidateSet("edge", "brave", "firefox")][string[]]$Browsers = @("edge", "brave", "firefox"),
    # M2 of the plan: how many downloads begun in Edge are timed after its checks. None without it.
    [ValidateRange(0, 500)][int]$Measure = 0,
    # Where the timings of M2 are written, as CSV, with a line of their summary beside it (.txt).
    [string]$MeasureOutput,
    # M4 of Phase 8 (docs/phase-8-plan.md, section 9): that many downloads begun in Edge behind
    # the server's sign-in, with the host granted the browser's session and a Cookie header of
    # 4 KiB, timed as M2's are, after the checks of the session. None without it.
    [ValidateRange(0, 500)][int]$MeasureSession = 0,
    # Where the timings of M4 are written. Beside M2's without this.
    [string]$MeasureSessionOutput,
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
# The id of the add-on in Firefox (crates/ipc-protocol/src/brand.rs).
$script:ExtensionIdFirefox = "packetloom@moneygoyal.in"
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
    edge    = @("${env:ProgramFiles(x86)}\Microsoft\Edge\Application\msedge.exe", "$env:ProgramFiles\Microsoft\Edge\Application\msedge.exe")
    brave   = @("$env:ProgramFiles\BraveSoftware\Brave-Browser\Application\brave.exe", "$env:LOCALAPPDATA\BraveSoftware\Brave-Browser\Application\brave.exe")
    firefox = @("$env:ProgramFiles\Mozilla Firefox\firefox.exe", "${env:ProgramFiles(x86)}\Mozilla Firefox\firefox.exe")
}
$script:PackageOf = @{ edge = "edge"; brave = "chrome"; firefox = "firefox" }
$script:ProcessOf = @{ edge = "msedge.exe"; brave = "brave.exe"; firefox = "firefox.exe" }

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
        # What the browser keeps of its own beside the key of the hosts: Firefox writes below
        # `Software\Mozilla` when it runs, which is the browser's and not the run's.
        $browserKeys = @()
        $vendorKey = $user.OpenSubKey("Software\$vendor")
        if ($null -ne $vendorKey) {
            $browserKeys = @($vendorKey.GetSubKeyNames() | Where-Object { $_ -ne "NativeMessagingHosts" } | Sort-Object)
            $vendorKey.Close()
        }
        $state[$vendor] = [pscustomobject]@{ HostsKey = ($null -ne $hosts); Own = $value; Others = ($others -join ","); Vendor = ($there -join ","); Browser = ($browserKeys -join ",") }
    }
    $tests = $user.OpenSubKey($script:TestsKey)
    $state["tests"] = [pscustomobject]@{ HostsKey = ($null -ne $tests); Own = $null; Others = ""; Vendor = ""; Browser = "" }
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
# key of the hosts that the run made and that holds nothing, gone. Says what it did. The net
# under a run that stopped early: a run that went to its end put each vendor's keys back as soon
# as it was done with them (Restore-VendorKeysNow), and leaves nothing here.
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
    # Whatever went wrong above, no key of our host is left that names a file of this run:
    # strictly below the run's own folder, and nothing else (a folder of another run whose name
    # begins with this one's is not this run's).
    $user = [Microsoft.Win32.Registry]::CurrentUser
    $run = [IO.Path]::GetFullPath((Get-RunFolders)).TrimEnd("\") + "\"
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

# Whether the keys of one vendor are as Get-HiveState read them before the run (`Before`): the
# key of the hosts there or not, our host's key with its value or not, and the other hosts. What
# a browser that ran keeps of its own below the key of the vendor is the browser's and is not
# compared here (the check at the end says it).
function Test-VendorAsBefore {
    param([Parameter(Mandatory)][string]$Vendor, [Parameter(Mandatory)]$Before)
    $was = $Before[$Vendor]
    $now = (Get-HiveState)[$Vendor]
    return ($was.HostsKey -eq $now.HostsKey -and "$($was.Own)" -eq "$($now.Own)" -and $was.Others -eq $now.Others)
}

# Puts back what is below the key of one vendor as soon as the run is done with it
# (Restore-VendorKeys), and says what it did, for the check that follows: the hive is as it was
# by the run's own hand, and Restore-Hive at the end has nothing left to put back.
function Restore-VendorKeysNow {
    param([Parameter(Mandatory)][string]$Vendor, [Parameter(Mandatory)]$Before)
    $done = New-Object System.Collections.Generic.List[string]
    Restore-VendorKeys -Vendor $Vendor -Was $Before[$Vendor] -Done $done
    return $(if ($done.Count -gt 0) { $done -join "; " } else { "nothing to put back" })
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

# Writes a host manifest of the run's own: the host, the program, and the extension's origin,
# or for Firefox the id of the add-on.
function Write-HostManifest {
    param(
        [Parameter(Mandatory)][string]$Path,
        [Parameter(Mandatory)][string]$Program,
        [switch]$Firefox
    )
    $manifest = [ordered]@{
        name        = $script:HostName
        description = "Packetloom: the bridge of a test run"
        path        = $Program
        type        = "stdio"
    }
    if ($Firefox) {
        $manifest["allowed_extensions"] = @($script:ExtensionIdFirefox)
    } else {
        $manifest["allowed_origins"] = @($script:ExtensionOrigin)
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
        Rdp       = $null
        Tab       = $null
        Addon     = $null
    }
}

# --- Firefox, through its remote debugging protocol ------------------------------------------------
# Packets of JSON on a connection to the loopback interface, each after its length in bytes and
# a colon. Firefox speaks first (a greeting from `root`); a request names the actor it is for,
# and the answer is the next packet from that actor that is no event (an event has a `type`).

function Send-RdpPacket {
    param([Parameter(Mandatory)]$Stream, [Parameter(Mandatory)][hashtable]$Packet)
    $body = [Text.Encoding]::UTF8.GetBytes(($Packet | ConvertTo-Json -Compress -Depth 5))
    $head = [Text.Encoding]::ASCII.GetBytes("$($body.Length):")
    $Stream.Write($head, 0, $head.Length)
    $Stream.Write($body, 0, $body.Length)
    $Stream.Flush()
}

function Read-RdpPacket {
    param([Parameter(Mandatory)]$Stream)
    $digits = ""
    while ($true) {
        $byte = $Stream.ReadByte()
        if ($byte -lt 0) {
            throw "Firefox closed its debugging connection."
        }
        if ($byte -eq 58) {
            break
        }
        $digits += [char]$byte
        if ($digits.Length -gt 9 -or -not ($digits -match '^\d+$')) {
            throw "Firefox sent no length of a packet: '$digits'."
        }
    }
    $length = [int]$digits
    $body = New-Object byte[] $length
    $read = 0
    while ($read -lt $length) {
        $count = $Stream.Read($body, $read, $length - $read)
        if ($count -le 0) {
            throw "Firefox closed its debugging connection inside a packet."
        }
        $read += $count
    }
    return ([Text.Encoding]::UTF8.GetString($body) | ConvertFrom-Json)
}

function Invoke-Rdp {
    param(
        [Parameter(Mandatory)]$Stream,
        [Parameter(Mandatory)][string]$To,
        [Parameter(Mandatory)][string]$Type,
        [hashtable]$With = @{}
    )
    $packet = @{ to = $To; type = $Type }
    foreach ($name in $With.Keys) {
        $packet[$name] = $With[$name]
    }
    Send-RdpPacket -Stream $Stream -Packet $packet
    for ($passed = 0; $passed -lt 500; $passed++) {
        $answer = Read-RdpPacket -Stream $Stream
        if ("$($answer.from)" -ne $To -or $null -ne $answer.PSObject.Properties["type"]) {
            continue
        }
        if ($null -ne $answer.PSObject.Properties["error"]) {
            throw "Firefox refused '$Type' to ${To}: $($answer.error) $($answer.message)"
        }
        return $answer
    }
    throw "Firefox did not answer '$Type' to $To."
}

# A port of the loopback interface that is free now, for Firefox's debugging server.
function Get-FreeLoopbackPort {
    $listener = New-Object System.Net.Sockets.TcpListener([System.Net.IPAddress]::Loopback, 0)
    $listener.Start()
    try {
        return $listener.LocalEndpoint.Port
    } finally {
        $listener.Stop()
    }
}

# Starts Firefox on a profile of this run's own, made for it with the preferences the run needs:
# the debugging server on the loopback interface without a question, the folder for downloads
# without a question, and nothing asked of a server elsewhere about a download. Installs the
# add-on of this build as a temporary add-on of the profile, and finds the one tab.
function Start-TestFirefox {
    param([Parameter(Mandatory)][string]$Program, [Parameter(Mandatory)][string]$Folder)
    $profileFolder = Join-Path $Folder "firefox-profile"
    $downloads = Join-Path $Folder "firefox-downloads"
    $null = New-Item -ItemType Directory -Force -Path $profileFolder
    $null = New-Item -ItemType Directory -Force -Path $downloads
    $extension = Join-Path $packageFolder $script:PackageOf["firefox"]
    if (-not (Test-Path -LiteralPath (Join-Path $extension "manifest.json"))) {
        throw "The package of the extension for Mozilla Firefox has not been built ($extension). Run: pnpm build"
    }
    $preferences = [ordered]@{
        "devtools.debugger.remote-enabled"                      = $true
        "devtools.chrome.enabled"                               = $true
        "devtools.debugger.prompt-connection"                   = $false
        "browser.download.dir"                                  = $downloads
        "browser.download.folderList"                           = 2
        "browser.download.useDownloadDir"                       = $true
        "browser.download.always_ask_before_handling_new_types" = $false
        "browser.download.alwaysOpenPanel"                      = $false
        "browser.download.start_downloads_in_tmp_dir"           = $false
        "browser.safebrowsing.downloads.enabled"                = $false
        "browser.safebrowsing.downloads.remote.enabled"         = $false
        "browser.shell.checkDefaultBrowser"                     = $false
        "browser.startup.homepage_override.mstone"              = "ignore"
        "browser.aboutwelcome.enabled"                          = $false
        "browser.startup.upgradeDialog.enabled"                 = $false
        "startup.homepage_welcome_url"                          = "about:blank"
        "startup.homepage_welcome_url.additional"               = ""
        "datareporting.policy.firstRunURL"                      = ""
        "datareporting.policy.dataSubmissionEnabled"            = $false
        "toolkit.telemetry.reportingpolicy.firstRun"            = $false
        "dom.security.https_first"                              = $false
        "app.update.disabledForTesting"                         = $true
        # Started again on the same profile after a forced end (Phase 8, subphase 8B): no page
        # that offers to restore the session.
        "browser.sessionstore.resume_from_crash"                = $false
    }
    $lines = foreach ($name in $preferences.Keys) {
        $value = $preferences[$name]
        $written = if ($value -is [bool]) { "$value".ToLowerInvariant() } elseif ($value -is [int]) { "$value" } else { ConvertTo-Json "$value" }
        "user_pref(`"$name`", $written);"
    }
    [IO.File]::WriteAllText((Join-Path $profileFolder "user.js"), (($lines -join "`n") + "`n"), (New-Object System.Text.UTF8Encoding($false)))
    $port = Get-FreeLoopbackPort
    $arguments = @("-profile", "`"$profileFolder`"", "-no-remote", "--start-debugger-server", "$port", "about:blank")
    $null = Start-Process -FilePath $Program -ArgumentList ($arguments -join " ") -PassThru
    $client = Wait-Until -TimeoutMilliseconds 30000 -IntervalMilliseconds 250 -Condition {
        $trying = New-Object System.Net.Sockets.TcpClient
        try {
            $trying.Connect("127.0.0.1", $port)
            $trying
        } catch {
            $trying.Close()
            $null
        }
    }
    if ($null -eq $client) {
        throw "Mozilla Firefox did not open its debugging server on port $port."
    }
    $client.ReceiveTimeout = Get-Patient 15000
    $stream = $client.GetStream()
    $browser = [pscustomobject]@{
        Name      = "firefox"
        Label     = $script:Labels["firefox"]
        Profile   = $profileFolder
        Downloads = $downloads
        Debugging = "127.0.0.1:$port"
        Rdp       = [pscustomobject]@{ Client = $client; Stream = $stream }
        Tab       = $null
        Addon     = $null
    }
    $greeting = Read-RdpPacket -Stream $stream
    if ("$($greeting.from)" -ne "root") {
        throw "Mozilla Firefox did not greet as its debugging protocol does: $($greeting | ConvertTo-Json -Compress)"
    }
    $root = Invoke-Rdp -Stream $stream -To "root" -Type "getRoot"
    $installed = Invoke-Rdp -Stream $stream -To "$($root.addonsActor)" -Type "installTemporaryAddon" -With @{ addonPath = $extension; openDevTools = $false }
    $browser.Addon = "$($installed.addon.id)"
    $tabs = Invoke-Rdp -Stream $stream -To "root" -Type "listTabs"
    $tab = @($tabs.tabs) | Where-Object { $_.selected } | Select-Object -First 1
    if ($null -eq $tab) {
        $tab = @($tabs.tabs) | Select-Object -First 1
    }
    $browser.Tab = "$($tab.actor)"
    return $browser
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

# Opens an address in a new tab of a browser that was started for the run, and returns the id
# of the tab; Firefox's one tab is sent there instead. A Firefox older than the descriptor's
# `navigateTo` is sent there through the tab's target.
function Open-BrowserTab {
    param([Parameter(Mandatory)]$Browser, [Parameter(Mandatory)][string]$Address)
    if ($null -ne $Browser.Rdp) {
        $stream = $Browser.Rdp.Stream
        try {
            $null = Invoke-Rdp -Stream $stream -To $Browser.Tab -Type "navigateTo" -With @{ url = $Address; waitForLoad = $false }
        } catch {
            if ("$_" -notmatch 'unrecognizedPacketType|unknownMethod|not recognized') {
                throw
            }
            $target = Invoke-Rdp -Stream $stream -To $Browser.Tab -Type "getTarget"
            $null = Invoke-Rdp -Stream $stream -To "$($target.frame.actor)" -Type "navigateTo" -With @{ url = $Address }
        }
        return $Browser.Tab
    }
    $opened = Invoke-RestMethod -Method Put -Uri "$($Browser.Debugging)/json/new?$Address" -TimeoutSec 10
    return "$($opened.id)"
}

# Closes a tab that Open-BrowserTab opened in a browser built on Chromium.
function Close-BrowserTab {
    param([Parameter(Mandatory)]$Browser, [Parameter(Mandatory)][string]$Id)
    if ($null -eq $Browser.Rdp -and $Id) {
        $null = Invoke-RestMethod -Uri "$($Browser.Debugging)/json/close/$Id" -TimeoutSec 10 -ErrorAction SilentlyContinue
    }
}

# The processes of `Names` whose command line holds `Text`, with every process of those names
# that descends from one of them: Firefox does not name the profile to the processes of its
# pages. The browsers the user has open name another folder, and are none of them.
function Get-ProcessesNaming {
    param([Parameter(Mandatory)][string[]]$Names, [Parameter(Mandatory)][string]$Text)
    $all = @(Get-CimInstance Win32_Process -ErrorAction SilentlyContinue | Where-Object { $Names -contains $_.Name })
    $found = @{}
    foreach ($one in $all) {
        if ($one.CommandLine -and $one.CommandLine.Contains($Text)) {
            $found[[int]$one.ProcessId] = $one
        }
    }
    do {
        $more = $false
        foreach ($one in $all) {
            if (-not $found.ContainsKey([int]$one.ProcessId) -and $found.ContainsKey([int]$one.ParentProcessId)) {
                $found[[int]$one.ProcessId] = $one
                $more = $true
            }
        }
    } while ($more)
    return @($found.Values)
}

# The processes of a browser that was started for the run, by the profile it was given.
function Get-TestBrowserProcesses {
    param([Parameter(Mandatory)]$Browser)
    return @(Get-ProcessesNaming -Names @($script:ProcessOf[$Browser.Name]) -Text $Browser.Profile)
}

# Every process of a browser this run started, by the folder of the run in its command line.
function Stop-BrowsersOfTheRun {
    param([Parameter(Mandatory)][string]$Folder)
    $ours = @(Get-ProcessesNaming -Names @($script:ProcessOf.Values) -Text $Folder)
    foreach ($process in $ours) {
        Stop-Process -Id $process.ProcessId -Force -ErrorAction SilentlyContinue
    }
    return $ours.Count
}

function Stop-TestBrowser {
    param([Parameter(Mandatory)]$Browser)
    if ($null -ne $Browser.Rdp) {
        $Browser.Rdp.Client.Close()
    }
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
        # A browser built on Chromium writes `.crdownload` beside the file meanwhile, Firefox `.part`.
        $partial = @(Get-ChildItem -LiteralPath $Browser.Downloads -ErrorAction SilentlyContinue |
                Where-Object { $_.Name -like "*.crdownload" -or $_.Name -like "*.part" })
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

# M2 of the plan (docs/phase-7-plan.md, section 9): downloads begun in a browser, one after
# another, each timed from the browser's request for the file, by the server's clock, to the
# engine's first request, by the same clock, and to the engine's answer to the bridge, by the
# moment of the engine's log line, which is the system's clock too. The browser's event comes a
# little after its request, once the head of the answer is in, and the bridge hands the answer on
# a little after the engine: the two differences lengthen one time and shorten the other by a
# few milliseconds. Each download must be taken, within the extension's wait.
function Measure-Captures {
    param([Parameter(Mandatory)]$Browser, [Parameter(Mandatory)][int]$Count, [switch]$WithSession)
    $engineLog = Join-Path $folders "logs\engine.log"
    $rows = New-Object System.Collections.Generic.List[object]
    $styles = [Globalization.DateTimeStyles]::AdjustToUniversal -bor [Globalization.DateTimeStyles]::AssumeUniversal
    # M4 (Phase 8): the file behind the sign-in, the browser's session granted for the host, and
    # a second cookie of 4 KiB from the page, so that the Cookie header is of that size; the
    # engine's request then carries the cookie as the browser's does.
    $measure = if ($WithSession) { "m4" } else { "m2" }
    $case = if ($WithSession) { "login" } else { "plain" }
    $query = if ($WithSession) { "?pad=4096" } else { "" }
    for ($index = 1; $index -le $Count; $index++) {
        $name = "$measure-$index-$($Browser.Name).zip"
        $tab = Open-BrowserTab -Browser $Browser -Address "$base/browser/go/$case/$name$query"
        $row = Wait-Until -TimeoutMilliseconds 30000 -IntervalMilliseconds 100 -Condition {
            Get-EngineRows -Text $name | Where-Object { $_.file_name -eq $name -and $_.state -eq "completed" } | Select-Object -First 1
        }
        # Nothing of this download in the browser's folder, which holds what the cases before
        # left to the browser.
        $erased = Wait-Until -TimeoutMilliseconds 5000 -IntervalMilliseconds 100 -Condition {
            @(Get-ChildItem -LiteralPath $Browser.Downloads -File -ErrorAction SilentlyContinue |
                    Where-Object { $_.Name.StartsWith($name) }).Count -eq 0
        }
        Close-BrowserTab -Browser $Browser -Id $tab
        $log = (Send-ServerLine -Server $server -Line "log") | ConvertFrom-Json
        $requests = @($log.requests | Where-Object { $_.path -eq "/browser/$case/$name" } | Sort-Object { [long]$_.at_us })
        if ($WithSession) {
            # Both ask with the cookie: the browser first, the engine after it.
            $byBrowser = @($requests | Where-Object { $_.signed_in }) | Select-Object -First 1
            $byEngine = @($requests | Where-Object { $_.signed_in }) | Select-Object -Skip 1 -First 1
        } else {
            $byBrowser = @($requests | Where-Object { $_.signed_in }) | Select-Object -First 1
            $byEngine = @($requests | Where-Object { -not $_.signed_in }) | Select-Object -First 1
        }
        $answeredUs = $null
        $inEngine = $null
        if ($null -ne $row) {
            $said = @(Get-Content -LiteralPath $engineLog -Encoding UTF8 -ErrorAction SilentlyContinue |
                    Where-Object { $_ -match 'a download was captured from the browser' -and $_ -match "download=$($row.id)(\D|$)" }) | Select-Object -Last 1
            $moment = [DateTime]::MinValue
            if ($said -and [DateTime]::TryParse(("$said" -split '\s+', 2)[0], [Globalization.CultureInfo]::InvariantCulture, $styles, [ref]$moment)) {
                $answeredUs = [long](($moment.Ticks - 621355968000000000) / 10)
            }
            if ("$said" -match 'answered_after_ms=(\d+)') {
                $inEngine = [long]$Matches[1]
            }
        }
        $start = [long]$log.started_unix_us
        $toEngine = $null
        $toAnswer = $null
        if ($null -ne $byBrowser -and $null -ne $byEngine) {
            $toEngine = ([long]$byEngine.at_us - [long]$byBrowser.at_us) / 1000.0
        }
        if ($null -ne $byBrowser -and $null -ne $answeredUs) {
            $toAnswer = ($answeredUs - ($start + [long]$byBrowser.at_us)) / 1000.0
        }
        $rows.Add([pscustomobject]@{
                index                = $index
                taken                = ($null -ne $row -and [bool]$erased)
                to_engine_request_ms = $toEngine
                to_answer_ms         = $toAnswer
                in_engine_ms         = $inEngine
            })
    }
    $output = if ($WithSession) {
        if ($MeasureSessionOutput) { $MeasureSessionOutput } else { Join-Path (Get-RepositoryRoot) "target\tmp\m4-captures.csv" }
    } elseif ($MeasureOutput) { $MeasureOutput } else { Join-Path (Get-RepositoryRoot) "target\tmp\m2-captures.csv" }
    $null = New-Item -ItemType Directory -Force -Path (Split-Path -Parent $output)
    $culture = [Globalization.CultureInfo]::InvariantCulture
    $lines = @("index,taken,to_engine_request_ms,to_answer_ms,in_engine_ms") + @($rows | ForEach-Object {
            "{0},{1},{2},{3},{4}" -f $_.index, $_.taken, $(if ($null -ne $_.to_engine_request_ms) { $_.to_engine_request_ms.ToString("0.0", $culture) }), $(if ($null -ne $_.to_answer_ms) { $_.to_answer_ms.ToString("0.0", $culture) }), $_.in_engine_ms
        })
    [IO.File]::WriteAllText($output, (($lines -join "`n") + "`n"), (New-Object System.Text.UTF8Encoding($false)))
    $summary = foreach ($field in "to_engine_request_ms", "to_answer_ms", "in_engine_ms") {
        $values = @($rows | ForEach-Object { $_.$field } | Where-Object { $null -ne $_ } | Sort-Object)
        if ($values.Count -gt 0) {
            $half = [int][Math]::Floor($values.Count / 2)
            $middle = if ($values.Count % 2 -eq 1) { $values[$half] } else { ($values[$half - 1] + $values[$half]) / 2 }
            "{0}: median {1}, from {2} to {3}, of {4}" -f $field, ([double]$middle).ToString("0.0", $culture), ([double]$values[0]).ToString("0.0", $culture), ([double]$values[-1]).ToString("0.0", $culture), $values.Count
        } else {
            "${field}: none"
        }
    }
    $taken = @($rows | Where-Object { $_.taken }).Count
    $late = @($rows | Where-Object { $null -eq $_.to_answer_ms -or $_.to_answer_ms -ge 1500 }).Count
    $said = "$($Browser.Label), $Count downloads$(if ($WithSession) { ' behind the sign-in, with the session and a Cookie header of 4 KiB' }): taken $taken; answered at or after 1,500 ms, or not timed: $late; $($summary -join '; ')"
    [IO.File]::WriteAllText([IO.Path]::ChangeExtension($output, ".txt"), "$said`n", (New-Object System.Text.UTF8Encoding($false)))
    Add-Check $checks "$($measure.ToUpperInvariant()): every download begun in $($Browser.Label) for the measurement$(if ($WithSession) { ', behind the sign-in with the session' }) is taken, and the engine answered each within the extension's wait of 1,500 ms from the browser's request" (
        $taken -eq $Count -and $late -eq 0) "$said; written to $(Hide-UserFolder $output)"
}

# --- The browser's session (Phase 8, subphase 8B) ---------------------------------------------------
# The host of the test server is granted the browser's session, as a user grants it from the
# popup of the extension. A browser built on Chromium is sent the click through its debugging
# protocol, as a user's click, and shows its own prompt, which is answered through UI Automation,
# the way the program's own buttons are pressed. Firefox reads the grants of an add-on from a
# record in its profile when the add-on starts: the record is written and Firefox is started
# again on the same profile. Nothing else of the browsers is driven for it.

# One request of the debugging protocol of a browser built on Chromium, on the socket of a
# target, and its answer. The events the target sends meanwhile are passed over.
function Invoke-Cdp {
    param(
        [Parameter(Mandatory)][string]$SocketAddress,
        [Parameter(Mandatory)][string]$Method,
        [hashtable]$With = @{}
    )
    $socket = New-Object System.Net.WebSockets.ClientWebSocket
    $token = [Threading.CancellationToken]::None
    try {
        # The tasks of the socket say nothing when they are done: what they hand back is not output.
        $null = $socket.ConnectAsync([Uri]$SocketAddress, $token).GetAwaiter().GetResult()
        $request = @{ id = 1; method = $Method; params = $With } | ConvertTo-Json -Depth 8 -Compress
        $bytes = [Text.Encoding]::UTF8.GetBytes($request)
        $null = $socket.SendAsync([ArraySegment[byte]]::new($bytes), [Net.WebSockets.WebSocketMessageType]::Text, $true, $token).GetAwaiter().GetResult()
        $buffer = New-Object byte[] 65536
        for ($message = 0; $message -lt 200; $message++) {
            $text = ""
            do {
                $result = $socket.ReceiveAsync([ArraySegment[byte]]::new($buffer), $token).GetAwaiter().GetResult()
                $text += [Text.Encoding]::UTF8.GetString($buffer, 0, $result.Count)
            } while (-not $result.EndOfMessage)
            $parsed = $text | ConvertFrom-Json
            if ($null -ne $parsed.PSObject.Properties["id"] -and $parsed.id -eq 1) {
                if ($null -ne $parsed.PSObject.Properties["error"]) {
                    throw "$Method was refused by the browser: $($parsed.error | ConvertTo-Json -Compress)"
                }
                return $parsed.result
            }
        }
        throw "$Method was not answered by the browser"
    } finally {
        $socket.Dispose()
    }
}

# A JavaScript expression evaluated in a target, and what it came to, as text.
function Invoke-CdpExpression {
    param([Parameter(Mandatory)][string]$SocketAddress, [Parameter(Mandatory)][string]$Expression)
    $answer = Invoke-Cdp -SocketAddress $SocketAddress -Method "Runtime.evaluate" -With @{ expression = $Expression; awaitPromise = $true; returnByValue = $true }
    if ($null -ne $answer.PSObject.Properties["exceptionDetails"]) {
        throw "the expression failed in the browser: $($answer.exceptionDetails | ConvertTo-Json -Compress -Depth 4)"
    }
    return "$($answer.result.value)"
}

# The button named `Name` in a window of the processes of a browser of the run, or $null.
function Find-BrowserButton {
    param([Parameter(Mandatory)]$Browser, [Parameter(Mandatory)][string]$Name)
    $automation = [System.Windows.Automation.AutomationElement]
    $isButton = New-Object System.Windows.Automation.AndCondition(
        (New-Object System.Windows.Automation.PropertyCondition($automation::ControlTypeProperty, [System.Windows.Automation.ControlType]::Button)),
        (New-Object System.Windows.Automation.PropertyCondition($automation::NameProperty, $Name)))
    foreach ($process in @(Get-TestBrowserProcesses -Browser $Browser)) {
        $ofProcess = New-Object System.Windows.Automation.PropertyCondition($automation::ProcessIdProperty, [int]$process.ProcessId)
        $windows = $null
        try {
            $windows = $automation::RootElement.FindAll([System.Windows.Automation.TreeScope]::Children, $ofProcess)
        } catch {
            continue
        }
        foreach ($window in $windows) {
            try {
                $found = $window.FindFirst([System.Windows.Automation.TreeScope]::Descendants, $isButton)
            } catch {
                $found = $null
            }
            if ($null -ne $found) {
                return $found
            }
        }
    }
    return $null
}

# The names of the buttons in the windows of a browser of the run, for a check that failed.
function Get-BrowserButtonNames {
    param([Parameter(Mandatory)]$Browser)
    $automation = [System.Windows.Automation.AutomationElement]
    $isButton = New-Object System.Windows.Automation.PropertyCondition($automation::ControlTypeProperty, [System.Windows.Automation.ControlType]::Button)
    $names = New-Object System.Collections.Generic.List[string]
    foreach ($process in @(Get-TestBrowserProcesses -Browser $Browser)) {
        $ofProcess = New-Object System.Windows.Automation.PropertyCondition($automation::ProcessIdProperty, [int]$process.ProcessId)
        try {
            foreach ($window in $automation::RootElement.FindAll([System.Windows.Automation.TreeScope]::Children, $ofProcess)) {
                foreach ($button in $window.FindAll([System.Windows.Automation.TreeScope]::Descendants, $isButton)) {
                    $name = "$($button.Current.Name)"
                    if ($name -and -not $names.Contains($name)) {
                        $names.Add($name)
                    }
                }
            }
        } catch {
            continue
        }
    }
    return ($names -join " | ")
}

# Grants the session on the host of the server in a browser built on Chromium, from the popup
# of the extension: the popup is opened as a tab, its button for the host of the last download
# captured without the session is clicked as a user clicks, and the browser's prompt is
# answered with its own button. Says what the extension holds afterwards, as the browser's
# record of its permissions, or throws.
function Grant-SessionInChromium {
    param([Parameter(Mandatory)]$Browser, [Parameter(Mandatory)][string]$HostName)
    $popup = Invoke-RestMethod -Method Put -Uri "$($Browser.Debugging)/json/new?$($script:ExtensionOrigin)popup.html" -TimeoutSec 10
    $socket = "$($popup.webSocketDebuggerUrl)"
    try {
        $null = Invoke-RestMethod -Uri "$($Browser.Debugging)/json/activate/$($popup.id)" -TimeoutSec 10 -ErrorAction SilentlyContinue
        # The popup names the host once it has asked the application and read what it kept.
        $button = "allow-without"
        $shown = Wait-Until -TimeoutMilliseconds 15000 -IntervalMilliseconds 250 -Condition {
            $text = Invoke-CdpExpression -SocketAddress $socket -Expression "(function () { var b = document.getElementById('$button'); return b && !b.hidden ? b.textContent : ''; })()"
            if ($text -eq "Use my session on $HostName") { $text }
        }
        if (-not $shown) {
            $texts = Invoke-CdpExpression -SocketAddress $socket -Expression "Array.prototype.map.call(document.querySelectorAll('p, button'), function (e) { return e.hidden ? '' : e.textContent; }).filter(Boolean).join(' | ')"
            throw "the popup does not offer the session on ${HostName}: $texts"
        }
        $place = Invoke-CdpExpression -SocketAddress $socket -Expression "(function () { var r = document.getElementById('$button').getBoundingClientRect(); return JSON.stringify({ x: r.left + r.width / 2, y: r.top + r.height / 2 }); })()" | ConvertFrom-Json
        $x = [Math]::Round([double]$place.x)
        $y = [Math]::Round([double]$place.y)
        $null = Invoke-Cdp -SocketAddress $socket -Method "Input.dispatchMouseEvent" -With @{ type = "mousePressed"; x = $x; y = $y; button = "left"; clickCount = 1 }
        $null = Invoke-Cdp -SocketAddress $socket -Method "Input.dispatchMouseEvent" -With @{ type = "mouseReleased"; x = $x; y = $y; button = "left"; clickCount = 1 }
        # The browser's own prompt: its button that allows, pressed as a screen reader presses one.
        # The prompt is found again and pressed again while the permission is not held: a button
        # found while the prompt is still being shown may refuse the press, or go stale.
        $plain = "http" + "://$HostName/*"
        $isHeld = {
            $answer = Invoke-CdpExpression -SocketAddress $socket -Expression "chrome.permissions.contains({ permissions: ['cookies'], origins: ['$plain'] }).then(function (r) { return String(r); })"
            $answer -eq "true"
        }
        $allow = Wait-Until -TimeoutMilliseconds 15000 -IntervalMilliseconds 250 -Condition {
            Find-BrowserButton -Browser $Browser -Name "Allow"
        }
        if ($null -eq $allow) {
            throw "the browser showed no prompt with a button named Allow; its buttons: $(Get-BrowserButtonNames -Browser $Browser)"
        }
        $pressed = 0
        $refused = ""
        $deadline = [DateTime]::UtcNow.AddMilliseconds((Get-Patient 15000))
        $held = & $isHeld
        while (-not $held -and [DateTime]::UtcNow -lt $deadline) {
            if ($null -ne $allow) {
                try {
                    $allow.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
                    $pressed += 1
                } catch {
                    $refused = "$_"
                }
            }
            Start-Sleep -Milliseconds 500
            $held = & $isHeld
            if (-not $held) {
                $allow = Find-BrowserButton -Browser $Browser -Name "Allow"
            }
        }
        if (-not $held) {
            throw "the permission was not granted within the wait; the button was pressed $pressed time(s)$(if ($refused) { "; the last press was refused: $refused" })"
        }
        return Invoke-CdpExpression -SocketAddress $socket -Expression "chrome.permissions.getAll().then(function (p) { return JSON.stringify(p); })"
    } finally {
        Close-BrowserTab -Browser $Browser -Id "$($popup.id)"
    }
}

# Writes the record of grants Firefox reads for an add-on when it starts into a profile: the
# permission to read cookies, on these origins.
function Write-FirefoxGrants {
    param([Parameter(Mandatory)][string]$ProfileFolder, [Parameter(Mandatory)][string[]]$Origins)
    $record = @{ $script:ExtensionIdFirefox = @{ permissions = @("cookies"); origins = $Origins } } | ConvertTo-Json -Depth 4 -Compress
    [IO.File]::WriteAllText((Join-Path $ProfileFolder "extension-preferences.json"), $record, (New-Object System.Text.UTF8Encoding($false)))
}

# The files below a folder that hold a text, read as bytes: for the scan of what a run leaves.
# Files that cannot be read are counted apart. The text is ASCII, so the bytes are read as
# Latin-1, in which every byte is one character, and searched as text.
function Find-TextInFiles {
    param([Parameter(Mandatory)][string[]]$Folders, [Parameter(Mandatory)][string]$Text, [string[]]$Skip = @())
    $latin1 = [Text.Encoding]::GetEncoding(28591)
    $looked = 0
    $bytes = [long]0
    $notRead = New-Object System.Collections.Generic.List[string]
    $found = New-Object System.Collections.Generic.List[string]
    foreach ($folder in $Folders) {
        if (-not (Test-Path -LiteralPath $folder)) {
            continue
        }
        foreach ($file in @(Get-ChildItem -LiteralPath $folder -Recurse -File -Force -ErrorAction SilentlyContinue)) {
            $skipped = $false
            foreach ($pattern in $Skip) {
                if ($file.FullName -like $pattern) { $skipped = $true }
            }
            if ($skipped) { continue }
            $looked += 1
            try {
                $content = [IO.File]::ReadAllBytes($file.FullName)
            } catch {
                $notRead.Add($file.FullName)
                continue
            }
            $bytes += $content.Length
            if ($latin1.GetString($content).IndexOf($Text, [StringComparison]::Ordinal) -ge 0) {
                $found.Add($file.FullName)
            }
        }
    }
    return [pscustomobject]@{ Looked = $looked; Bytes = $bytes; NotRead = $notRead.ToArray(); Found = $found.ToArray() }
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
        # Brave reads Google Chrome's key on Windows: the page says the two together, Chrome's
        # group as registered even where Chrome itself is not installed, with its button to remove.
        $partner = $null
        if ($browser -eq "brave" -or $browser -eq "chrome") {
            $partner = if ($browser -eq "brave") { "chrome" } else { "brave" }
            $partnerLabel = $script:Labels[$partner]
            $partnerHere = $here -contains $partner
            $partnerSays = if ($partnerHere) { '^Registered: ' } else { '^Registered, though this browser is not found on this computer\.$' }
            $alongside = Wait-GroupText -Window $window -Group $partnerLabel -Pattern $partnerSays
            Add-Check $checks "$label and $partnerLabel are registered together, since Brave reads Google Chrome's key$(if (-not $partnerHere) { "; $partnerLabel is not installed here and its group says the registration all the same" })" (
                $null -ne $alongside) "${partnerLabel}: $alongside"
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
        if ($null -ne $partner) {
            # Removed together as well: Chrome's group, where Chrome is not installed, says so.
            $partnerPattern = if ($here -contains $partner) { '^Not registered: ' } else { '^Not found on this computer\.$' }
            $gone = Wait-GroupText -Window $window -Group $partnerLabel -Pattern $partnerPattern
            Add-Check $checks "$label and $partnerLabel are removed together, and the page says it of both" (
                $null -ne $gone) "${partnerLabel}: $gone"
        }
        $after = Get-HiveState
        Add-Check $checks "$label's registration is removed from the page: the key and the manifest are gone, and the hosts of other programs beside it are as they were" (
            $null -ne $removed -and $null -eq $after[$vendor].Own -and -not (Test-Path -LiteralPath $manifestPath) -and
            $after[$vendor].Others -eq $before[$vendor].Others) "before: $(Format-HiveState $before); after: $(Format-HiveState $after)"
        # The key of the hosts stays when a registration is removed (D129: it may have been the
        # user's); where the run's registration made it, the run takes it back now, empty, and
        # a key of our host the user had before the run is put back.
        $putBack = Restore-VendorKeysNow -Vendor $vendor -Before $hiveBefore
        Add-Check $checks "the keys of $vendor are as they were before the run, once the run is done with $label's registration" (
            Test-VendorAsBefore -Vendor $vendor -Before $hiveBefore) "put back: $putBack"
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
    # One manifest for the browsers built on Chromium, which name the extension's origin, and one
    # for Firefox, which names the add-on's id.
    $runManifest = Join-Path $bridgeFolder "$script:HostName.json"
    $runManifestFirefox = Join-Path $bridgeFolder "$script:HostName.firefox.json"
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
    Write-HostManifest -Path $runManifestFirefox -Program $started -Firefox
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
    $silentManifestFirefox = Join-Path $bridgeFolder "silent.firefox.json"
    Write-HostManifest -Path $silentManifestFirefox -Program $silent -Firefox

    # --- The browsers -----------------------------------------------------------------------------
    foreach ($one in $driven) {
        $label = $script:Labels[$one.Name]
        $mark = $one.Name
        $isFirefox = $one.Name -eq "firefox"
        $ourManifest = if ($isFirefox) { $runManifestFirefox } else { $runManifest }
        $silentOne = if ($isFirefox) { $silentManifestFirefox } else { $silentManifest }
        Set-HostKey -Browser $one.Name -Manifest $ourManifest
        # A browser that cannot be started or given the extension fails its check, and the run
        # goes on with the next.
        $browser = $null
        $loaded = $null
        $why = ""
        try {
            if ($isFirefox) {
                $browser = Start-TestFirefox -Program $one.Program -Folder $folders
                $running.Add($browser)
                # The id Firefox gave the add-on it installed: the one in the manifest of its package.
                if ($browser.Addon -eq $script:ExtensionIdFirefox) {
                    $loaded = "$($browser.Addon), installed as a temporary add-on; the tab $($browser.Tab)"
                }
            } else {
                $browser = Start-TestBrowser -Browser $one.Name -Program $one.Program -Folder $folders
                $running.Add($browser)
                $worker = Wait-Until -TimeoutMilliseconds 30000 -IntervalMilliseconds 250 -Condition {
                    Get-BrowserTargets -Browser $browser |
                        Where-Object { $_.Kind -eq "service_worker" -and $_.Address.StartsWith($script:ExtensionOrigin) } |
                        Select-Object -First 1
                }
                if ($null -ne $worker) {
                    $loaded = $worker.Address
                }
            }
        } catch {
            $why = "$_"
        }
        Add-Check $checks "$label starts on a profile of this run's own and loads the unpacked extension of this build, with the id the bridge accepts" (
            $null -ne $loaded) "$(if ($null -ne $loaded) { $loaded } elseif ($null -ne $browser) { "the extension: $($browser.Addon) $why" } else { $why })"
        if ($null -eq $loaded) {
            if ($null -ne $browser) {
                Stop-TestBrowser -Browser $browser
            }
            $null = Restore-VendorKeysNow -Vendor $script:Vendors[$one.Name] -Before $hiveBefore
            continue
        }

        # Taken: the engine is given the file as the browser was. Firefox begins its own download
        # before the extension is asked: its file comes to it slowly, so that it is under way
        # still when the engine has answered (`dribble`).
        $takenCase = if ($isFirefox) { "dribble" } else { "plain" }
        $name = "taken-$mark.zip"
        $null = Open-BrowserTab -Browser $browser -Address "$base/browser/go/$takenCase/$name"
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
        $asked = Get-PathRequests -Server $server -Path "/browser/$takenCase/$name"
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
            $null = Open-BrowserTab -Browser $browser -Address "$base/browser/go/$case/$name"
            $kept = Wait-BrowserDownload -Browser $browser -Name $name -Size $fileSize
            $clean = Wait-Until -TimeoutMilliseconds 10000 -IntervalMilliseconds 250 -Condition {
                @(Get-EngineRows -Text $name).Count -eq 0 -and @(Get-RunFilesNamed -Name $name).Count -eq 0
            }
            $asked = Get-PathRequests -Server $server -Path "/browser/$case/$name"
            # What the window shows, read from a page that can be read: a page UI Automation
            # shows nothing of would show nothing of this download either.
            $texts = @(Get-PageTexts -Window $window)
            $shown = @($texts | Where-Object { $_ -match [regex]::Escape($name) })
            Add-Check $checks "${label}: a download $($cases[$case]) stays with the browser, which completes it; the engine asked once, and nothing of it is on record, in the window or on the disk" (
                $kept -and $clean -and $asked.Engine -eq 1 -and $texts.Count -gt 0 -and $shown.Count -eq 0) "kept by the browser: $([bool]$kept); asked by the browser $($asked.Browser), by the engine $($asked.Engine); on record: $(@(Get-EngineRows -Text $name).Count); files of the engine: $(@(Get-RunFilesNamed -Name $name).Count); in the window: $($shown.Count) of the $($texts.Count) texts it shows"
        }

        # The bridge that answers nothing comes before capture is switched off: the extension
        # keeps what the application said of itself for a minute (D126), and a reading of it made
        # while capture was off leaves the next download to the browser without a word to the
        # bridge, which in Firefox, whose cases follow each other quickly, the run once saw.
        # A bridge that answers nothing: the browser keeps the download after the extension's wait.
        # Firefox begins the download before its extension is asked and finishes a file of this
        # size at once, so the silent host is waited for after the file: the extension starts it
        # a moment after the download begins, and the eighty-first run read the count too early.
        Set-HostKey -Browser $one.Name -Manifest $silentOne
        $name = "silent-$mark.zip"
        $asking = [Diagnostics.Stopwatch]::StartNew()
        $null = Open-BrowserTab -Browser $browser -Address "$base/browser/go/plain/$name"
        $kept = Wait-BrowserDownload -Browser $browser -Name $name -Size $fileSize
        $took = $asking.ElapsedMilliseconds
        $startedSilent = Wait-Until -TimeoutMilliseconds 10000 -IntervalMilliseconds 100 -Condition {
            $count = @(Get-Content -LiteralPath $silentCalls -ErrorAction SilentlyContinue).Count
            if ($count -ge 1) { $count }
        }
        $hostAfter = $asking.ElapsedMilliseconds
        if ($null -eq $startedSilent) {
            $startedSilent = 0
        }
        $asked = Get-PathRequests -Server $server -Path "/browser/plain/$name"
        Add-Check $checks "${label}: a bridge that answers nothing, which the browser started, leaves the download with the browser after the extension's wait, and the engine asks nothing" (
            $kept -and $startedSilent -ge 1 -and $asked.Engine -eq 0 -and @(Get-EngineRows -Text $name).Count -eq 0) "kept: $([bool]$kept) after $took ms from the opening of the page (which sends the browser on after one second); the silent host was started $startedSilent time(s) in all, seen started after $hostAfter ms; asked by the engine $($asked.Engine)"
        Remove-Item -LiteralPath $silentCalls -ErrorAction SilentlyContinue
        Set-HostKey -Browser $one.Name -Manifest $ourManifest

        # Capture switched off on the page: the engine refuses, and asks nothing.
        Open-Settings -Window $window
        Open-SettingsPage -Window $window -Name "Browsers"
        Clear-PageBox -Window $window -Name "Take over downloads that a browser begins"
        Close-Settings -Window $window
        $name = "off-$mark.zip"
        $null = Open-BrowserTab -Browser $browser -Address "$base/browser/go/plain/$name"
        $kept = Wait-BrowserDownload -Browser $browser -Name $name -Size $fileSize
        $asked = Get-PathRequests -Server $server -Path "/browser/plain/$name"
        Add-Check $checks "${label}: with capture switched off on the page, a download stays with the browser and the engine asks nothing" (
            $kept -and $asked.Engine -eq 0 -and @(Get-EngineRows -Text $name).Count -eq 0) "kept: $([bool]$kept); asked by the browser $($asked.Browser), by the engine $($asked.Engine)"
        Open-Settings -Window $window
        Open-SettingsPage -Window $window -Name "Browsers"
        Set-PageBoxTicked -Window $window -Name "Take over downloads that a browser begins"
        Close-Settings -Window $window

        # M2 last of the browser's part: its tabs keep the browser in front of the window for
        # minutes, after which the run once found nothing of the page through UI Automation.
        if ($Measure -gt 0 -and $one.Name -eq "edge") {
            Measure-Captures -Browser $browser -Count $Measure
        }

        # --- The browser's session (Phase 8, subphase 8B) ---------------------------------------
        # The host of the server is granted: from the popup in a browser built on Chromium, by the
        # record of grants in Firefox, which is started again to read it. Until here every capture
        # went without the session, M2's among them, and the popup names the host of the last of
        # them. Nothing of the window is read from here to the end of the browser's part.
        $hostOfTheServer = "127.0.0.1"
        $patterns = @(("http" + "://$hostOfTheServer/*"), ("https" + "://$hostOfTheServer/*"))
        $granted = $null
        $why = ""
        try {
            if ($isFirefox) {
                Stop-TestBrowser -Browser $browser
                $null = $running.Remove($browser)
                Write-FirefoxGrants -ProfileFolder $browser.Profile -Origins $patterns
                $browser = Start-TestFirefox -Program $one.Program -Folder $folders
                $running.Add($browser)
                if ($browser.Addon -eq $script:ExtensionIdFirefox) {
                    $granted = "the record of grants written to the profile, and the add-on installed again on it"
                }
            } else {
                $granted = Grant-SessionInChromium -Browser $browser -HostName $hostOfTheServer
            }
        } catch {
            $why = "$_"
        }
        Add-Check $checks "${label}: the host of the server is granted the browser's session$(if ($isFirefox) { ', by the record of grants the profile holds' } else { ' from the popup of the extension, through the browser''s own prompt' })" (
            $null -ne $granted) "$(if ($null -ne $granted) { $granted } else { $why })"

        if ($null -ne $granted) {
            # Taken with the session: the server gives the engine the file behind the login, since
            # the engine asks with the cookie of the browser's sign-in, as the browser did. Firefox
            # begins its own download before the extension is asked, so its file comes to it
            # slowly, as the taken case's does, and is still under way when the engine has answered.
            $signedCase = if ($isFirefox) { "login-dribble" } else { "login" }
            $name = "signed-in-$mark.zip"
            $null = Open-BrowserTab -Browser $browser -Address "$base/browser/go/$signedCase/$name"
            $row = Wait-Until -TimeoutMilliseconds 30000 -IntervalMilliseconds 250 -Condition {
                Get-EngineRows -Text $name | Where-Object { $_.file_name -eq $name -and $_.state -eq "completed" } | Select-Object -First 1
            }
            $file = Join-Path $destination $name
            $digest = ""
            if (Test-Path -LiteralPath $file) {
                $digest = (Get-FileHash -Algorithm SHA256 -LiteralPath $file).Hash.ToLowerInvariant()
            }
            # Nothing of this download in the browser's folder, which holds what the cases before
            # left to the browser.
            $erased = Wait-Until -TimeoutMilliseconds 5000 -IntervalMilliseconds 250 -Condition {
                @(Get-ChildItem -LiteralPath $browser.Downloads -File -ErrorAction SilentlyContinue |
                        Where-Object { $_.Name.StartsWith($name) }).Count -eq 0
            }
            $asked = Get-PathRequests -Server $server -Path "/browser/$signedCase/$name"
            $from = if ($null -ne $row) { "$($row.origin.browser)" } else { "" }
            Add-Check $checks "${label}: a download behind the login is taken with the browser's session: the engine asks with the cookie of the sign-in and completes the file with the server's digest, and the browser's own download is cancelled and erased" (
                $null -ne $row -and $digest -eq "$($server.Info.sha256)" -and $from -eq $mark -and $erased -and
                $asked.Browser -ge 2 -and $asked.Engine -eq 0) "state $(if ($null -ne $row) { $row.state } else { 'not on record' }), from $from; digest $digest; erased from the browser's folder: $([bool]$erased); asked with the cookie $($asked.Browser) time(s), without it $($asked.Engine)"

            # Refused with the session: a server that wants more of the browser than its session,
            # the headers of its navigation, refuses the engine with the cookie as without it; the
            # download stays with the browser, which completes it, with nothing on record or on
            # the disk.
            $name = "fingerprint-$mark.zip"
            $null = Open-BrowserTab -Browser $browser -Address "$base/browser/go/fingerprint/$name"
            $kept = Wait-BrowserDownload -Browser $browser -Name $name -Size $fileSize
            $clean = Wait-Until -TimeoutMilliseconds 10000 -IntervalMilliseconds 250 -Condition {
                @(Get-EngineRows -Text $name).Count -eq 0 -and @(Get-RunFilesNamed -Name $name).Count -eq 0
            }
            $asked = Get-PathRequests -Server $server -Path "/browser/fingerprint/$name"
            # The engine asks twice on a 403, the second time with the referrer, as it does for
            # any download; both with the session, and both refused.
            Add-Check $checks "${label}: a download whose server wants more of the browser than its session, the headers of its navigation, stays with the browser, which completes it; the engine asked with the session and was refused, and nothing of it is on record or on the disk" (
                $kept -and $clean -and $asked.Browser -ge 2 -and $asked.Browser -le 3 -and $asked.Engine -eq 0) "kept by the browser: $([bool]$kept); asked with the cookie $($asked.Browser) time(s) (the browser once, the engine the rest), without it $($asked.Engine); on record: $(@(Get-EngineRows -Text $name).Count); files of the engine: $(@(Get-RunFilesNamed -Name $name).Count)"

            # M4 of Phase 8, in Edge, with the host granted: the downloads behind the sign-in,
            # each with the session and a Cookie header of 4 KiB.
            if ($MeasureSession -gt 0 -and $one.Name -eq "edge") {
                Measure-Captures -Browser $browser -Count $MeasureSession -WithSession
            }

            # --- Find media on this page (Phase 8, subphase 8G) ------------------------------------
            # In a browser built on Chromium: a page of the server with media elements is opened,
            # and the popup of the extension, opened as a tab and loaded again while the page's tab
            # is the active one, offers "Find media on this page"; clicked, the extension's script
            # reads the page (the grant of the session on the host of the server lets the script
            # into the page, as a click on the extension's button does for the user), and the
            # engine's event brings the window to the front, from being minimised, with the Media
            # dialog: the page in its field, to be looked up, and the two addresses of the media
            # listed, each once, the `data:` address not among them; nothing is added. Firefox's
            # add-on runs the same code and is held by the tests of the extension.
            if (-not $isFirefox) {
                $holderBefore = Get-HolderOfTheKeys
                Set-WindowMinimized -Window $window
                $mediaPage = "$base/browser/media/$mark"
                $mediaAddresses = @("$base/browser/plain/film-$mark.mp4", "$base/browser/plain/sound-$mark.mp3")
                $popup = $null
                $pageTab = ""
                $offeredNote = ""
                $why = ""
                try {
                    $popup = Invoke-RestMethod -Method Put -Uri "$($browser.Debugging)/json/new?$($script:ExtensionOrigin)popup.html" -TimeoutSec 10
                    $socket = "$($popup.webSocketDebuggerUrl)"
                    $pageTab = Open-BrowserTab -Browser $browser -Address $mediaPage
                    $null = Invoke-RestMethod -Uri "$($browser.Debugging)/json/activate/$pageTab" -TimeoutSec 10 -ErrorAction SilentlyContinue
                    # The popup read the tabs when it was opened, with its own tab the active one:
                    # loaded again now, it reads the page's tab, and offers the action for it.
                    $null = Invoke-CdpExpression -SocketAddress $socket -Expression "location.reload(); 'reloading'"
                    Start-Sleep -Milliseconds 500
                    $offered = Wait-Until -TimeoutMilliseconds 15000 -IntervalMilliseconds 250 -Condition {
                        try {
                            $text = Invoke-CdpExpression -SocketAddress $socket -Expression "(function () { var b = document.getElementById('find-media'); return b && !b.hidden && !b.disabled ? b.textContent : ''; })()"
                            if ($text -eq "Find media on this page") { $text }
                        } catch {
                            $null
                        }
                    }
                    if (-not $offered) {
                        $texts = Invoke-CdpExpression -SocketAddress $socket -Expression "Array.prototype.map.call(document.querySelectorAll('p, button'), function (e) { return e.hidden ? '' : e.textContent; }).filter(Boolean).join(' | ')"
                        throw "the popup does not offer to find media on the page: $texts"
                    }
                    $null = Invoke-CdpExpression -SocketAddress $socket -Expression "document.getElementById('find-media').click(); 'clicked'"
                    $offeredNote = Wait-Until -TimeoutMilliseconds 15000 -IntervalMilliseconds 250 -Condition {
                        try {
                            $text = Invoke-CdpExpression -SocketAddress $socket -Expression "(function () { var p = document.getElementById('last'); return p && !p.hidden ? p.textContent : ''; })()"
                            if ($text -match '^The page was') { $text }
                        } catch {
                            $null
                        }
                    }
                } catch {
                    $why = "$_"
                } finally {
                    if ($null -ne $popup) {
                        Close-BrowserTab -Browser $browser -Id "$($popup.id)"
                    }
                }
                $front = Wait-Until -TimeoutMilliseconds 10000 -IntervalMilliseconds 200 -Condition {
                    "$(Get-WindowVisualState -Window $window)" -ne "Minimized"
                }
                $field = Wait-PageElement -Window $window -Name "Address of the page" -Kind "Edit"
                $held = "$(Get-PageFieldText -Window $window -Name "Address of the page")"
                $saidBy = Wait-PageText -Window $window -Pattern ("^" + [regex]::Escape($label) + ' offered this page\.$') -TimeoutMilliseconds 5000
                $listed = @()
                foreach ($address in $mediaAddresses) {
                    $pattern = "^" + [regex]::Escape($address) + "$"
                    if ($null -ne (Wait-PageText -Window $window -Pattern $pattern -TimeoutMilliseconds 2000)) {
                        $listed += $address
                    }
                }
                $dataShown = Wait-PageText -Window $window -Pattern 'data:video' -TimeoutMilliseconds 500
                Add-Check $checks "${label}: Find media on this page, from the popup of the extension, brings the window to the front with the Media dialog: the page in its field, and the two addresses of its media listed, each once, with the data: address not among them; the popup says the page was offered with 2 addresses" (
                    -not $why -and $front -and $null -ne $field -and $held -eq $mediaPage -and $null -ne $saidBy -and $listed.Count -eq 2 -and $null -eq $dataShown -and
                    $offeredNote -eq "The page was offered to Packetloom with 2 addresses of media.") "$(if ($why) { "failed: $why; " })window: $(Get-WindowVisualState -Window $window); field: $held; said: $saidBy; listed: $($listed -join ' | '); data shown: $($null -ne $dataShown); popup: $offeredNote"
                if ($null -ne $field) {
                    Invoke-PageButton -Window $window -Name "Cancel"
                }
                $closed = Wait-Until -TimeoutMilliseconds 5000 -IntervalMilliseconds 100 -Condition {
                    $null -eq (Find-PageElement -Window $window -Name "Address of the page" -Kind "Edit")
                }
                Add-Check $checks "${label}: nothing of the media is added, and the Media dialog closes" (
                    $closed -and @(Get-EngineRows -Text "film-$mark").Count -eq 0 -and @(Get-EngineRows -Text "sound-$mark").Count -eq 0) "closed: $([bool]$closed); on record: $(@(Get-EngineRows -Text "film-$mark").Count + @(Get-EngineRows -Text "sound-$mark").Count)"
                if ($pageTab) {
                    Close-BrowserTab -Browser $browser -Id $pageTab
                }
                if ($null -ne $holderBefore) {
                    $null = Set-HolderOfTheKeys -Holder $holderBefore
                }
            }
        }

        Stop-TestBrowser -Browser $browser
        $left = @(Get-TestBrowserProcesses -Browser $browser).Count
        Add-Check $checks "${label} is ended, it alone: no process of its profile is left" ($left -eq 0) "left: $left"
        # The key the run wrote for the browser goes with it, and the key of the hosts where the
        # run made it: the hive is as it was for the vendor, with nothing left for the end.
        $vendorOfOne = $script:Vendors[$one.Name]
        $putBack = Restore-VendorKeysNow -Vendor $vendorOfOne -Before $hiveBefore
        Add-Check $checks "${label}: the key the run wrote for it is taken back with the browser, and the keys of $vendorOfOne are as they were before the run" (
            Test-VendorAsBefore -Vendor $vendorOfOne -Before $hiveBefore) "put back: $putBack"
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

    # --- Nothing of the cookie is left anywhere (Phase 8, subphase 8B) ----------------------------
    # The value of the cookie of the sign-in, which exists nowhere but in the test server, is in
    # no file of the run: not in the engine's folders (its database read as bytes, its log, its
    # snapshots), not in the WebView's files, not in what the extension keeps in the profiles of
    # the browsers. The browsers' own jars hold it, as a jar does, and are not looked through.
    # Looked through once the program has quit, so that the database is whole in its file and
    # the WebView's files are closed.
    $cookieValue = "signed-in-canary-c4f9e2a7"
    $profilesOfTheRun = @(Get-ChildItem -LiteralPath $folders -Directory -ErrorAction SilentlyContinue | Where-Object { $_.Name -like "*-profile" } | ForEach-Object { $_.FullName })
    $jars = @("*\Cookies", "*\Cookies-journal", "*\Network\Cookies*", "*\cookies.sqlite*", "*\sessionstore-backups\*", "*\sessionCheckpoints.json", "*\Safe Browsing*", "*\Cache\*", "*\Code Cache\*", "*\cache2\*", "*\startupCache\*")
    $scan = Find-TextInFiles -Folders (@($folders) + $profilesOfTheRun) -Text $cookieValue -Skip $jars
    # The control: the name of a download every driven browser handed over is on record, in
    # the data folder, where the scan looks.
    $control = Find-TextInFiles -Folders @((Join-Path $folders "data")) -Text "/browser/plain/taken-"
    Add-Check $checks "the cookie of the sign-in is in no file the run left: not in the engine's folders, not in the WebView's files, not in what the extension keeps in the browsers' profiles; what the scan looks through holds the address of a download that was taken" (
        $scan.Found.Count -eq 0 -and $scan.Looked -gt 0 -and ($driven.Count -eq 0 -or $control.Found.Count -gt 0)) "$($scan.Looked) files, $($scan.Bytes) bytes looked through; found: $($scan.Found.Count)$(if ($scan.Found.Count -gt 0) { ' in ' + (($scan.Found | ForEach-Object { Hide-UserFolder $_ }) -join ', ') }); not read: $($scan.NotRead.Count)$(if ($scan.NotRead.Count -gt 0) { ' (' + (($scan.NotRead | ForEach-Object { Split-Path -Leaf $_ }) -join ', ') + ')' }); the control is in $($control.Found.Count) file(s)"

} catch {
    Add-Check $checks "the test ran to its end" $false "$_"
    $shown = $null
    if ($null -ne $program -and -not $program.HasExited) {
        $shown = Get-MainWindow -ProcessId $program.Id
    }
    Write-PageDiagnostics -Program $program -Window $shown
} finally {
    # The hive is put back whatever fails before it here.
    try {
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
    } finally {
        $hiveRestored = @(Restore-Hive -Before $hiveBefore)
    }
}

# Everything the run wrote into the user's hive is gone, and what was there before is as it was.
$hiveAfter = Get-HiveState
$same = $true
$theBrowsers = @()
foreach ($name in $hiveBefore.Keys) {
    $was = $hiveBefore[$name]
    $now = $hiveAfter[$name]
    if ($was.HostsKey -ne $now.HostsKey -or "$($was.Own)" -ne "$($now.Own)" -or $was.Others -ne $now.Others) {
        $same = $false
    }
    # A key of the vendor that was not there and is now is the run's unless the browser keeps
    # keys of its own in it, which a browser that ran writes, and which are said.
    if ($was.Vendor -ne $now.Vendor) {
        if ($now.Browser) {
            $theBrowsers += "below Software\$name the browser's own: $($now.Browser)"
        } else {
            $same = $false
        }
    }
}
Add-Check $checks "the user's hive is as it was before the run, by the run's own hand: no key of our host that was not there, no key of the tests, the hosts of other programs as they were, and nothing left for the end to put back" (
    $same -and -not $hiveAfter["tests"].HostsKey -and $hiveRestored.Count -eq 0) "after: $(Format-HiveState $hiveAfter); put back at the end: $(if ($hiveRestored.Count -gt 0) { $hiveRestored -join '; ' } else { 'nothing was left to put back' })$(if ($theBrowsers) { "; written by a browser that ran, and left: $($theBrowsers -join '; ')" })"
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
