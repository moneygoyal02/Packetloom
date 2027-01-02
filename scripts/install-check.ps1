<#
.SYNOPSIS
    The install check: a bundle installed, started, upgraded and uninstalled on this system
    (Phase 12, subphase 12B).

.DESCRIPTION
    What the bar of docs/phase-12-plan.md, section 3, asks of a bundle: installed on this
    machine without a question; its programs and the extension's packages in their places; the
    self-driven smoke test green against the installed copy (scripts/smoke-self-test.ps1, pointed
    at it by DLM_PROGRAMS_FOLDER); the next version installed over it, the program quit first by
    the word it takes (`--quit`; the quit that asks no question while downloads are at work is
    12D's); the smoke test green again; uninstalled, with every place the system keeps something
    of an installed program looked at afterwards, and the application's own folders of the user
    as they were before the run, which the smoke test judges on every system.

    On Windows the bundle is the NSIS installer for the current user (`/S`), and the places are
    the user's hive (the uninstall key, the key of the identifier), the Start menu and the desktop
    (the shortcuts), and the folder the installer chose. On Linux it is the .deb (`dpkg`, by
    `sudo`), the places `/usr/bin`, `/usr/lib/Packetloom` and the desktop entry; an AppImage
    beside it is run extracted (`--appimage-extract`), since the runners have no FUSE, through
    its `AppRun`, and said so. On macOS it is the .dmg, attached with its licence agreed to (the
    image carries the repository's licence as the sheet Finder shows first; hdiutil asks the same),
    its bundle copied to a folder of the run and never to /Applications, the layout read
    (Contents/MacOS for the programs, Contents/Resources for the extension), and the copy removed.

    The bridge is registered with no browser here: that is 12D's, by the installer's hooks.

.PARAMETER Bundle
    The installer, the package or the image. Empty: the one under target/release/bundle for this
    system that carries the version of Cargo.toml in its name.

.PARAMETER Upgrade
    The same for the next version (scripts/bundle.ps1 -Version), or `next`: the one under
    target/release/bundle that carries the version of Cargo.toml with its last number raised by
    one. Empty: no upgrade is tried.

.PARAMETER AppImage
    Linux: the AppImage to run extracted beside the package's checks. Empty: not tried.

.EXAMPLE
    pwsh -NoProfile -File scripts/install-check.ps1 -Upgrade target/release/bundle/nsis/Packetloom_0.1.1_x64-setup.exe
#>
[CmdletBinding()]
param(
    [string]$Bundle = "",
    [string]$Upgrade = "",
    [string]$AppImage = "",
    [ValidateRange(1, 60)][double]$Patience = 1
)

. (Join-Path $PSScriptRoot "self-test-common.ps1")
Set-Patience $Patience
$system = Get-SystemName
$root = Get-RepositoryRoot
$checks = New-CheckList
$ownBefore = Get-OwnFolderState
$folders = New-RunFolders -Name "install-check"
$shell = (Get-Process -Id $PID).Path
Write-Host "install check on $system"

# The version of the workspace, as Cargo.toml has it, and the next one.
function Get-RepositoryVersion {
    $found = Select-String -Path (Join-Path $root "Cargo.toml") -Pattern '^version = "(\d+\.\d+\.\d+)"' | Select-Object -First 1
    if ($null -eq $found) { throw "Cargo.toml names no version" }
    return $found.Matches[0].Groups[1].Value
}

function Get-NextVersion {
    $parts = (Get-RepositoryVersion) -split '\.'
    return ("{0}.{1}.{2}" -f $parts[0], $parts[1], ([int]$parts[2] + 1))
}

# The bundle of `$Version` under target/release/bundle, by the patterns of this system; or the
# one given, as it is.
function Find-Bundle {
    param([string]$Given, [string[]]$Patterns, [string]$Version)
    if ($Given -ne "" -and $Given -ne "next") {
        if (-not (Test-Path -LiteralPath $Given)) { throw "$Given is not there" }
        return (Resolve-Path -LiteralPath $Given).Path
    }
    # The repository's version under target/release/bundle; the next one where scripts/bundle.ps1
    # -Version puts it, target/release/bundle-next.
    $folder = if ($Given -eq "next") { "bundle-next" } else { "bundle" }
    $found = @()
    foreach ($pattern in $Patterns) {
        $found += @(Get-ChildItem -Path (Join-Path $root "target" "release" $folder $pattern) -File -ErrorAction SilentlyContinue |
            Where-Object { (Get-VersionInName $_.FullName) -eq $Version })
    }
    if ($found.Count -eq 0) { throw "no bundle of version $Version found under target/release/$folder for $($Patterns -join ', '): run scripts/bundle.ps1 first" }
    return ($found | Sort-Object LastWriteTime -Descending | Select-Object -First 1).FullName
}

function Get-VersionInName {
    param([string]$Path)
    if ((Split-Path -Leaf $Path) -match '[_-](\d+\.\d+\.\d+)[_-]') { return $Matches[1] }
    return ""
}

# The self-driven smoke test against the programs in `$programs`, in a shell of its own; through
# `$Launcher` where the programs need one (the `AppRun` of an AppImage). On a failure the layout
# around the programs is printed, so that a run's log says what was there.
function Invoke-SmokeTest {
    param([Parameter(Mandatory)][string]$Programs, [Parameter(Mandatory)][string]$Label, [string]$Launcher = "", [string]$LayoutRoot = "")
    $env:DLM_PROGRAMS_FOLDER = $Programs
    if ($Launcher -ne "") { $env:DLM_PROGRAM_LAUNCHER = $Launcher }
    try {
        & $shell -NoProfile -File (Join-Path $PSScriptRoot "smoke-self-test.ps1") -Patience $Patience 2>&1 | ForEach-Object { Write-Host ("    " + $_) }
        $code = $LASTEXITCODE
    } finally {
        Remove-Item Env:DLM_PROGRAMS_FOLDER -ErrorAction SilentlyContinue
        Remove-Item Env:DLM_PROGRAM_LAUNCHER -ErrorAction SilentlyContinue
    }
    if ($code -ne 0 -and $LayoutRoot -ne "") { Write-Layout -Root $LayoutRoot }
    Add-Check $checks "the smoke test, self-driven, is green against the installed copy ($Label)" ($code -eq 0) "exit code $code; programs in $Programs$(if ($Launcher -ne '') { ', started through ' + $Launcher })"
    return ($code -eq 0)
}

# The folders and files two levels below `$Root`, for the log of a run that failed.
function Write-Layout {
    param([Parameter(Mandatory)][string]$Root)
    Write-Host "    the layout below $Root (two levels):"
    foreach ($item in @(Get-ChildItem -LiteralPath $Root -ErrorAction SilentlyContinue | Sort-Object Name)) {
        Write-Host ("      {0}{1}" -f $item.Name, $(if ($item.PSIsContainer) { "/" } else { " (" + $item.Length + " bytes)" }))
        if ($item.PSIsContainer) {
            foreach ($inner in @(Get-ChildItem -LiteralPath $item.FullName -ErrorAction SilentlyContinue | Sort-Object Name | Select-Object -First 40)) {
                Write-Host ("        {0}{1}" -f $inner.Name, $(if ($inner.PSIsContainer) { "/" } else { " (" + $inner.Length + " bytes)" }))
            }
        }
    }
}

# The installed program started on the run's folder, its interface seen ready (the timing report
# it writes then) and its engine seen answering, then quit by the word (`--quit`), so that an
# upgrade finds no program running; the word is given once the interface is there, since a word
# that comes while the window is still being made is lost (ci #147: the program ended by force
# after 80 s, exit code 143). 12D's quit without the question is what an installer uses when
# downloads are at work; here none is. The program must end on the word with 0.
function Start-AndQuitInstalled {
    param([Parameter(Mandatory)][string]$Programs, [Parameter(Mandatory)][string]$Label, [string]$Launcher = "")
    $env:DLM_PROGRAMS_FOLDER = $Programs
    if ($Launcher -ne "") { $env:DLM_PROGRAM_LAUNCHER = $Launcher }
    try {
        $timingReport = Join-Path (Get-RunFolders) ("timing-" + [Guid]::NewGuid().ToString("N").Substring(0, 8) + ".json")
        $program = Start-Program -Arguments @("--timing-report", $timingReport)
        $ready = Wait-Until -TimeoutMilliseconds (Get-Patient 60000) -Condition {
            (Test-Path -LiteralPath $timingReport) -or $program.HasExited
        }
        $answered = $false
        if ($ready -and -not $program.HasExited) {
            $answered = Wait-Until -TimeoutMilliseconds (Get-Patient 60000) -Condition {
                $status = Invoke-Cli -Arguments @("status", "--json")
                return ($status.ExitCode -eq 0)
            }
        }
        Add-Check $checks "the installed program runs, its interface is ready and its engine answers ($Label)" ($answered -and (Test-Path -LiteralPath $timingReport)) $(
            if ($answered) { "answered" } elseif ($program.HasExited) { "the program ended with exit code $($program.ExitCode) before its interface was ready" } else { "no interface or no answer within the wait" })
        $wasRunning = -not $program.HasExited
        $enginesEnded = Stop-Program -Process $program
        $quitOnTheWord = $wasRunning -and $program.HasExited -and $program.ExitCode -eq 0
        Add-Check $checks "the installed program quit on the word and its engine ended with it ($Label)" ($quitOnTheWord -and $enginesEnded) $(
            if ($quitOnTheWord) { "exit code 0" } elseif (-not $wasRunning) { "the program had ended before the word, with exit code $($program.ExitCode)" } else { "exit code $($program.ExitCode) (not 0: ended by a signal, or by force after the word)" })
        if (-not ($quitOnTheWord -and $enginesEnded)) { Write-ProgramOutput }
    } finally {
        Remove-Item Env:DLM_PROGRAMS_FOLDER -ErrorAction SilentlyContinue
        Remove-Item Env:DLM_PROGRAM_LAUNCHER -ErrorAction SilentlyContinue
    }
}

function Test-Layout {
    param([Parameter(Mandatory)][string]$Programs, [Parameter(Mandatory)][string]$Extensions, [Parameter(Mandatory)][string]$Label)
    $suffix = if ($system -eq "windows") { ".exe" } else { "" }
    $missing = @()
    foreach ($name in "packetloom", "packetloom-engine", "packetloom-cli", "packetloom-bridge") {
        if (-not (Test-Path -LiteralPath (Join-Path $Programs "$name$suffix"))) { $missing += "$name$suffix" }
    }
    foreach ($browser in "chrome", "edge", "firefox") {
        if (-not (Test-Path -LiteralPath (Join-Path $Extensions $browser "manifest.json"))) { $missing += "extensions/$browser/manifest.json" }
    }
    Add-Check $checks "the four programs and the three packages of the extension are in their places ($Label)" ($missing.Count -eq 0) $(
        if ($missing.Count -eq 0) { "programs in $Programs; extensions in $Extensions" } else { "missing: $($missing -join ', ')" })
}

function Invoke-Silently {
    param([Parameter(Mandatory)][string]$Program, [string[]]$Arguments = @(), [int]$TimeoutMilliseconds = 300000)
    $process = Start-Process -FilePath $Program -ArgumentList $Arguments -PassThru -Wait:$false
    $null = $process.WaitForExit($TimeoutMilliseconds)
    if (-not $process.HasExited) {
        Stop-Process -Id $process.Id -Force -ErrorAction SilentlyContinue
        return -1
    }
    return $process.ExitCode
}

function Invoke-Sudo {
    param([Parameter(Mandatory)][string[]]$Arguments)
    $said = @(& sudo -n @Arguments 2>&1 | ForEach-Object { "$_" })
    return [pscustomobject]@{ ExitCode = $LASTEXITCODE; Said = ($said -join "`n") }
}

# macOS: the image attached at `$MountPoint`, read-only and unseen by Finder, and the bundles found
# on it. The image carries the repository's licence as its agreement: Tauri's bundler hands
# bundle_dmg the bundle's licenseFile as the EULA, and hdiutil udifrez writes it into the image.
# Finder shows it as a sheet to agree to before the image opens; hdiutil attach asks the same on
# its standard input, and attaches nothing when no answer comes, as at ci #151 (the third dispatch
# of Phase 12: "0 bundle(s)", with hdiutil's words discarded). So the answer is given, as a person
# gives it. On a failure hdiutil's code and words, the mount point's listing and the images attached
# are printed, and what the image holds is returned with the code, for the check to read.
function Mount-Image {
    param([Parameter(Mandatory)][string]$Image, [Parameter(Mandatory)][string]$MountPoint)
    $null = New-Item -ItemType Directory -Force -Path $MountPoint
    $agreement = @(& hdiutil imageinfo $Image 2>&1 | ForEach-Object { "$_" } | Where-Object { $_ -match "License" })
    if ($agreement.Count -gt 0) { Write-Host ("  " + ($agreement -join "; ").Trim()) }
    $said = @(@("y", "y", "y") | & hdiutil attach $Image -nobrowse -readonly -noautoopen -mountpoint $MountPoint 2>&1 | ForEach-Object { "$_" })
    $code = $LASTEXITCODE
    $apps = @(Get-ChildItem -LiteralPath $MountPoint -Directory -ErrorAction SilentlyContinue | Where-Object { $_.Name -like "*.app" })
    if ($code -ne 0 -or $apps.Count -ne 1) {
        Write-Host "    hdiutil attach $Image ended with ${code}; it said:"
        foreach ($line in $said) { Write-Host ("      " + $line) }
        Write-Host "    the mount point ${MountPoint}:"
        & ls -la $MountPoint 2>&1 | ForEach-Object { Write-Host ("      " + $_) }
        Write-Host "    the images attached (hdiutil info):"
        & hdiutil info 2>&1 | ForEach-Object { Write-Host ("      " + $_) }
    }
    return [pscustomobject]@{ Attached = ($code -eq 0); Code = $code; Apps = $apps }
}

function Dismount-Image {
    param([Parameter(Mandatory)][string]$MountPoint, [Parameter(Mandatory)][bool]$Attached)
    if (-not $Attached) { return }
    $said = @(& hdiutil detach $MountPoint -force 2>&1 | ForEach-Object { "$_" })
    if ($LASTEXITCODE -ne 0) {
        Write-Host "    hdiutil detach $MountPoint ended with ${LASTEXITCODE}; it said:"
        foreach ($line in $said) { Write-Host ("      " + $line) }
    }
}

$exitCode = 1
try {
    if ($system -eq "windows") {
        # --- Windows: the NSIS installer for the current user ----------------------------------------
        $installer = Find-Bundle -Given $Bundle -Patterns @("nsis/*-setup.exe") -Version (Get-RepositoryVersion)
        $expected = Get-VersionInName $installer
        Write-Host "  installer $installer (version $expected)"
        $uninstallKey = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall"
        $programsMenu = [Environment]::GetFolderPath("Programs")
        $desktop = [Environment]::GetFolderPath("DesktopDirectory")
        $snapshot = {
            [pscustomobject]@{
                Uninstall = @(Get-ChildItem -Path $uninstallKey -ErrorAction SilentlyContinue | ForEach-Object { $_.PSChildName })
                Software = @(Get-ChildItem -Path "HKCU:\Software" -ErrorAction SilentlyContinue | ForEach-Object { $_.PSChildName })
                Menu = @(Get-ChildItem -Path $programsMenu -Recurse -File -ErrorAction SilentlyContinue | ForEach-Object { $_.FullName })
                Desktop = @(Get-ChildItem -Path $desktop -File -ErrorAction SilentlyContinue | ForEach-Object { $_.FullName })
                Local = @(Get-ChildItem -Path $env:LOCALAPPDATA -Directory -ErrorAction SilentlyContinue | ForEach-Object { $_.Name })
            }
        }
        $before = & $snapshot

        $code = Invoke-Silently -Program $installer -Arguments @("/S")
        Add-Check $checks "the installer ran without a question and ended with 0" ($code -eq 0) "exit code $code"
        $after = & $snapshot
        $newKeys = @($after.Uninstall | Where-Object { $before.Uninstall -notcontains $_ })
        $installDir = ""
        $displayVersion = ""
        foreach ($key in $newKeys) {
            $values = Get-ItemProperty -Path (Join-Path $uninstallKey $key) -ErrorAction SilentlyContinue
            if ($null -ne $values -and "$($values.InstallLocation)" -ne "") {
                $installDir = "$($values.InstallLocation)".Trim('"')
                $displayVersion = "$($values.DisplayVersion)"
            }
        }
        if ($installDir -eq "") { $installDir = Join-Path $env:LOCALAPPDATA "Packetloom" }
        Add-Check $checks "the installer wrote one uninstall key of the user's, naming where it installed" ($newKeys.Count -eq 1 -and (Test-Path -LiteralPath $installDir)) "keys: $($newKeys -join ', '); folder: $installDir; version $displayVersion"
        Add-Check $checks "the version the key says is the bundle's" ($displayVersion -eq $expected) "key $displayVersion, bundle $expected"
        $newMenu = @($after.Menu | Where-Object { $before.Menu -notcontains $_ })
        $newDesktop = @($after.Desktop | Where-Object { $before.Desktop -notcontains $_ })
        Write-Host "  shortcuts: $(($newMenu + $newDesktop) -join '; ')"
        Test-Layout -Programs $installDir -Extensions (Join-Path $installDir "extensions") -Label "installed"
        $null = Invoke-SmokeTest -Programs $installDir -Label "installed"

        if ($Upgrade -ne "") {
            $next = Find-Bundle -Given $Upgrade -Patterns @("nsis/*-setup.exe") -Version (Get-NextVersion)
            $nextVersion = Get-VersionInName $next
            Start-AndQuitInstalled -Programs $installDir -Label "before the upgrade"
            $code = Invoke-Silently -Program $next -Arguments @("/S")
            Add-Check $checks "the next version installed over the first without a question" ($code -eq 0) "exit code $code"
            $keys = @((& $snapshot).Uninstall | Where-Object { $before.Uninstall -notcontains $_ })
            $upgraded = ""
            foreach ($key in $keys) {
                $values = Get-ItemProperty -Path (Join-Path $uninstallKey $key) -ErrorAction SilentlyContinue
                if ($null -ne $values) { $upgraded = "$($values.DisplayVersion)" }
            }
            $fileVersion = "$((Get-Item -LiteralPath (Join-Path $installDir 'packetloom.exe')).VersionInfo.ProductVersion)"
            Add-Check $checks "the key and the program say the next version, and one key stands" ($keys.Count -eq 1 -and $upgraded -eq $nextVersion -and $fileVersion.StartsWith($nextVersion)) "key $upgraded, program $fileVersion, bundle $nextVersion; keys $($keys.Count)"
            Test-Layout -Programs $installDir -Extensions (Join-Path $installDir "extensions") -Label "upgraded"
            $null = Invoke-SmokeTest -Programs $installDir -Label "upgraded"
        }

        $uninstaller = Join-Path $installDir "uninstall.exe"
        Add-Check $checks "the uninstaller is in the folder" (Test-Path -LiteralPath $uninstaller) $uninstaller
        if (Test-Path -LiteralPath $uninstaller) {
            # A silent NSIS uninstaller copies itself to the temporary folder (`Au_.exe`), returns at
            # once and goes on from there: the copy's end, the folder and the key are waited for.
            $null = Invoke-Silently -Program $uninstaller -Arguments @("/S")
            $gone = Wait-Until -TimeoutMilliseconds (Get-Patient 120000) -Condition {
                (-not (Test-Path -LiteralPath $installDir)) -and
                (@(Get-Process -Name "Au_" -ErrorAction SilentlyContinue).Count -eq 0) -and
                (@((& $snapshot).Uninstall | Where-Object { $before.Uninstall -notcontains $_ }).Count -eq 0)
            }
            Add-Check $checks "the uninstaller removed the folder it installed into and its key, and ended" $gone $installDir
        }
        $last = & $snapshot
        $leftKeys = @($last.Uninstall | Where-Object { $before.Uninstall -notcontains $_ })
        $leftSoftware = @($last.Software | Where-Object { $before.Software -notcontains $_ })
        $leftMenu = @($last.Menu | Where-Object { $before.Menu -notcontains $_ })
        $leftDesktop = @($last.Desktop | Where-Object { $before.Desktop -notcontains $_ })
        $leftLocal = @($last.Local | Where-Object { $before.Local -notcontains $_ })
        # The uninstaller of Tauri's NSIS template removes the uninstall key and the shortcuts, and
        # leaves the key Software\<publisher>\<product> it wrote, whose one value, the default one,
        # names the folder it installed into (read at 12B's first install on the development
        # machine; docs/phase-12-plan.md, section 4.5: 12D's hook of the uninstaller removes it).
        # That tree alone, with nothing but that value in it, is said as what it is and removed by
        # this check, so that the machine is left as before; anything else left fails the check.
        $publisherKey = $null
        if ($leftSoftware.Count -eq 1) {
            $key = Join-Path "HKCU:\Software" $leftSoftware[0]
            $inside = @(Get-ChildItem -Path $key -Recurse -ErrorAction SilentlyContinue)
            $valueNames = @((Get-Item -Path $key).GetValueNames())
            foreach ($subKey in $inside) { $valueNames += @($subKey.GetValueNames()) }
            $other = @($valueNames | Where-Object { $_ -ne "" })
            $folderNamed = ""
            if ($inside.Count -eq 1) { $folderNamed = "$($inside[0].GetValue(''))" }
            if ($inside.Count -le 1 -and $other.Count -eq 0 -and ($folderNamed -eq "" -or $folderNamed.TrimEnd('\') -eq $installDir.TrimEnd('\'))) { $publisherKey = $key }
        }
        $left = @($leftKeys + ($leftSoftware | Where-Object { $null -eq $publisherKey }) + $leftMenu + $leftDesktop + $leftLocal)
        $said = if ($left.Count -eq 0) { "the hive, the Start menu, the desktop and the user's local folder as before" } else { "left: $($left -join '; ')" }
        if ($null -ne $publisherKey) {
            Remove-Item -Path $publisherKey -Recurse -Force -ErrorAction SilentlyContinue
            $said += "; the key $publisherKey of Tauri's template, with the folder it installed into as its one value, left by the uninstaller and removed by this check (12D's hook of the uninstaller removes it)"
        }
        Add-Check $checks "nothing of the installation is left: no key of the user's hive, no shortcut, no folder" ($left.Count -eq 0) $said
    } elseif ($system -eq "linux") {
        # --- Linux: the .deb, and an AppImage run extracted --------------------------------------------
        $package = Find-Bundle -Given $Bundle -Patterns @("deb/*.deb") -Version (Get-RepositoryVersion)
        $expected = Get-VersionInName $package
        Write-Host "  package $package (version $expected)"
        $result = Invoke-Sudo -Arguments @("dpkg", "-i", $package)
        Add-Check $checks "the package installed without a question and dpkg ended with 0" ($result.ExitCode -eq 0) "exit code $($result.ExitCode)$(if ($result.ExitCode -ne 0) { ': ' + $result.Said })"
        $listed = @(& dpkg -L packetloom 2>$null)
        $extensions = @($listed | Where-Object { $_ -match '/extensions$' } | Select-Object -First 1)
        $extensionsFolder = if ($extensions.Count -gt 0) { $extensions[0] } else { "/usr/lib/Packetloom/extensions" }
        Write-Host "  the package holds $($listed.Count) entries; the extension's packages at $extensionsFolder"
        # Tauri names the folder of the resources by the product, `Packetloom`, and Linux tells the
        # case apart: compared as Linux compares it (`-ceq`).
        Add-Check $checks "the extension's packages sit where the engine looks for them (lib/Packetloom beside bin, the case as Linux reads it)" ($extensionsFolder -ceq "/usr/lib/Packetloom/extensions") $extensionsFolder
        Add-Check $checks "the package carries a desktop entry" (@($listed | Where-Object { $_ -match '/applications/.*\.desktop$' }).Count -gt 0) ""
        $installed = "$(& dpkg-query -W -f='${Version}' packetloom 2>$null)"
        Add-Check $checks "the version dpkg says is the bundle's" ($installed -eq $expected) "dpkg $installed, bundle $expected"
        Test-Layout -Programs "/usr/bin" -Extensions $extensionsFolder -Label "installed"
        $null = Invoke-SmokeTest -Programs "/usr/bin" -Label "installed"

        if ($Upgrade -ne "") {
            $next = Find-Bundle -Given $Upgrade -Patterns @("deb/*.deb") -Version (Get-NextVersion)
            $nextVersion = Get-VersionInName $next
            Start-AndQuitInstalled -Programs "/usr/bin" -Label "before the upgrade"
            $result = Invoke-Sudo -Arguments @("dpkg", "-i", $next)
            Add-Check $checks "the next version installed over the first" ($result.ExitCode -eq 0) "exit code $($result.ExitCode)$(if ($result.ExitCode -ne 0) { ': ' + $result.Said })"
            $installed = "$(& dpkg-query -W -f='${Version}' packetloom 2>$null)"
            Add-Check $checks "dpkg says the next version" ($installed -eq $nextVersion) "dpkg $installed, bundle $nextVersion"
            Test-Layout -Programs "/usr/bin" -Extensions $extensionsFolder -Label "upgraded"
            $null = Invoke-SmokeTest -Programs "/usr/bin" -Label "upgraded"
        }

        $result = Invoke-Sudo -Arguments @("dpkg", "--purge", "packetloom")
        Add-Check $checks "the package was removed and purged" ($result.ExitCode -eq 0) "exit code $($result.ExitCode)$(if ($result.ExitCode -ne 0) { ': ' + $result.Said })"
        $left = @()
        foreach ($path in "/usr/bin/packetloom", "/usr/bin/packetloom-engine", "/usr/bin/packetloom-cli", "/usr/bin/packetloom-bridge", "/usr/lib/Packetloom", "/usr/share/applications/packetloom.desktop") {
            if (Test-Path -LiteralPath $path) { $left += $path }
        }
        Add-Check $checks "nothing of the package is left in /usr" ($left.Count -eq 0) $(if ($left.Count -eq 0) { "the programs, the resources and the desktop entry gone" } else { "left: $($left -join ', ')" })

        if ($AppImage -ne "") {
            $image = (Resolve-Path -LiteralPath $AppImage).Path
            $extracted = Join-Path $folders "appimage"
            $null = New-Item -ItemType Directory -Force -Path $extracted
            & chmod +x $image
            Push-Location $extracted
            try {
                $null = & $image --appimage-extract 2>&1
                $code = $LASTEXITCODE
            } finally {
                Pop-Location
            }
            # The image's `AppRun` starts the program with what GTK, GLib and WebKitGTK look for
            # inside the image (the schemas, the modules, the loaders); the program started by its
            # own path finds none of it and GLib ends it with SIGTRAP (ci #147, exit code 133).
            # `APPDIR` is set as the image's runtime would set it when the image is mounted.
            $appRoot = Join-Path $extracted "squashfs-root"
            $appRun = Join-Path $appRoot "AppRun"
            $env:APPDIR = $appRoot
            Add-Check $checks "the AppImage extracted itself, with its AppRun (run extracted: the runners have no FUSE)" ($code -eq 0 -and (Test-Path -LiteralPath (Join-Path $appRoot "usr" "bin" "packetloom")) -and (Test-Path -LiteralPath $appRun)) "exit code $code"
            Test-Layout -Programs (Join-Path $appRoot "usr" "bin") -Extensions (Join-Path $appRoot "usr" "lib" "Packetloom" "extensions") -Label "AppImage, extracted"
            $null = Invoke-SmokeTest -Programs (Join-Path $appRoot "usr" "bin") -Label "AppImage, extracted" -Launcher $appRun -LayoutRoot (Join-Path $appRoot "usr")
            Remove-Item Env:APPDIR -ErrorAction SilentlyContinue
        }
    } else {
        # --- macOS: the .dmg, its bundle copied to the run's folder ------------------------------------
        $image = Find-Bundle -Given $Bundle -Patterns @("dmg/*.dmg") -Version (Get-RepositoryVersion)
        $expected = Get-VersionInName $image
        Write-Host "  image $image (version $expected)"
        $copy = Join-Path $folders "Packetloom.app"
        $mount = Join-Path $folders "dmg"
        $mounted = Mount-Image -Image $image -MountPoint $mount
        try {
            Add-Check $checks "the image attached and holds one bundle" ($mounted.Attached -and $mounted.Apps.Count -eq 1) ("hdiutil attach ended with {0}; {1} bundle(s): {2}" -f $mounted.Code, $mounted.Apps.Count, (($mounted.Apps | ForEach-Object { $_.Name }) -join ", "))
            if ($mounted.Apps.Count -eq 1) {
                & cp -R $mounted.Apps[0].FullName $copy
            }
        } finally {
            Dismount-Image -MountPoint $mount -Attached $mounted.Attached
        }
        # No bundle came off the image: the checks of its layout, its floor and the smoke test have
        # nothing to read and are not made (they would each fail on the same absence); the copy's
        # removal and the reading of the application's own folders are made whatever happened.
        if ($mounted.Apps.Count -ne 1) {
            Write-Host "  the layout, the floor, the smoke test and the upgrade are not checked: no bundle came off the image"
        } else {
            $programs = Join-Path $copy "Contents" "MacOS"
            $resources = Join-Path $copy "Contents" "Resources"
            Test-Layout -Programs $programs -Extensions (Join-Path $resources "extensions") -Label "the bundle"
            $plist = Join-Path $copy "Contents" "Info.plist"
            $floor = "$(& /usr/libexec/PlistBuddy -c 'Print :LSMinimumSystemVersion' $plist 2>$null)"
            $version = "$(& /usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' $plist 2>$null)"
            Add-Check $checks "the bundle names macOS 14.0 as its floor (D167) and the bundle's version" ($floor -eq "14.0" -and $version -eq $expected) "floor $floor, version $version, bundle $expected"
            $null = Invoke-SmokeTest -Programs $programs -Label "the bundle"

            if ($Upgrade -ne "") {
                $next = Find-Bundle -Given $Upgrade -Patterns @("dmg/*.dmg") -Version (Get-NextVersion)
                $nextVersion = Get-VersionInName $next
                Start-AndQuitInstalled -Programs $programs -Label "before the upgrade"
                $nextMount = Join-Path $folders "dmg-next"
                $nextMounted = Mount-Image -Image $next -MountPoint $nextMount
                try {
                    if ($nextMounted.Apps.Count -eq 1) {
                        & rm -rf $copy
                        & cp -R $nextMounted.Apps[0].FullName $copy
                    }
                } finally {
                    Dismount-Image -MountPoint $nextMount -Attached $nextMounted.Attached
                }
                $version = "$(& /usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' $plist 2>$null)"
                Add-Check $checks "the next version's bundle replaced the first" ($nextMounted.Attached -and $nextMounted.Apps.Count -eq 1 -and $version -eq $nextVersion) ("hdiutil attach ended with {0}; {1} bundle(s); version {2}, bundle {3}" -f $nextMounted.Code, $nextMounted.Apps.Count, $version, $nextVersion)
                if ($nextMounted.Apps.Count -ne 1) {
                    Write-Host "  the upgraded layout and smoke test are not checked: no bundle came off the next image"
                } else {
                    Test-Layout -Programs $programs -Extensions (Join-Path $resources "extensions") -Label "upgraded"
                    $null = Invoke-SmokeTest -Programs $programs -Label "upgraded"
                }
            }
        }
        & rm -rf $copy
        Add-Check $checks "the copy of the bundle is gone" (-not (Test-Path -LiteralPath $copy)) $copy
    }
} catch {
    Add-Check $checks "the check ran to its end" $false "$_"
}

Add-OwnFolderCheck $checks $ownBefore
$exitCode = Complete-CheckList $checks "install check"
Write-ChecksSummary -List $checks -Title "Install check ($system)"
if ($exitCode -ne 0) {
    Write-Host "the folder of this run is kept: $folders"
} else {
    Remove-RunFolders
}
exit $exitCode
