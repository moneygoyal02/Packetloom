<#
.SYNOPSIS
    The bundles of the three systems from Tauri's bundler (Phase 12, subphase 12B).

.DESCRIPTION
    Turns the programs `pnpm build` left in target/release into what a person installs
    (docs/phase-12-plan.md, section 4.2; docs/roadmap.md, D172, point B): on Windows the NSIS
    installer for the current user and the MSI, on Linux the .deb, the AppImage and the .rpm, on
    macOS the bundle and the .dmg. The three programs beside the desktop program (the engine, the
    command-line client and the bridge) go in as sidecars, named with the target triple as the
    bundler wants them, and the unpacked packages of the extension as resources; the licence the
    installers of Windows and the packages of Linux show is the two licences of the repository, one
    after the other, since either may be chosen, and the image of macOS shows none (D174: the
    bundler would make it the image's agreement). Nothing is signed (D172, point A); the updater's artefacts are not made (12G); the
    main program is not patched with the bundle's kind (`--no-binary-patching`), so that the
    program in target/release stays the one the audits and the tests read.

    The bundler fetches its own tools once per machine, from the Tauri project's releases on
    GitHub (NSIS, about 2 MB, and the WiX toolset, about 31 MB, on Windows; the AppImage tooling
    on Linux), into the folder the system keeps for an application's cache.

.PARAMETER Bundles
    Which bundles to make, as `tauri build --bundles` takes them: nsis, msi, deb, appimage, rpm,
    app, dmg. Empty: every kind the system has.

.PARAMETER Version
    A version for this build in place of the one of Cargo.toml, or `next`, the one of Cargo.toml
    with its last number raised by one: the install check upgrades to it
    (scripts/install-check.ps1). The programs keep their own version; the bundle and the main
    program's metadata carry this one, and the bundles go to target/release/bundle-next, while
    what target/release/bundle held is kept as it was (Tauri's bundler of macOS would remove it).

.PARAMETER Release
    The folder of the release build: target/release as a rule. For the scratch test of the
    functions that keep the bundles, with -FunctionsOnly.

.PARAMETER FunctionsOnly
    Define the functions and stop, for a scratch test that dot-sources this script.

.EXAMPLE
    pwsh -NoProfile -File scripts/bundle.ps1 -Bundles nsis
    pwsh -NoProfile -File scripts/bundle.ps1 -Bundles nsis -Version 0.1.1
#>
[CmdletBinding()]
param(
    [string[]]$Bundles = @(),
    [ValidatePattern('^(\d+\.\d+\.\d+|next)?$')][string]$Version = "",
    # The folder of the release build, target/release as a rule; another for the scratch test of
    # the functions below, which dot-sources this script with -FunctionsOnly.
    [string]$Release = "",
    [switch]$FunctionsOnly
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$onWindows = [System.Runtime.InteropServices.RuntimeInformation]::IsOSPlatform([System.Runtime.InteropServices.OSPlatform]::Windows)
$onMacOs = [System.Runtime.InteropServices.RuntimeInformation]::IsOSPlatform([System.Runtime.InteropServices.OSPlatform]::OSX)
$suffix = if ($onWindows) { ".exe" } else { "" }
$release = if ($Release -ne "") { $Release } else { Join-Path $root "target" "release" }
$tauriFolder = Join-Path $root "apps" "desktop" "src-tauri"
$binaries = Join-Path $tauriFolder "binaries"
$bundleInput = Join-Path $release "bundle-input"

function Say {
    param([string]$Text)
    Write-Host ("bundle  " + $Text)
}

# The version of the workspace, as Cargo.toml has it.
function Get-RepositoryVersion {
    $found = Select-String -Path (Join-Path $root "Cargo.toml") -Pattern '^version = "(\d+\.\d+\.\d+)"' | Select-Object -First 1
    if ($null -eq $found) { throw "Cargo.toml names no version" }
    return $found.Matches[0].Groups[1].Value
}

# --- A build of another version keeps the bundles that are there ---------------------------------
#
# Tauri's bundler of macOS removes the whole of target/release/bundle/dmg before it writes a new
# image, and the bundle's folder (target/release/bundle/macos/<name>.app) before it writes a new
# bundle: the second build of 12B's install check (the next version, for the upgrade) left no image
# of the repository's version behind (ci #150, the second dispatch of Phase 12). The installers of
# Windows and the packages of Linux replace a file of their own name alone and leave the others
# (ci #147, #150). So a build of another version moves everything under target/release/bundle aside
# first (Save-Bundles), builds into an empty folder, moves what it made to target/release/bundle-next
# (Move-BuildToNext), puts the first folder back (Restore-Bundles) and reads that every file it held
# is there again, as it was (Test-BundlesRestored).
#
# The inventory names a file by its path under the folder, compared byte for byte: a folder of Linux
# may hold two names that differ in their case alone, and the AppDir of the AppImage does (Tauri's
# copy of the icon, Packetloom.png, beside linuxdeploy's link to it, packetloom.png), which a
# hashtable of PowerShell's own making, blind to case, folds into one entry (ci #151: the link was
# read against the copy's size). A symbolic link is noted by where it points, read without being
# followed, and a file by its size: the two readings are of the same kind whatever the link leads to.

# A file of the inventory, as it is read: a symbolic link by its target, a file by its size.
function Get-FileNote {
    param([Parameter(Mandatory)][System.IO.FileSystemInfo]$File)
    if ($null -ne $File.LinkTarget) { return "a link to " + $File.LinkTarget }
    return "$($File.Length) bytes"
}

# Moves target/release/bundle aside and returns what it held: every file, hidden ones too, by its
# path under the folder and its note, for the reading afterwards. Nothing there: an empty inventory.
function Save-Bundles {
    param([Parameter(Mandatory)][string]$ReleaseFolder)
    $bundleFolder = Join-Path $ReleaseFolder "bundle"
    $stash = Join-Path $ReleaseFolder "bundle-kept"
    $inventory = [System.Collections.Hashtable]::new([System.StringComparer]::Ordinal)
    if (Test-Path -LiteralPath $stash) { Remove-Item -LiteralPath $stash -Recurse -Force }
    if (Test-Path -LiteralPath $bundleFolder) {
        foreach ($file in @(Get-ChildItem -LiteralPath $bundleFolder -Recurse -File -Force)) {
            $inventory[$file.FullName.Substring($bundleFolder.Length + 1)] = Get-FileNote -File $file
        }
        Move-Item -LiteralPath $bundleFolder -Destination $stash
    }
    return $inventory
}

# Moves what the build left under target/release/bundle to target/release/bundle-next, whole.
function Move-BuildToNext {
    param([Parameter(Mandatory)][string]$ReleaseFolder)
    $bundleFolder = Join-Path $ReleaseFolder "bundle"
    $next = Join-Path $ReleaseFolder "bundle-next"
    if (Test-Path -LiteralPath $next) { Remove-Item -LiteralPath $next -Recurse -Force }
    if (Test-Path -LiteralPath $bundleFolder) {
        Move-Item -LiteralPath $bundleFolder -Destination $next
    } else {
        $null = New-Item -ItemType Directory -Force -Path $next
    }
}

# Puts the folder Save-Bundles moved aside back as target/release/bundle.
function Restore-Bundles {
    param([Parameter(Mandatory)][string]$ReleaseFolder)
    $bundleFolder = Join-Path $ReleaseFolder "bundle"
    $stash = Join-Path $ReleaseFolder "bundle-kept"
    if (Test-Path -LiteralPath $bundleFolder) { Remove-Item -LiteralPath $bundleFolder -Recurse -Force }
    if (Test-Path -LiteralPath $stash) {
        Move-Item -LiteralPath $stash -Destination $bundleFolder
    }
}

# Every file of the inventory is under target/release/bundle again, as it was noted; the ones that
# are not, by their relative paths (with what was noted and what is read, where the file is there).
function Test-BundlesRestored {
    param([Parameter(Mandatory)][string]$ReleaseFolder, [Parameter(Mandatory)][hashtable]$Inventory)
    $bundleFolder = Join-Path $ReleaseFolder "bundle"
    $missing = @()
    foreach ($relative in ($Inventory.Keys | Sort-Object)) {
        $file = Join-Path $bundleFolder $relative
        $shown = $relative.Replace("\", "/")
        if (-not (Test-Path -LiteralPath $file -PathType Leaf)) { $missing += $shown; continue }
        $now = Get-FileNote -File (Get-Item -LiteralPath $file -Force)
        if ($now -ne $Inventory[$relative]) { $missing += "$shown ($($Inventory[$relative]) before, $now now)" }
    }
    return $missing
}

# --- The bundler's configuration on macOS: without the licence file ------------------------------
#
# Tauri's bundler hands `bundle.licenseFile` to the image of macOS as its agreement, which Finder
# shows as a sheet before the image opens and `hdiutil attach` asks for on its standard input
# (ci #151, the third dispatch of Phase 12): an image of a program under MIT or Apache-2.0 has no
# reason to show one. So on macOS the bundler is given the tracked configuration without that one
# key, written here for the build; the installers of Windows and the packages of Linux keep it
# (docs/roadmap.md, D174, the second amendment). The tracked file stays as it is, and with it the
# rule of `check-architecture` that holds it to `bundle` and nothing else.

# Writes `Source` (tauri.bundle.conf.json) to `Destination` without `bundle.licenseFile`, and
# returns the names of the keys the written `bundle` holds.
function New-MacOsBundleConfig {
    param([Parameter(Mandatory)][string]$Source, [Parameter(Mandatory)][string]$Destination)
    $configuration = Get-Content -LiteralPath $Source -Raw | ConvertFrom-Json
    if ($null -eq $configuration.bundle) { throw "$Source holds no bundle section" }
    $configuration.bundle.PSObject.Properties.Remove("licenseFile")
    $null = New-Item -ItemType Directory -Force -Path (Split-Path -Parent $Destination)
    [IO.File]::WriteAllText($Destination, (($configuration | ConvertTo-Json -Depth 10) + "`n"), (New-Object System.Text.UTF8Encoding($false)))
    return @($configuration.bundle.PSObject.Properties | ForEach-Object { $_.Name })
}

if ($FunctionsOnly) { return }

if ($Version -eq "next") {
    $parts = (Get-RepositoryVersion) -split '\.'
    $Version = "{0}.{1}.{2}" -f $parts[0], $parts[1], ([int]$parts[2] + 1)
}

# The target triple of this machine, which names the sidecars.
$hostLine = @(& rustc -vV | Where-Object { $_ -match '^host:\s*(\S+)' })
if ($hostLine.Count -eq 0) { throw "rustc -vV names no host" }
$null = $hostLine[0] -match '^host:\s*(\S+)'
$triple = $Matches[1]
Say "target triple $triple"

# The programs, as pnpm build leaves them.
foreach ($name in "packetloom", "packetloom-engine", "packetloom-cli", "packetloom-bridge") {
    $program = Join-Path $release "$name$suffix"
    if (-not (Test-Path -LiteralPath $program)) { throw "$program is not there: run pnpm build first" }
}
$dist = Join-Path $root "apps" "browser-extension" "dist"
foreach ($browser in "chrome", "edge", "firefox") {
    if (-not (Test-Path -LiteralPath (Join-Path $dist $browser))) { throw "the extension's package for $browser is not in ${dist}: run pnpm build first" }
}

# The sidecars, named with the triple.
$null = New-Item -ItemType Directory -Force -Path $binaries
foreach ($name in "packetloom-engine", "packetloom-cli", "packetloom-bridge") {
    $from = Join-Path $release "$name$suffix"
    $to = Join-Path $binaries "$name-$triple$suffix"
    Copy-Item -LiteralPath $from -Destination $to -Force
    Say ("sidecar {0} ({1} bytes)" -f (Split-Path -Leaf $to), (Get-Item -LiteralPath $to).Length.ToString("N0", [Globalization.CultureInfo]::InvariantCulture))
}

# The licence the installers show: both, since either may be chosen (docs/roadmap.md, D9).
$null = New-Item -ItemType Directory -Force -Path $bundleInput
$licence = @(
    "Packetloom is licensed under either of the MIT licence or the Apache License, Version 2.0,",
    "at your option. Both texts follow.",
    "",
    "========================================================================",
    "MIT",
    "========================================================================",
    "",
    (Get-Content -LiteralPath (Join-Path $root "LICENSE-MIT") -Raw),
    "========================================================================",
    "Apache License, Version 2.0",
    "========================================================================",
    "",
    (Get-Content -LiteralPath (Join-Path $root "LICENSE-APACHE") -Raw)
) -join "`n"
[IO.File]::WriteAllText((Join-Path $bundleInput "LICENSE.txt"), $licence, (New-Object System.Text.UTF8Encoding($false)))

$bundleConfig = Join-Path $tauriFolder "tauri.bundle.conf.json"
if ($onMacOs) {
    $derived = Join-Path $bundleInput "tauri.bundle.macos.json"
    $keys = @(New-MacOsBundleConfig -Source $bundleConfig -Destination $derived)
    Say ("the bundler's configuration for macOS written without the licence file (bundle: {0})" -f ($keys -join ", "))
    $bundleConfig = $derived
}
$arguments = @("--filter", "@dlm/desktop", "tauri", "build", "--ci", "--no-binary-patching", "--config", $bundleConfig)
if ($Version -ne "") {
    $versionFile = Join-Path $bundleInput "version.json"
    [IO.File]::WriteAllText($versionFile, ('{{ "version": "{0}" }}' -f $Version), (New-Object System.Text.UTF8Encoding($false)))
    $arguments += @("--config", $versionFile)
    Say "version $Version for this build"
}
if ($Bundles.Count -gt 0) {
    $arguments += @("--bundles", ($Bundles -join ","))
}
$kept = @{}
if ($Version -ne "") {
    $kept = Save-Bundles -ReleaseFolder $release
    Say ("the bundles that are there moved aside ({0} files) for the build of {1}" -f $kept.Count, $Version)
}
$pnpm = if ($onWindows) { "pnpm.cmd" } else { "pnpm" }
Say ("{0} {1}" -f $pnpm, ($arguments -join " "))
$code = 1
try {
    Push-Location $root
    try {
        & $pnpm @arguments
        $code = $LASTEXITCODE
    } finally {
        Pop-Location
    }
} finally {
    # Even after a build that was stopped, the folder goes back: the bundles of the repository's
    # version are what the run keeps and what the install check reads first.
    if ($Version -ne "") {
        Move-BuildToNext -ReleaseFolder $release
        Restore-Bundles -ReleaseFolder $release
    }
}
if ($code -ne 0) {
    Write-Host "bundle  FAILED: tauri build ended with $code"
}
if ($Version -ne "") {
    $missing = @(Test-BundlesRestored -ReleaseFolder $release -Inventory $kept)
    if ($missing.Count -gt 0) {
        Write-Host ("bundle  FAILED: after the build of {0} these files of target/release/bundle are not as they were: {1}" -f $Version, ($missing -join ", "))
        exit 1
    }
    Say ("the {0} files of target/release/bundle are back as they were; the build of {1} is under target/release/bundle-next" -f $kept.Count, $Version)
}
if ($code -ne 0) {
    exit $code
}

# What was made, with its size: under target/release/bundle, or under target/release/bundle-next
# for a build of another version (the install check finds the next version there). The bundler's
# own tools (linuxdeploy and its plugin, fetched into appimage/tools) are no bundle.
$bundleFolder = if ($Version -ne "") { Join-Path $release "bundle-next" } else { Join-Path $release "bundle" }
$made = @(Get-ChildItem -LiteralPath $bundleFolder -Recurse -File -ErrorAction SilentlyContinue |
    Where-Object { $_.Extension -in ".exe", ".msi", ".deb", ".AppImage", ".rpm", ".dmg" -and $_.FullName -notmatch '[\\/]bundle(-next)?[\\/](nsis|msi)[\\/].*[\\/]' -and $_.FullName -notmatch '[\\/]tools[\\/]' })
$apps = @(Get-ChildItem -LiteralPath $bundleFolder -Directory -Recurse -ErrorAction SilentlyContinue | Where-Object { $_.Name -like "*.app" })
# Each with its SHA-256, so that what a person runs can be compared with what the run built
# (docs/installation.md, section 5; the bundles are unsigned until D172, point A, is taken up).
$lines = @()
foreach ($file in $made) {
    $digest = (Get-FileHash -LiteralPath $file.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
    $lines += ("| {0} | {1} bytes ({2} MiB) | {3} |" -f $file.FullName.Substring($root.Length + 1).Replace("\", "/"), $file.Length.ToString("N0", [Globalization.CultureInfo]::InvariantCulture), ($file.Length / 1MB).ToString("N1", [Globalization.CultureInfo]::InvariantCulture), $digest)
}
foreach ($app in $apps) {
    $size = (Get-ChildItem -LiteralPath $app.FullName -Recurse -File | Measure-Object -Property Length -Sum).Sum
    $lines += ("| {0} | {1} bytes ({2} MiB), the bundle | (a folder) |" -f $app.FullName.Substring($root.Length + 1).Replace("\", "/"), ([long]$size).ToString("N0", [Globalization.CultureInfo]::InvariantCulture), ($size / 1MB).ToString("N1", [Globalization.CultureInfo]::InvariantCulture))
}
Write-Host ""
Write-Host "bundle  made:"
foreach ($line in $lines) { Write-Host ("        " + $line) }
if ($env:GITHUB_STEP_SUMMARY) {
    $summary = @("### Bundles", "", "| Bundle | Size | SHA-256 |", "|---|---|---|") + $lines + @("")
    [IO.File]::AppendAllText($env:GITHUB_STEP_SUMMARY, ($summary -join "`n"), (New-Object System.Text.UTF8Encoding($false)))
}
if ($lines.Count -eq 0) {
    Write-Host "bundle  FAILED: nothing was made"
    exit 1
}
exit 0
