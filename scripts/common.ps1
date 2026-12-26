# Helpers shared by the test and measurement scripts. Windows only: other systems are tested in CI.
#
# The scripts start the built program, watch it from outside and ask it to quit. They need no
# elevation and install nothing. They read the window through UI Automation, the interface that
# screen readers use, so they see what the window says without taking pictures of the screen.
#
# Every run of the program that a script starts keeps to a folder of its own below `target\tmp`
# (New-RunFolders): its database, its log and the files of its WebView are there, and the
# application's folder of the user is neither read nor written. `clean-dev-data.ps1` is the one
# script that works on that folder, and it starts nothing.

# A function that returns an empty list hands back nothing at all in PowerShell, so callers that
# count results wrap the call: @(Get-RunningPrograms).Count.
Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"
Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes

$script:RepositoryRoot = Split-Path -Parent $PSScriptRoot
$script:ShellFolder = Join-Path $script:RepositoryRoot "apps\desktop\src-tauri"
$script:ProgramName = "packetloom"
# The engine process the program starts beside itself (Phase 7): the same folder, this name.
$script:EngineName = "packetloom-engine"
# The command-line client (Phase 7, subphase 7C): the same folder, this name. It reaches the
# engine of a run at the endpoint named for the run's folder, as the program does.
$script:CliName = "packetloom-cli"
$script:WebViewProcessName = "msedgewebview2.exe"
$script:MainWindowClass = "Tauri Window"

function Get-RepositoryRoot {
    return $script:RepositoryRoot
}

# What a script prints or writes may be kept in the repository as part of a report, and the
# repository is public. The folder of the user who runs a script carries the name of the account,
# so it is never written out: it is written as this placeholder (docs/roadmap.md, D74).
$script:UserFolderPlaceholder = "<USERPROFILE>"

# A text, or each text of a pipeline, with the folder of the user written as the placeholder: as
# Windows writes the folder, with every backslash doubled or doubled twice, as JSON has it, and
# with forward slashes. Letters count without regard to their case, as in a path of Windows. A
# longer name that only begins like the folder is another folder. A text that names nobody comes
# out as it went in.
function Hide-UserFolder {
    [CmdletBinding()]
    param([Parameter(Position = 0, ValueFromPipeline)][AllowNull()][AllowEmptyString()][string]$Text)
    process {
        $folder = "$env:USERPROFILE".TrimEnd("\")
        if ([string]::IsNullOrEmpty($Text) -or $folder.Length -lt 4) {
            return $Text
        }
        $forms = @(
            $folder,
            $folder.Replace("\", "\\"),
            $folder.Replace("\", "\\\\"),
            $folder.Replace("\", "/")
        )
        foreach ($form in $forms) {
            $pattern = [regex]::Escape($form) + "(?![A-Za-z0-9_-])"
            $Text = [regex]::Replace($Text, $pattern, $script:UserFolderPlaceholder, "IgnoreCase")
        }
        return $Text
    }
}

# The name and identifier are defined once, in the shell's configuration file.
function Get-ShellConfiguration {
    $path = Join-Path $script:ShellFolder "tauri.conf.json"
    return Get-Content -LiteralPath $path -Raw | ConvertFrom-Json
}

# The application's own folder of the user: where a run keeps its files that was not given a
# folder. No script starts such a run. The folder is named here for `clean-dev-data.ps1`, and for
# Get-OwnFolderState, which looks at it from outside.
function Get-ApplicationFolder {
    return Join-Path $env:LOCALAPPDATA (Get-ShellConfiguration).identifier
}

# --- The folder of a script's runs ------------------------------------------------------------------
#
# A script names one folder, and every run of the program it starts keeps to it: the program is
# started with `--folders`, a diagnostic argument, and puts its data, its log and its cache with
# the files of the WebView below the folder it is given (docs/phase-5b-plan.md, section 4.10).

$script:RunFoldersRoot = Join-Path $script:RepositoryRoot "target\tmp\desktop-runs"
$script:RunFolders = $null

# Makes a new, empty folder for the runs of this script and returns it. `Name` says which script
# it belongs to; the rest of its name is made up, so that no run finds what another one left.
function New-RunFolders {
    param([Parameter(Mandatory)][ValidatePattern('^[a-z0-9-]+$')][string]$Name)
    $folder = Join-Path $script:RunFoldersRoot ("{0}-{1}" -f $Name, [Guid]::NewGuid().ToString("N").Substring(0, 8))
    $null = New-Item -ItemType Directory -Force -Path $folder
    $script:RunFolders = $folder
    return $folder
}

# The folder of this script's runs. A script that has named none starts nothing: the program
# would otherwise run on the folders of the user.
function Get-RunFolders {
    if (-not $script:RunFolders) {
        throw "This script has not named the folder its runs keep to (New-RunFolders). The program is not started on the folders of the user."
    }
    return $script:RunFolders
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

# The name of the main door of the endpoint of a run that keeps to `Folder`, for this user, as
# the programs name it (platform_services::endpoint::endpoint_names): the application's
# identifier, the run's suffix and the user's SID, without the pipe's prefix.
function Get-EndpointPipeName {
    param([Parameter(Mandatory)][string]$Folder)
    $identifier = (Get-ShellConfiguration).identifier
    $user = [System.Security.Principal.WindowsIdentity]::GetCurrent().User.Value
    return "$identifier.$(Get-RunSuffix -Folder $Folder).$user"
}

# Removes the folder of this script's runs, and refuses anything that is not below the folder
# for such folders. What the WebView's processes still hold for a moment after they were told to
# end is waited for.
function Remove-RunFolders {
    if (-not $script:RunFolders) {
        return
    }
    $full = [IO.Path]::GetFullPath($script:RunFolders)
    $root = [IO.Path]::GetFullPath($script:RunFoldersRoot).TrimEnd("\") + "\"
    if (-not $full.StartsWith($root, [StringComparison]::OrdinalIgnoreCase)) {
        throw "Refusing to remove '$full': it is not below $root"
    }
    $removed = Wait-Until -TimeoutMilliseconds 10000 -IntervalMilliseconds 250 -Condition {
        if (Test-Path -LiteralPath $full) {
            Remove-Item -LiteralPath $full -Recurse -Force -ErrorAction SilentlyContinue
        }
        -not (Test-Path -LiteralPath $full)
    }
    if (-not $removed) {
        Write-Warning "The folder of this run could not be removed: $(Hide-UserFolder $full)"
    }
    $script:RunFolders = $null
}

# What the application's own folder of the user looks like from outside: whether it is there, and
# if it is, how many files and folders it holds, how many bytes, and when the newest of the
# files was written. A script takes this before its runs and after them: the two must be the
# same, because its runs keep to a folder of their own. Nothing in the folder is opened.
function Get-OwnFolderState {
    $folder = Get-ApplicationFolder
    if (-not (Test-Path -LiteralPath $folder)) {
        return "it is not there"
    }
    $files = 0
    $folders = 0
    $bytes = [long]0
    $newest = [DateTime]::MinValue
    foreach ($entry in @(Get-ChildItem -LiteralPath $folder -Recurse -Force -ErrorAction SilentlyContinue)) {
        if ($entry.PSIsContainer) {
            $folders += 1
            continue
        }
        $files += 1
        $bytes += $entry.Length
        if ($entry.LastWriteTimeUtc -gt $newest) {
            $newest = $entry.LastWriteTimeUtc
        }
    }
    return "{0} files in {1} folders, {2} bytes, the newest written at {3:yyyy-MM-ddTHH:mm:ss.fffZ}" -f $files, $folders, $bytes, $newest
}

# Adds the check that the application's folder of the user is what it was when `Before` was taken
# (Get-OwnFolderState), before the script started anything.
function Add-OwnFolderCheck {
    param(
        [Parameter(Mandatory)]$List,
        [Parameter(Mandatory)][string]$Before,
        [string]$Name = "the application's folder of the user is as it was before this run"
    )
    $after = Get-OwnFolderState
    $detail = "before: $Before; after: $after"
    if ($after -eq $Before) {
        # How many files it holds is all that is said of a folder that did not change.
        $detail = ($after -split ",", 2)[0] + ": none was added and none written"
        if ($after -notmatch "^\d+ files") {
            $detail = $after
        }
    }
    Add-Check $List $Name ($after -eq $Before) $detail
}

# One argument as Windows programs expect to find it on their command line.
function ConvertTo-QuotedArgument {
    param([Parameter(Mandatory)][AllowEmptyString()][string]$Argument)
    if ($Argument -ne "" -and $Argument -notmatch '[\s"]') {
        return $Argument
    }
    # Backslashes count double in front of a quotation mark, and in front of the closing one.
    $escaped = $Argument -replace '(\\*)"', '$1$1\"'
    $escaped = $escaped -replace '(\\+)$', '$1$1'
    return '"' + $escaped + '"'
}

function Get-ProgramPath {
    $path = Join-Path $script:RepositoryRoot "target\release\$script:ProgramName.exe"
    if (-not (Test-Path -LiteralPath $path)) {
        throw "The program has not been built. Run: pnpm build"
    }
    # The program starts its engine from beside its own executable (Phase 7): a build of the
    # one without the other would open a window that says the engine is unavailable.
    $engine = Join-Path (Split-Path -Parent $path) "$script:EngineName.exe"
    if (-not (Test-Path -LiteralPath $engine)) {
        throw "The engine has not been built beside the program ($engine). Run: pnpm build"
    }
    return $path
}

# The command-line client, built beside the program by `pnpm build`.
function Get-CliPath {
    $path = Join-Path $script:RepositoryRoot "target\release\$script:CliName.exe"
    if (-not (Test-Path -LiteralPath $path)) {
        throw "The command-line client has not been built beside the program ($path). Run: pnpm build"
    }
    return $path
}

# Runs the command-line client against the engine of this script's run (or of the run below
# `Below`), and returns what it said: the exit code, the lines of its output, the lines of its
# errors, and the output read as JSON where it was asked for JSON. The client starts no engine.
function Invoke-Cli {
    param(
        [Parameter(Mandatory)][string[]]$Arguments,
        [ValidatePattern('^[a-z0-9-]*$')][string]$Below = ""
    )
    $folders = Get-RunFolders
    if ($Below) {
        $folders = Join-Path $folders $Below
    }
    $outFile = [IO.Path]::GetTempFileName()
    $errFile = [IO.Path]::GetTempFileName()
    try {
        $line = (@(@("--folders", $folders) + $Arguments | ForEach-Object { ConvertTo-QuotedArgument $_ })) -join " "
        $process = Start-Process -FilePath (Get-CliPath) -ArgumentList $line -NoNewWindow -Wait -PassThru `
            -RedirectStandardOutput $outFile -RedirectStandardError $errFile
        $out = @(Get-Content -LiteralPath $outFile -Encoding UTF8)
        $err = @(Get-Content -LiteralPath $errFile -Encoding UTF8)
        $json = $null
        if ($Arguments -contains "--json" -and $out.Count -gt 0) {
            try {
                $json = ($out -join "`n") | ConvertFrom-Json
            } catch {
                $json = $null
            }
        }
        return [pscustomobject]@{
            ExitCode = $process.ExitCode
            Lines    = $out
            Errors   = $err
            Json     = $json
        }
    } finally {
        Remove-Item -LiteralPath $outFile, $errFile -ErrorAction SilentlyContinue
    }
}

function Get-RunningPrograms {
    return @(Get-Process -Name $script:ProgramName -ErrorAction SilentlyContinue)
}

# The engine processes that are running: the program starts one beside itself, and ends it when
# it quits, unless the user has it keep downloading (Phase 7).
function Get-RunningEngines {
    return @(Get-Process -Name $script:EngineName -ErrorAction SilentlyContinue)
}

function Assert-ProgramNotRunning {
    if (@(Get-RunningPrograms).Count -gt 0) {
        throw "$script:ProgramName is already running. Quit it first (tray menu, or: $script:ProgramName.exe --quit)."
    }
    # An engine of the user's own may be running without the program, by the user's choice; one
    # of a run of these scripts never is, since every run keeps to a folder of its own and its
    # engine to an endpoint named for that folder. Nothing is done about either here.
}

# Builds of the program that were looked at, and whether they know the argument `--folders`.
$script:KnowsFolders = @{}

# Whether a build of the program knows the argument that keeps a run to a folder of its own. A
# build from before that argument would pass it over, as it passes over every argument it does
# not know, and run on the folders of the user. So the file is looked at before it is started.
# Nothing is run for this.
#
# What is looked for is the beginning of what the program says when it refuses a launch whose
# `--folders` names no folder (apps\desktop\src-tauri\src\arguments.rs, where a test holds the
# sentence to these words). The names of the arguments themselves are not in a built program as
# they are written: the compiler compares them piece by piece.
$script:WordsOfABuildThatKnowsFolders = "--folders needs a folder"

function Test-ProgramKnowsFolders {
    param([Parameter(Mandatory)][string]$Path)
    $file = Get-Item -LiteralPath $Path
    $key = "{0}|{1}|{2}" -f $file.FullName, $file.Length, $file.LastWriteTimeUtc.Ticks
    if (-not $script:KnowsFolders.ContainsKey($key)) {
        # Read as Latin-1, every byte is one character and none is lost, so the text can be searched.
        $text = [Text.Encoding]::GetEncoding(28591).GetString([IO.File]::ReadAllBytes($file.FullName))
        $script:KnowsFolders[$key] = $text.Contains($script:WordsOfABuildThatKnowsFolders)
    }
    return $script:KnowsFolders[$key]
}

# Starts the program and returns its process. The run keeps to the folder of this script's runs
# (New-RunFolders): it is started with `--folders`, and with the switch of the environment that
# makes the program honour its diagnostic arguments, of which that is one.
#
# With -Path another build of the program is started than the one in `target\release`. With
# -Below the run keeps to a folder of that name inside the folder of the script's runs, for a
# script that starts runs which must not share their files.
#
# A build that does not know `--folders`, or does not refuse a launch that names no folder with
# it, is not started at all (Test-ProgramKnowsFolders).
function Start-Program {
    param(
        [string[]]$Arguments = @(),
        [string]$Path,
        [ValidatePattern('^[a-z0-9-]*$')][string]$Below = ""
    )
    if (-not $Path) {
        $Path = Get-ProgramPath
    }
    $folders = Get-RunFolders
    if ($Below) {
        $folders = Join-Path $folders $Below
    }
    if (-not (Test-ProgramKnowsFolders -Path $Path)) {
        throw "$(Hide-UserFolder $Path) is not a build that refuses a launch whose --folders names no folder: it was made before the argument existed, or it no longer refuses. It is not started, because it could run on the folders of the user. Build the program again (pnpm build)."
    }
    $line = (@(@("--folders", $folders) + $Arguments | ForEach-Object { ConvertTo-QuotedArgument $_ })) -join " "
    $previous = $env:DLM_DIAGNOSTICS
    $env:DLM_DIAGNOSTICS = "1"
    try {
        $process = Start-Process -FilePath $Path -ArgumentList $line -PassThru
        # Reading the handle now is what makes the exit code readable after the process has ended.
        $null = $process.Handle
        return $process
    } finally {
        if ($null -ne $previous) {
            $env:DLM_DIAGNOSTICS = $previous
        } else {
            Remove-Item Env:DLM_DIAGNOSTICS -ErrorAction SilentlyContinue
        }
    }
}

# How many times as long as on a developer's machine every wait of a script may last. The waits
# were chosen on such a machine, where the program shows its page half a second after it was
# started. A runner of the workflow needs many times that, most of all the first time it starts
# the system WebView, so a script takes the factor from its -Patience parameter (Set-Patience).
#
# The factor is not kept under the name of that parameter. This file is read into the scope of
# the script that uses it, where a variable of the script's scope and a parameter of the script
# are one and the same: until step 2 of Phase 5B the line below was `$script:Patience = 1.0`, and
# reading this file put the script's -Patience back to 1 before the script had looked at it.
# Every run waited as on a developer's machine, whatever it was told. No name of this file's
# scope may be the name of a parameter of a script that reads it; the smoke test checks that
# the patience it was given is in force.
$script:PatienceFactor = 1.0

function Set-Patience {
    param([Parameter(Mandatory)][double]$Factor)
    if ($Factor -lt 1 -or $Factor -gt 60) {
        throw "-Patience is a number from 1 to 60: how many times as long every wait may last."
    }
    $script:PatienceFactor = $Factor
}

# A number of milliseconds as this run waits them: that many times the patience of the run.
function Get-Patient {
    param([Parameter(Mandatory)][int]$Milliseconds)
    return [int][Math]::Ceiling($Milliseconds * $script:PatienceFactor)
}

# Adds the check that the patience a script was started with is the patience its waits have.
# `Bound` is the script's $PSBoundParameters: what it was told on its command line, which no
# assignment to a variable changes.
function Add-PatienceCheck {
    param(
        [Parameter(Mandatory)]$List,
        [Parameter(Mandatory)]$Bound
    )
    $told = 1.0
    if ($Bound.ContainsKey("Patience")) {
        $told = [double]$Bound["Patience"]
    }
    $second = Get-Patient 1000
    Add-Check $List "the patience this run was told is the patience its waits have" (
        $second -eq [int][Math]::Ceiling(1000 * $told)) "told: $told; a wait of one second lasts up to $second ms"
}

# Repeats a check until it returns something, or the time runs out. Returns the result or $null.
# The time is the one given times the patience of the run.
function Wait-Until {
    param(
        [Parameter(Mandatory)][scriptblock]$Condition,
        [int]$TimeoutMilliseconds = 10000,
        [int]$IntervalMilliseconds = 50
    )
    $limit = Get-Patient $TimeoutMilliseconds
    $watch = [Diagnostics.Stopwatch]::StartNew()
    while ($true) {
        $result = & $Condition
        if ($result) {
            return $result
        }
        if ($watch.ElapsedMilliseconds -ge $limit) {
            return $null
        }
        Start-Sleep -Milliseconds $IntervalMilliseconds
    }
}

# The program's main window as a UI Automation element, or $null if it has none.
function Get-MainWindow {
    param([Parameter(Mandatory)][int]$ProcessId)
    $automation = [System.Windows.Automation.AutomationElement]
    $ofProcess = New-Object System.Windows.Automation.PropertyCondition($automation::ProcessIdProperty, $ProcessId)
    $windows = $automation::RootElement.FindAll([System.Windows.Automation.TreeScope]::Children, $ofProcess)
    foreach ($window in $windows) {
        if ($window.Current.ClassName -eq $script:MainWindowClass) {
            return $window
        }
    }
    return $null
}

function Wait-MainWindow {
    param(
        [Parameter(Mandatory)][int]$ProcessId,
        [int]$TimeoutMilliseconds = 20000
    )
    return Wait-Until -TimeoutMilliseconds $TimeoutMilliseconds -Condition { Get-MainWindow -ProcessId $ProcessId }
}

# Every element of the page inside a window. The title bar and its buttons are not part of it.
function Get-PageElements {
    param([Parameter(Mandatory)]$Window)
    $documentType = [System.Windows.Automation.ControlType]::Document
    $isDocument = New-Object System.Windows.Automation.PropertyCondition(
        [System.Windows.Automation.AutomationElement]::ControlTypeProperty, $documentType)
    $document = $Window.FindFirst([System.Windows.Automation.TreeScope]::Descendants, $isDocument)
    if ($null -eq $document) {
        return @()
    }
    $all = [System.Windows.Automation.Condition]::TrueCondition
    return @($document.FindAll([System.Windows.Automation.TreeScope]::Descendants, $all))
}

# The texts of the page: the name of every element that has one. An element that went away
# while the page was being read, as happens while a dialog closes, has none.
function Get-PageTexts {
    param([Parameter(Mandatory)]$Window)
    $texts = New-Object System.Collections.Generic.List[string]
    foreach ($element in (Get-PageElements -Window $Window)) {
        $name = $null
        try {
            $name = $element.Current.Name
        } catch {
            continue
        }
        if ($name) {
            $texts.Add($name)
        }
    }
    return $texts.ToArray()
}

# The text the page shows right after a label, in the order of the document: the value cell
# of a row of a table whose first cell is the label (the monitor's table of the Resources page,
# Phase 10, subphase 10A). $null where the label is not on the page or nothing follows it.
function Get-PageTextAfter {
    param(
        [Parameter(Mandatory)]$Window,
        [Parameter(Mandatory)][string]$Label
    )
    try {
        $texts = @(Get-PageTexts -Window $Window)
    } catch {
        return $null
    }
    for ($i = 0; $i -lt $texts.Count - 1; $i++) {
        if ($texts[$i] -eq $Label) {
            return $texts[$i + 1]
        }
    }
    return $null
}

# Opens or closes a fold of the page (a `details` element, whose `summary` is the name), the
# way a screen reader does: by the pattern that expands and collapses where the WebView offers
# it, by "activate" otherwise, and with the keys as a last resort.
function Invoke-PageDisclosure {
    param(
        [Parameter(Mandatory)]$Window,
        [Parameter(Mandatory)][string]$Name
    )
    $fold = Wait-Until -TimeoutMilliseconds 10000 -IntervalMilliseconds 100 -Condition {
        Find-PageElement -Window $Window -Name $Name
    }
    if ($null -eq $fold) {
        throw "The window has no fold named '$Name'."
    }
    $expandCollapse = $null
    try {
        $expandCollapse = $fold.GetCurrentPattern([System.Windows.Automation.ExpandCollapsePattern]::Pattern)
    } catch {
        $expandCollapse = $null
    }
    if ($null -ne $expandCollapse) {
        if ($expandCollapse.Current.ExpandCollapseState -eq [System.Windows.Automation.ExpandCollapseState]::Expanded) {
            $expandCollapse.Collapse()
        } else {
            $expandCollapse.Expand()
        }
        return
    }
    try {
        $fold.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
        return
    } catch {
        # No "activate" either: the keys.
    }
    Add-Type -AssemblyName System.Windows.Forms
    Invoke-HoldingTheKeys -Element $fold -Action {
        [System.Windows.Forms.SendKeys]::SendWait(" ")
    }
}

# UI Automation returns a live tree. An element can disappear after FindAll, or
# its provider can return a missing control type. Read the name and type once.
# Never treat a missing type as a match for a requested kind.
function Get-PageIdentity {
    param([AllowNull()]$Element)
    if ($null -eq $Element) { return $null }
    try {
        $current = $Element.Current
        if ($null -eq $current) { return $null }
        if ($null -eq $current.PSObject.Properties['ControlType']) { return $null }
        $type = $current.ControlType
        if ($type -isnot [System.Windows.Automation.ControlType]) { return $null }
        $kindName = $type.ProgrammaticName
        if (-not $kindName) { return $null }
        return [pscustomobject]@{
            Kind = $kindName -replace '^ControlType\.', ''
            Name = [string]$current.Name
        }
    } catch [System.Windows.Automation.ElementNotAvailableException] {
        return $null
    } catch [System.Runtime.InteropServices.COMException] {
        return $null
    }
}

# The first element of the page with this name and, if given, this kind (Button, RadioButton, ...).
function Find-PageElement {
    param(
        [Parameter(Mandatory)]$Window,
        [Parameter(Mandatory)][string]$Name,
        [string]$Kind
    )
    foreach ($element in (Get-PageElements -Window $Window)) {
        $identity = Get-PageIdentity -Element $element
        if ($null -ne $identity -and $identity.Name -eq $Name -and (-not $Kind -or $identity.Kind -eq $Kind)) {
            return $element
        }
    }
    return $null
}

function Wait-PageElement {
    param(
        [Parameter(Mandatory)]$Window,
        [Parameter(Mandatory)][string]$Name,
        [string]$Kind,
        [int]$TimeoutMilliseconds = 10000
    )
    return Wait-Until -TimeoutMilliseconds $TimeoutMilliseconds -IntervalMilliseconds 100 -Condition {
        Find-PageElement -Window $Window -Name $Name -Kind $Kind
    }
}

# Waits until the page shows a text that matches a pattern, and returns the first that does, or
# $null if none comes. A page that cannot be read at the moment, because it is being loaded or
# its window is on its way back, is read again.
function Wait-PageText {
    param(
        [Parameter(Mandatory)]$Window,
        [Parameter(Mandatory)][string]$Pattern,
        [int]$TimeoutMilliseconds = 10000
    )
    return Wait-Until -TimeoutMilliseconds $TimeoutMilliseconds -IntervalMilliseconds 100 -Condition {
        try {
            Get-PageTexts -Window $Window | Where-Object { $_ -match $Pattern } | Select-Object -First 1
        } catch {
            $null
        }
    }
}

# The first element of the page that has this name in the document, or $null. The page gives
# such names to what a script has to find whatever it says: the list of the downloads and its
# rows.
function Find-PageElementById {
    param(
        [Parameter(Mandatory)]$Window,
        [Parameter(Mandatory)][string]$Id
    )
    $condition = New-Object System.Windows.Automation.PropertyCondition(
        [System.Windows.Automation.AutomationElement]::AutomationIdProperty, $Id)
    return $Window.FindFirst([System.Windows.Automation.TreeScope]::Descendants, $condition)
}

# The first button of the page whose name matches a pattern, or $null. The buttons of the groups
# beside the list carry their counts in their names: "Paused 12".
function Find-PageButtonLike {
    param(
        [Parameter(Mandatory)]$Window,
        [Parameter(Mandatory)][string]$Pattern
    )
    foreach ($element in (Get-PageElements -Window $Window)) {
        $identity = Get-PageIdentity -Element $element
        if ($null -ne $identity -and $identity.Kind -eq "Button" -and $identity.Name -match $Pattern) {
            return $element
        }
    }
    return $null
}

# Presses the first button whose name matches a pattern, the way a screen reader's "activate" does.
function Invoke-PageButtonLike {
    param(
        [Parameter(Mandatory)]$Window,
        [Parameter(Mandatory)][string]$Pattern
    )
    $button = Wait-Until -TimeoutMilliseconds 10000 -IntervalMilliseconds 100 -Condition {
        Find-PageButtonLike -Window $Window -Pattern $Pattern
    }
    if ($null -eq $button) {
        throw "The window has no button whose name matches '$Pattern'."
    }
    $button.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
}

# What has the keys at this moment: the field or the button that whoever sits at the machine
# types into, in whichever window it is. Nothing, if the system does not say.
function Get-HolderOfTheKeys {
    try {
        return [System.Windows.Automation.AutomationElement]::FocusedElement
    } catch {
        # A window that went away while it was being asked: there is nothing to name.
        return $null
    }
}

# Gives the keys back to what had them, and says whether the system took that. A script that
# had to take the keys for a check returns them with this, so that whoever sits at the machine
# goes on typing where they were.
function Set-HolderOfTheKeys {
    param($Holder)
    if ($null -eq $Holder) {
        return $false
    }
    try {
        $Holder.SetFocus()
        return $true
    } catch {
        return $false
    }
}

# While a script holds the keys in the window on purpose (Invoke-HoldingTheKeys), nothing
# gives them back in between.
$script:KeysAreHeld = $false

# Does to the page what makes its window take the keys, and gives the keys back to what had
# them. The system WebView gives a field the focus when its text is set, and a list when it is
# scrolled; on a machine somebody works at, every key that person presses would go to this
# window from then on.
function Invoke-AndReturnTheKeys {
    param([Parameter(Mandatory)][scriptblock]$Action)
    if ($script:KeysAreHeld) {
        & $Action
        return
    }
    $before = Get-HolderOfTheKeys
    try {
        & $Action
    } finally {
        $null = Set-HolderOfTheKeys -Holder $before
    }
}

# Gives an element of the page the keys for as long as a block runs, and then gives them back
# to what had them before. Nothing the block calls returns them in between. It is for what a
# page may do only while its window has the keys, as writing to the clipboard is; the block is
# kept as short as that takes. What the block returns is handed on.
function Invoke-HoldingTheKeys {
    param(
        [Parameter(Mandatory)]$Element,
        [Parameter(Mandatory)][scriptblock]$Action
    )
    $before = Get-HolderOfTheKeys
    $script:KeysAreHeld = $true
    try {
        $Element.SetFocus()
        & $Action
    } finally {
        $script:KeysAreHeld = $false
        $null = Set-HolderOfTheKeys -Holder $before
    }
}

# Puts a text into a field of the page, as a screen reader's "set value" does. The page hears of
# it as it hears of typing.
function Set-PageFieldText {
    param(
        [Parameter(Mandatory)]$Window,
        [Parameter(Mandatory)][string]$Name,
        [Parameter(Mandatory)][AllowEmptyString()][string]$Text
    )
    $field = Wait-PageElement -Window $Window -Name $Name -Kind "Edit"
    if ($null -eq $field) {
        throw "The window has no field named '$Name'."
    }
    Invoke-AndReturnTheKeys {
        $field.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern).SetValue($Text)
    }
}

# Puts a number into a field for numbers of the page (`<input type="number">`, a spinner to UI
# Automation), as a screen reader sets it. The page hears of it as it hears of typing.
function Set-PageNumber {
    param(
        [Parameter(Mandatory)]$Window,
        [Parameter(Mandatory)][string]$Name,
        [Parameter(Mandatory)][double]$Number
    )
    $field = Wait-PageElement -Window $Window -Name $Name -Kind "Spinner"
    if ($null -eq $field) {
        throw "The window has no field for a number named '$Name'."
    }
    Invoke-AndReturnTheKeys {
        $value = $null
        if ($field.TryGetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern, [ref]$value)) {
            $value.SetValue([string]$Number)
        } else {
            $field.GetCurrentPattern([System.Windows.Automation.RangeValuePattern]::Pattern).SetValue($Number)
        }
    }
}

# What a field for numbers of the page holds, or $null where the page shows no such field.
function Get-PageNumber {
    param(
        [Parameter(Mandatory)]$Window,
        [Parameter(Mandatory)][string]$Name
    )
    $field = Find-PageElement -Window $Window -Name $Name -Kind "Spinner"
    if ($null -eq $field) {
        return $null
    }
    return [double]$field.GetCurrentPattern([System.Windows.Automation.RangeValuePattern]::Pattern).Current.Value
}

# What a field of the page holds, as a screen reader is told. $null where the page shows no
# field of that name, and where the field does not say what it holds.
function Get-PageFieldText {
    param(
        [Parameter(Mandatory)]$Window,
        [Parameter(Mandatory)][string]$Name
    )
    try {
        $field = Find-PageElement -Window $Window -Name $Name -Kind "Edit"
        if ($null -eq $field) {
            return $null
        }
        return "$($field.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern).Current.Value)"
    } catch {
        return $null
    }
}

# Gives a field of the page the keys, as a screen reader's "set focus" does, and gives them
# back to what had them. The field that had the keys in the page is left by it, which is what
# some fields wait for.
function Set-PageFieldFocus {
    param(
        [Parameter(Mandatory)]$Window,
        [Parameter(Mandatory)][string]$Name
    )
    $field = Wait-PageElement -Window $Window -Name $Name -Kind "Edit"
    if ($null -eq $field) {
        throw "The window has no field named '$Name'."
    }
    Invoke-AndReturnTheKeys {
        $field.SetFocus()
    }
}

# Opens a part of the page that is folded away behind a line with a name, as a screen reader's
# "expand" does, and waits until the line says that it is open. A part that is open is left so.
function Open-PageFold {
    param(
        [Parameter(Mandatory)]$Window,
        [Parameter(Mandatory)][string]$Name
    )
    $fold = Wait-PageElement -Window $Window -Name $Name -Kind "Button"
    if ($null -eq $fold) {
        throw "The window has nothing folded away that is named '$Name'."
    }
    $pattern = $fold.GetCurrentPattern([System.Windows.Automation.ExpandCollapsePattern]::Pattern)
    if ("$($pattern.Current.ExpandCollapseState)" -ne "Expanded") {
        Invoke-AndReturnTheKeys {
            $pattern.Expand()
        }
    }
    $open = Wait-Until -TimeoutMilliseconds 5000 -IntervalMilliseconds 100 -Condition {
        try {
            "$($fold.GetCurrentPattern([System.Windows.Automation.ExpandCollapsePattern]::Pattern).Current.ExpandCollapseState)" -eq "Expanded"
        } catch {
            $false
        }
    }
    if (-not $open) {
        throw "'$Name' was opened and never said so."
    }
}

# --- The list of the downloads ------------------------------------------------------------------
#
# The page shows the downloads as a grid (apps\desktop\src\list). Only the rows that are on
# screen and a few beside them are in the document, whatever the list holds; each carries its
# place among all rows in its name in the document, `downloads-row-<place>`, counted from 0.

$script:ListGridId = "downloads-grid"
$script:ListRowOnItsWay = "Reading this row."

# The table of the downloads, or $null while the page shows none.
function Get-ListGrid {
    param([Parameter(Mandatory)]$Window)
    return Find-PageElementById -Window $Window -Id $script:ListGridId
}

# How many rows the list says it has, the row of its heads not counted: what a screen reader is
# told, whatever part of the list is in the document. -1 while the page shows no list.
function Get-ListRowCount {
    param([Parameter(Mandatory)]$Window)
    try {
        $grid = Get-ListGrid -Window $Window
        if ($null -eq $grid) {
            return -1
        }
        $pattern = $grid.GetCurrentPattern([System.Windows.Automation.GridPattern]::Pattern)
        return [int]$pattern.Current.RowCount - 1
    } catch {
        # The list was being drawn again while it was asked.
        return -1
    }
}

# What a row says: its cells one after the other, each read afresh, with a space between them
# and no cell that says nothing. That is the text the WebView makes the name of the row from,
# and the name is not what is read. On a runner of the workflow (WebView2 131.0.2903.86) the
# name of a row stayed as it was after the cell of its state had changed, for as long as the
# window was open, while the cells themselves said the new state, and the name came up to date
# only once the page had been read in other ways; the development machine's WebView2 (159) did
# not do that (docs/roadmap.md, D96). A row of no cells, which there is none, says its name.
function Get-ListRowText {
    param([Parameter(Mandatory)]$Row)
    $request = New-Object System.Windows.Automation.CacheRequest
    $request.Add([System.Windows.Automation.AutomationElement]::NameProperty)
    $request.Push()
    try {
        $cells = $Row.FindAll(
            [System.Windows.Automation.TreeScope]::Children,
            [System.Windows.Automation.Condition]::TrueCondition)
    } finally {
        $request.Pop()
    }
    $said = New-Object System.Collections.Generic.List[string]
    foreach ($cell in $cells) {
        $text = ("$($cell.Cached.Name)" -replace "\s+", " ").Trim()
        if ($text) {
            $said.Add($text)
        }
    }
    if ($said.Count -eq 0) {
        return ("$($Row.Current.Name)" -replace "\s+", " ").Trim()
    }
    return ($said -join " ")
}

# The rows of the list that are in the document, in their order: each with its place among all
# rows, counted from 0, and what it says, its cells one after the other. The rows are found in
# one request, however many there are, and the cells of each in one more.
function Get-ListRows {
    param([Parameter(Mandatory)]$Window)
    $rows = New-Object System.Collections.Generic.List[object]
    $grid = Get-ListGrid -Window $Window
    if ($null -eq $grid) {
        return $rows.ToArray()
    }
    $request = New-Object System.Windows.Automation.CacheRequest
    $request.Add([System.Windows.Automation.AutomationElement]::AutomationIdProperty)
    $request.Push()
    try {
        $found = $grid.FindAll(
            [System.Windows.Automation.TreeScope]::Descendants,
            [System.Windows.Automation.Condition]::TrueCondition)
    } finally {
        $request.Pop()
    }
    foreach ($element in $found) {
        if ("$($element.Cached.AutomationId)" -match '^downloads-row-(\d+)$') {
            $rows.Add([pscustomobject]@{
                    Position = [int]$Matches[1]
                    Text     = Get-ListRowText -Row $element
                })
        }
    }
    return @($rows | Sort-Object Position)
}

# What the row at a place says, once it is in the document and has been read, and matches the
# pattern if one is given. $null if that does not happen in time.
function Wait-ListRow {
    param(
        [Parameter(Mandatory)]$Window,
        [Parameter(Mandatory)][int]$Position,
        [string]$Pattern = "",
        [int]$TimeoutMilliseconds = 10000
    )
    return Wait-Until -TimeoutMilliseconds $TimeoutMilliseconds -IntervalMilliseconds 100 -Condition {
        try {
            $row = Find-PageElementById -Window $Window -Id "downloads-row-$Position"
            if ($null -ne $row) {
                $text = Get-ListRowText -Row $row
                if ($text -and $text -ne $script:ListRowOnItsWay -and ($Pattern -eq "" -or $text -match $Pattern)) {
                    $text
                }
            }
        } catch {
            # The row went out of the document while it was being read.
        }
    }
}

# Scrolls the list to a part of its length, from 0, its first row, to 100, its last, as a screen
# reader's scroll command does.
function Set-ListScroll {
    param(
        [Parameter(Mandatory)]$Window,
        [Parameter(Mandatory)][ValidateRange(0, 100)][double]$Percent
    )
    $grid = Get-ListGrid -Window $Window
    if ($null -eq $grid) {
        throw "The page shows no list of downloads."
    }
    Invoke-AndReturnTheKeys {
        $pattern = $grid.GetCurrentPattern([System.Windows.Automation.ScrollPattern]::Pattern)
        $pattern.SetScrollPercent([System.Windows.Automation.ScrollPattern]::NoScroll, $Percent)
    }
}

# The rows of the list that are in the document, once `Holds` says of them that they are what
# is waited for: a block that is handed the rows and answers yes or no. Nothing, if they are not
# so in time. A list that is being read again is looked at again.
function Wait-ListRows {
    param(
        [Parameter(Mandatory)]$Window,
        [Parameter(Mandatory)][scriptblock]$Holds,
        [int]$TimeoutMilliseconds = 10000
    )
    $waitedFor = Wait-Until -TimeoutMilliseconds $TimeoutMilliseconds -IntervalMilliseconds 100 -Condition {
        try {
            $inDocument = @(Get-ListRows -Window $Window)
            if ($inDocument.Count -gt 0 -and (& $Holds $inDocument)) {
                # One object, so that a single row is handed on as a list of one.
                [pscustomobject]@{ Rows = $inDocument }
            }
        } catch {
            # The list was being drawn again while it was read.
        }
    }
    if ($null -eq $waitedFor) {
        return @()
    }
    return $waitedFor.Rows
}

# How the head of a column says the list is sorted by it, as a screen reader is told:
# "ascending", "descending", or nothing where the list is not sorted by that column. The column
# is named as the protocol names it: name, size, state. $null while the page shows no such head.
function Get-ListHeadSort {
    param(
        [Parameter(Mandatory)]$Window,
        [Parameter(Mandatory)][string]$Column
    )
    try {
        $head = Find-PageElementById -Window $Window -Id "downloads-head-$Column"
        if ($null -eq $head) {
            return $null
        }
        return "$($head.Current.ItemStatus)"
    } catch {
        # The list was being drawn again while its head was asked.
        return $null
    }
}

# Presses the head of a column, which has the list sorted by it. The head of a column the list
# cannot be sorted by is no button, and pressing it is refused.
function Invoke-ListHead {
    param(
        [Parameter(Mandatory)]$Window,
        [Parameter(Mandatory)][string]$Column
    )
    $head = Wait-Until -TimeoutMilliseconds 10000 -IntervalMilliseconds 100 -Condition {
        Find-PageElementById -Window $Window -Id "downloads-head-$Column"
    }
    if ($null -eq $head) {
        throw "The list has no column '$Column'."
    }
    $isButton = New-Object System.Windows.Automation.PropertyCondition(
        [System.Windows.Automation.AutomationElement]::ControlTypeProperty,
        [System.Windows.Automation.ControlType]::Button)
    $button = $head.FindFirst([System.Windows.Automation.TreeScope]::Descendants, $isButton)
    if ($null -eq $button) {
        throw "The list cannot be sorted by its column '$Column': the head of that column is no button."
    }
    Invoke-AndReturnTheKeys {
        $button.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
    }
}

# --- The commands for the downloads -------------------------------------------------------------
#
# Above the list stand the commands for what is selected (apps\desktop\src\list). A script
# selects a row as a screen reader selects it and presses a command as a screen reader presses
# a button; what a command that is not offered says of itself is what it tells whoever asks it.
# Each of these can make the window take the keys, so what had them before gets them back.

# Whether the row at a place of the list says that it is selected.
function Test-ListRowSelected {
    param(
        [Parameter(Mandatory)]$Window,
        [Parameter(Mandatory)][int]$Position
    )
    try {
        $row = Find-PageElementById -Window $Window -Id "downloads-row-$Position"
        if ($null -eq $row) {
            return $false
        }
        $asItem = $row.GetCurrentPattern([System.Windows.Automation.SelectionItemPattern]::Pattern)
        return [bool]$asItem.Current.IsSelected
    } catch {
        # The row was being drawn again while it was asked.
        return $false
    }
}

# Selects the row at a place of the list, and no other, as a screen reader's "select" does, and
# waits until the row says that it is selected. Rows are selected one at a time in this way: the
# page takes a screen reader's "add to the selection" for the same, and has a button that
# selects everything it lists.
function Select-ListRow {
    param(
        [Parameter(Mandatory)]$Window,
        [Parameter(Mandatory)][int]$Position
    )
    $why = "it never said that it is selected"
    foreach ($attempt in 1..3) {
        $row = Wait-Until -TimeoutMilliseconds 10000 -IntervalMilliseconds 100 -Condition {
            Find-PageElementById -Window $Window -Id "downloads-row-$Position"
        }
        if ($null -eq $row) {
            throw "The list has no row at the place $Position in the document."
        }
        try {
            Invoke-AndReturnTheKeys {
                $row.GetCurrentPattern([System.Windows.Automation.SelectionItemPattern]::Pattern).Select()
            }
        } catch {
            # The row was drawn again while it was being selected: it is looked for once more.
            $why = "$_"
            continue
        }
        $saysSo = Wait-Until -TimeoutMilliseconds 3000 -IntervalMilliseconds 100 -Condition {
            Test-ListRowSelected -Window $Window -Position $Position
        }
        if ($saysSo) {
            return
        }
    }
    throw "The row at the place $Position could not be selected: $why."
}

# The commands of a toolbar, or of a menu that is open, in their order: what each is called,
# whether it is offered, and what it says of itself where it is not, which is why. `Kind` is
# ToolBar or Menu, and `Name` what that toolbar or menu is called. None while the page shows no
# such thing.
function Get-PageCommands {
    param(
        [Parameter(Mandatory)]$Window,
        [Parameter(Mandatory)][ValidateSet("ToolBar", "Menu")][string]$Kind,
        [Parameter(Mandatory)][string]$Name
    )
    $commands = New-Object System.Collections.Generic.List[object]
    $automation = [System.Windows.Automation.AutomationElement]
    $ofThatKind = New-Object System.Windows.Automation.PropertyCondition(
        $automation::ControlTypeProperty, [System.Windows.Automation.ControlType]::$Kind)
    $calledSo = New-Object System.Windows.Automation.PropertyCondition($automation::NameProperty, $Name)
    $both = New-Object System.Windows.Automation.AndCondition($ofThatKind, $calledSo)
    try {
        $holder = $Window.FindFirst([System.Windows.Automation.TreeScope]::Descendants, $both)
        if ($null -eq $holder) {
            return $commands.ToArray()
        }
        $inside = $holder.FindAll(
            [System.Windows.Automation.TreeScope]::Descendants,
            [System.Windows.Automation.Condition]::TrueCondition)
        foreach ($element in $inside) {
            $identity = Get-PageIdentity -Element $element
            if ($null -eq $identity) { continue }
            $kindOfElement = $identity.Kind
            if ($kindOfElement -eq "Button" -or $kindOfElement -eq "MenuItem") {
                $commands.Add([pscustomobject]@{
                        Name    = $identity.Name
                        Offered = [bool]$element.Current.IsEnabled
                        Why     = "$($element.Current.HelpText)"
                    })
            }
        }
    } catch {
        # The page was being drawn again while it was read: what was read so far is not handed on.
        return @()
    }
    return $commands.ToArray()
}

# Whether commands, as Get-PageCommands returns them, say of themselves what is expected.
# `Expected` names commands: with an empty text one that is offered, and with the reason it
# gives one that is not.
function Test-PageCommands {
    param(
        [object[]]$Commands = @(),
        [Parameter(Mandatory)][hashtable]$Expected
    )
    foreach ($name in $Expected.Keys) {
        $command = @($Commands | Where-Object { $_.Name -eq $name }) | Select-Object -First 1
        if ($null -eq $command) {
            return $false
        }
        $why = "$($Expected[$name])"
        if ($why -eq "") {
            if (-not $command.Offered) {
                return $false
            }
        } elseif ($command.Offered -or $command.Why -ne $why) {
            return $false
        }
    }
    return $true
}

# Commands in a line, as a check says what it saw: each with whether it is offered, and why
# not. Commands that follow each other and say the same of themselves are named together.
function Get-PageCommandsSaid {
    param([object[]]$Commands = @())
    if ($Commands.Count -eq 0) {
        return "no command is shown"
    }
    $said = New-Object System.Collections.Generic.List[string]
    $names = New-Object System.Collections.Generic.List[string]
    $saysOfItself = $null
    foreach ($command in $Commands) {
        $thisOne = "offered"
        if (-not $command.Offered) {
            $thisOne = "not offered ('$($command.Why)')"
        }
        if ($names.Count -gt 0 -and $thisOne -ne $saysOfItself) {
            $said.Add("$($names -join ', '): $saysOfItself")
            $names.Clear()
        }
        $names.Add("$($command.Name)")
        $saysOfItself = $thisOne
    }
    $said.Add("$($names -join ', '): $saysOfItself")
    return $said -join "; "
}

# The commands of a toolbar or of an open menu, once they say of themselves what is expected
# (see Test-PageCommands), or as they are when the time is over. `Held` says which of the two.
function Wait-PageCommands {
    param(
        [Parameter(Mandatory)]$Window,
        [Parameter(Mandatory)][ValidateSet("ToolBar", "Menu")][string]$Kind,
        [Parameter(Mandatory)][string]$Name,
        [Parameter(Mandatory)][hashtable]$Expected,
        [int]$TimeoutMilliseconds = 5000
    )
    $asExpected = Wait-Until -TimeoutMilliseconds $TimeoutMilliseconds -IntervalMilliseconds 100 -Condition {
        $shownNow = @(Get-PageCommands -Window $Window -Kind $Kind -Name $Name)
        if (Test-PageCommands -Commands $shownNow -Expected $Expected) {
            # One object, so that a single command is handed on as a list of one.
            [pscustomobject]@{ Commands = $shownNow }
        }
    }
    if ($null -ne $asExpected) {
        return [pscustomobject]@{ Held = $true; Said = (Get-PageCommandsSaid -Commands $asExpected.Commands) }
    }
    $atLast = @(Get-PageCommands -Window $Window -Kind $Kind -Name $Name)
    return [pscustomobject]@{ Held = $false; Said = (Get-PageCommandsSaid -Commands $atLast) }
}

# Presses a button the way a screen reader's "activate" does, and gives the keys back to what
# had them: the page gives a button that is pressed the focus, and a question it asks too.
function Invoke-PageCommand {
    param(
        [Parameter(Mandatory)]$Window,
        [Parameter(Mandatory)][string]$Name
    )
    Invoke-AndReturnTheKeys {
        Invoke-PageButton -Window $Window -Name $Name
    }
}

# Opens the menu behind a button of the page, as a screen reader's "expand" does, and waits
# until the menu is there. Such a button is not pressed like the others: it says of itself that
# it opens something, and whether that is open.
function Open-PageMenu {
    param(
        [Parameter(Mandatory)]$Window,
        [Parameter(Mandatory)][string]$Button,
        [Parameter(Mandatory)][string]$Menu
    )
    $opens = Wait-PageElement -Window $Window -Name $Button -Kind "Button"
    if ($null -eq $opens) {
        throw "The window has no button named '$Button'."
    }
    Invoke-AndReturnTheKeys {
        $opens.GetCurrentPattern([System.Windows.Automation.ExpandCollapsePattern]::Pattern).Expand()
    }
    $shown = Wait-PageElement -Window $Window -Name $Menu -Kind "Menu" -TimeoutMilliseconds 5000
    if ($null -eq $shown) {
        throw "The button '$Button' was told to open its menu, and no menu named '$Menu' came."
    }
}

# Whether the button of a menu says that its menu is open, as a screen reader is told.
function Test-PageMenuOpen {
    param(
        [Parameter(Mandatory)]$Window,
        [Parameter(Mandatory)][string]$Button
    )
    try {
        $opens = Find-PageElement -Window $Window -Name $Button -Kind "Button"
        if ($null -eq $opens) {
            return $false
        }
        $state = $opens.GetCurrentPattern([System.Windows.Automation.ExpandCollapsePattern]::Pattern).Current.ExpandCollapseState
        return "$state" -eq "Expanded"
    } catch {
        return $false
    }
}

# Closes the menu behind a button again, as a screen reader's "collapse" does. Says whether the
# menu went and its button says so.
function Close-PageMenu {
    param(
        [Parameter(Mandatory)]$Window,
        [Parameter(Mandatory)][string]$Button,
        [Parameter(Mandatory)][string]$Menu
    )
    $opens = Find-PageElement -Window $Window -Name $Button -Kind "Button"
    if ($null -eq $opens) {
        throw "The window has no button named '$Button'."
    }
    Invoke-AndReturnTheKeys {
        $opens.GetCurrentPattern([System.Windows.Automation.ExpandCollapsePattern]::Pattern).Collapse()
    }
    $gone = Wait-Until -TimeoutMilliseconds 5000 -IntervalMilliseconds 100 -Condition {
        ($null -eq (Find-PageElement -Window $Window -Name $Menu -Kind "Menu")) -and
        -not (Test-PageMenuOpen -Window $Window -Button $Button)
    }
    return [bool]$gone
}

# Presses a line of a menu that is open, the way a screen reader's "activate" does.
function Invoke-PageMenuItem {
    param(
        [Parameter(Mandatory)]$Window,
        [Parameter(Mandatory)][string]$Name
    )
    $item = Wait-PageElement -Window $Window -Name $Name -Kind "MenuItem"
    if ($null -eq $item) {
        throw "No menu of the window has a line named '$Name'."
    }
    Invoke-AndReturnTheKeys {
        $item.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
    }
}

# --- Within one group of the page (Phase 6, subphase 6F) ------------------------------------
# The pages of the queues, the schedules and the categories hold one form for each record, and
# the forms have fields and buttons of the same names: every queue has a "Stop" or a "Start",
# every form a "Name". A form is a group of the page, named as its heading is, and what is in
# it is found within it.

# The group of the page with this name, or $null.
function Find-PageGroup {
    param(
        [Parameter(Mandatory)]$Window,
        [Parameter(Mandatory)][string]$Group
    )
    return Find-PageElement -Window $Window -Name $Group -Kind "Group"
}

# The first element within a group of the page with this name and, if given, this kind.
function Find-GroupElement {
    param(
        [Parameter(Mandatory)]$Window,
        [Parameter(Mandatory)][string]$Group,
        [Parameter(Mandatory)][string]$Name,
        [string]$Kind
    )
    $within = Find-PageGroup -Window $Window -Group $Group
    if ($null -eq $within) {
        return $null
    }
    $all = [System.Windows.Automation.Condition]::TrueCondition
    foreach ($element in @($within.FindAll([System.Windows.Automation.TreeScope]::Descendants, $all))) {
        $identity = Get-PageIdentity -Element $element
        if ($null -ne $identity -and $identity.Name -eq $Name -and (-not $Kind -or $identity.Kind -eq $Kind)) {
            return $element
        }
    }
    return $null
}

function Wait-GroupElement {
    param(
        [Parameter(Mandatory)]$Window,
        [Parameter(Mandatory)][string]$Group,
        [Parameter(Mandatory)][string]$Name,
        [string]$Kind,
        [int]$TimeoutMilliseconds = 10000
    )
    return Wait-Until -TimeoutMilliseconds $TimeoutMilliseconds -IntervalMilliseconds 100 -Condition {
        Find-GroupElement -Window $Window -Group $Group -Name $Name -Kind $Kind
    }
}

# The texts within a group of the page: the name of every element in it that has one.
function Get-GroupTexts {
    param(
        [Parameter(Mandatory)]$Window,
        [Parameter(Mandatory)][string]$Group
    )
    $texts = New-Object System.Collections.Generic.List[string]
    $within = Find-PageGroup -Window $Window -Group $Group
    if ($null -eq $within) {
        return $texts.ToArray()
    }
    $all = [System.Windows.Automation.Condition]::TrueCondition
    foreach ($element in @($within.FindAll([System.Windows.Automation.TreeScope]::Descendants, $all))) {
        $name = $null
        try {
            $name = $element.Current.Name
        } catch {
            continue
        }
        if ($name) {
            $texts.Add($name)
        }
    }
    return $texts.ToArray()
}

# Waits until a group of the page shows a text that matches a pattern, and returns the first
# that does, or $null if none comes.
function Wait-GroupText {
    param(
        [Parameter(Mandatory)]$Window,
        [Parameter(Mandatory)][string]$Group,
        [Parameter(Mandatory)][string]$Pattern,
        [int]$TimeoutMilliseconds = 10000
    )
    return Wait-Until -TimeoutMilliseconds $TimeoutMilliseconds -IntervalMilliseconds 100 -Condition {
        try {
            Get-GroupTexts -Window $Window -Group $Group | Where-Object { $_ -match $Pattern } | Select-Object -First 1
        } catch {
            $null
        }
    }
}

# Presses a button within a group of the page, the way a screen reader's "activate" does.
function Invoke-GroupButton {
    param(
        [Parameter(Mandatory)]$Window,
        [Parameter(Mandatory)][string]$Group,
        [Parameter(Mandatory)][string]$Name
    )
    $button = Wait-GroupElement -Window $Window -Group $Group -Name $Name -Kind "Button"
    if ($null -eq $button) {
        throw "The group '$Group' of the page has no button named '$Name'."
    }
    Invoke-AndReturnTheKeys {
        $button.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
    }
}

# Puts a text into a field within a group of the page, as a screen reader sets it.
function Set-GroupFieldText {
    param(
        [Parameter(Mandatory)]$Window,
        [Parameter(Mandatory)][string]$Group,
        [Parameter(Mandatory)][string]$Name,
        [Parameter(Mandatory)][AllowEmptyString()][string]$Text
    )
    $field = Wait-GroupElement -Window $Window -Group $Group -Name $Name -Kind "Edit"
    if ($null -eq $field) {
        throw "The group '$Group' of the page has no field named '$Name'."
    }
    Invoke-AndReturnTheKeys {
        $field.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern).SetValue($Text)
    }
}

# What a field within a group of the page holds, or $null where there is no such field.
function Get-GroupFieldText {
    param(
        [Parameter(Mandatory)]$Window,
        [Parameter(Mandatory)][string]$Group,
        [Parameter(Mandatory)][string]$Name
    )
    try {
        $field = Find-GroupElement -Window $Window -Group $Group -Name $Name -Kind "Edit"
        if ($null -eq $field) {
            return $null
        }
        return "$($field.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern).Current.Value)"
    } catch {
        return $null
    }
}

# Puts a number into a field for numbers within a group of the page.
function Set-GroupNumber {
    param(
        [Parameter(Mandatory)]$Window,
        [Parameter(Mandatory)][string]$Group,
        [Parameter(Mandatory)][string]$Name,
        [Parameter(Mandatory)][double]$Number
    )
    $field = Wait-GroupElement -Window $Window -Group $Group -Name $Name -Kind "Spinner"
    if ($null -eq $field) {
        throw "The group '$Group' of the page has no field for a number named '$Name'."
    }
    Invoke-AndReturnTheKeys {
        $value = $null
        if ($field.TryGetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern, [ref]$value)) {
            $value.SetValue([string]$Number)
        } else {
            $field.GetCurrentPattern([System.Windows.Automation.RangeValuePattern]::Pattern).SetValue($Number)
        }
    }
}

# What a field for numbers within a group of the page holds, or $null where there is none.
function Get-GroupNumber {
    param(
        [Parameter(Mandatory)]$Window,
        [Parameter(Mandatory)][string]$Group,
        [Parameter(Mandatory)][string]$Name
    )
    $field = Find-GroupElement -Window $Window -Group $Group -Name $Name -Kind "Spinner"
    if ($null -eq $field) {
        return $null
    }
    return [double]$field.GetCurrentPattern([System.Windows.Automation.RangeValuePattern]::Pattern).Current.Value
}

# Ticks a box within a group of the page, and waits until the box says that it is ticked.
function Set-GroupBoxTicked {
    param(
        [Parameter(Mandatory)]$Window,
        [Parameter(Mandatory)][string]$Group,
        [Parameter(Mandatory)][string]$Name
    )
    $box = Wait-GroupElement -Window $Window -Group $Group -Name $Name -Kind "CheckBox"
    if ($null -eq $box) {
        throw "The group '$Group' of the page has no box named '$Name'."
    }
    $isTicked = {
        $now = Find-GroupElement -Window $Window -Group $Group -Name $Name -Kind "CheckBox"
        $null -ne $now -and "$($now.GetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern).Current.ToggleState)" -eq "On"
    }
    if (-not (& $isTicked)) {
        Invoke-AndReturnTheKeys {
            $box.GetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern).Toggle()
        }
    }
    $saysSo = Wait-Until -TimeoutMilliseconds 5000 -IntervalMilliseconds 100 -Condition { & $isTicked }
    if (-not $saysSo) {
        throw "The box '$Name' of the group '$Group' was ticked and never said so."
    }
}

# Whether a box of the page is ticked, as a screen reader is told. $null where the page shows
# no box of that name.
function Test-PageBoxTicked {
    param(
        [Parameter(Mandatory)]$Window,
        [Parameter(Mandatory)][string]$Name
    )
    try {
        $box = Find-PageElement -Window $Window -Name $Name -Kind "CheckBox"
        if ($null -eq $box) {
            return $null
        }
        $state = $box.GetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern).Current.ToggleState
        return "$state" -eq "On"
    } catch {
        return $null
    }
}

# Ticks a box of the page, as a screen reader's "toggle" does, and waits until the box says
# that it is ticked. A box that is ticked already is left alone.
function Set-PageBoxTicked {
    param(
        [Parameter(Mandatory)]$Window,
        [Parameter(Mandatory)][string]$Name
    )
    $box = Wait-PageElement -Window $Window -Name $Name -Kind "CheckBox"
    if ($null -eq $box) {
        throw "The window has no box named '$Name'."
    }
    if (-not (Test-PageBoxTicked -Window $Window -Name $Name)) {
        Invoke-AndReturnTheKeys {
            $box.GetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern).Toggle()
        }
    }
    $saysSo = Wait-Until -TimeoutMilliseconds 5000 -IntervalMilliseconds 100 -Condition {
        Test-PageBoxTicked -Window $Window -Name $Name
    }
    if (-not $saysSo) {
        throw "The box '$Name' was ticked and never said so."
    }
}

# Takes the tick away from a box of the page, as a screen reader's "toggle" does, and waits
# until the box says that it has none. A box without a tick is left alone.
function Clear-PageBox {
    param(
        [Parameter(Mandatory)]$Window,
        [Parameter(Mandatory)][string]$Name
    )
    $box = Wait-PageElement -Window $Window -Name $Name -Kind "CheckBox"
    if ($null -eq $box) {
        throw "The window has no box named '$Name'."
    }
    if (Test-PageBoxTicked -Window $Window -Name $Name) {
        Invoke-AndReturnTheKeys {
            $box.GetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern).Toggle()
        }
    }
    $saysSo = Wait-Until -TimeoutMilliseconds 5000 -IntervalMilliseconds 100 -Condition {
        (Test-PageBoxTicked -Window $Window -Name $Name) -eq $false
    }
    if (-not $saysSo) {
        throw "The tick of the box '$Name' was taken away and the box never said so."
    }
}

# --- The dialogs of the system ------------------------------------------------------------------
#
# Two things the page asks for are shown by the system and not by the page: the dialog in which
# a folder is chosen, which the shell shows (apps\desktop\src-tauri\src\picker.rs), and the file
# chooser of the WebView, in which a text file is picked. Each is a window of the class the
# system gives its dialogs, belongs to the program's window, and comes to the front when it
# opens: a script that asks for one says so, and gives the keys back afterwards.
#
# The field and the buttons of such a dialog are the system's classic controls. To this client
# they answer none of the patterns of UI Automation, so a script tells them what those patterns
# would tell them: the text of the field (WM_SETTEXT), and a click of the button (BM_CLICK). No
# key is pressed and the pointer is not moved. What a dialog lists of a folder is never read
# and never printed: a script names the field and the button by the numbers the system gives
# them, and looks at nothing else.

$script:SystemDialogClass = "#32770"
# The numbers the system gives the controls of its dialogs for files: the field in which a
# folder is named, the field in which a file is named, and the button that says yes.
$script:SystemDialogFields = @{ Folder = "1152"; File = "1148" }
$script:SystemDialogYes = "1"

$script:WindowMessages = $null

# The two functions of the system that send a message to a window. They are declared in memory,
# as the functions that read the counters of a process are (engine-common.ps1): nothing is
# compiled to a file, and nothing is written to the system's temporary folder.
function Get-WindowMessages {
    if ($null -ne $script:WindowMessages) {
        return $script:WindowMessages
    }
    $name = New-Object System.Reflection.AssemblyName "DesktopWindowMessages"
    $assembly = [System.Reflection.Emit.AssemblyBuilder]::DefineDynamicAssembly(
        $name, [System.Reflection.Emit.AssemblyBuilderAccess]::Run)
    $module = $assembly.DefineDynamicModule("DesktopWindowMessages")
    $type = $module.DefineType("DesktopWindowMessages.Native", "Public,Class,Abstract,Sealed")
    $attributes = [System.Reflection.MethodAttributes]"Public,Static,PinvokeImpl,HideBySig"
    $declare = {
        param($Function, [Type]$Returns, [Type[]]$Parameters)
        $method = $type.DefinePInvokeMethod(
            $Function, "user32.dll", $attributes, [System.Reflection.CallingConventions]::Standard,
            $Returns, $Parameters,
            [System.Runtime.InteropServices.CallingConvention]::Winapi,
            [System.Runtime.InteropServices.CharSet]::Unicode)
        $method.SetImplementationFlags(
            $method.GetMethodImplementationFlags() -bor [System.Reflection.MethodImplAttributes]::PreserveSig)
    }
    # LRESULT SendMessageW(HWND, UINT, WPARAM, LPCWSTR), for a message that carries a text.
    & $declare "SendMessageW" ([IntPtr]) @([IntPtr], [uint32], [IntPtr], [string])
    # BOOL PostMessageW(HWND, UINT, WPARAM, LPARAM)
    & $declare "PostMessageW" ([bool]) @([IntPtr], [uint32], [IntPtr], [IntPtr])
    $script:WindowMessages = $type.CreateType()
    return $script:WindowMessages
}

# The dialog of the system that belongs to a window, or $null where none is open.
function Find-SystemDialog {
    param([Parameter(Mandatory)]$Window)
    $isDialog = New-Object System.Windows.Automation.PropertyCondition(
        [System.Windows.Automation.AutomationElement]::ClassNameProperty, $script:SystemDialogClass)
    try {
        return $Window.FindFirst([System.Windows.Automation.TreeScope]::Children, $isDialog)
    } catch {
        # The window went away while it was asked.
        return $null
    }
}

# One control of a dialog of the system: the one with this number and of this class.
function Find-SystemDialogControl {
    param(
        [Parameter(Mandatory)]$Dialog,
        [Parameter(Mandatory)][string]$Number,
        [Parameter(Mandatory)][string]$Class
    )
    $automation = [System.Windows.Automation.AutomationElement]
    $condition = New-Object System.Windows.Automation.AndCondition(
        (New-Object System.Windows.Automation.PropertyCondition($automation::AutomationIdProperty, $Number)),
        (New-Object System.Windows.Automation.PropertyCondition($automation::ClassNameProperty, $Class)))
    try {
        return $Dialog.FindFirst([System.Windows.Automation.TreeScope]::Descendants, $condition)
    } catch {
        return $null
    }
}

# Answers the dialog of the system that a window has asked for, with a path: waits for the
# dialog, puts the path into its field, tells its first button that it was clicked, and waits
# until the dialog is gone. Says what happened: whether a dialog came (`Shown`), what it is
# called (`Title`), whether it took the answer and went (`Answered`), and for how many
# milliseconds it was there.
function Complete-SystemDialog {
    param(
        [Parameter(Mandatory)]$Window,
        [Parameter(Mandatory)][ValidateSet("Folder", "File")][string]$Kind,
        [Parameter(Mandatory)][string]$Path
    )
    $outcome = [pscustomobject]@{ Shown = $false; Title = ""; Answered = $false; Milliseconds = 0 }
    $dialog = Wait-Until -TimeoutMilliseconds 10000 -IntervalMilliseconds 100 -Condition {
        Find-SystemDialog -Window $Window
    }
    if ($null -eq $dialog) {
        return $outcome
    }
    $there = [Diagnostics.Stopwatch]::StartNew()
    $outcome.Shown = $true
    $outcome.Title = "$($dialog.Current.Name)"
    # Its controls are there a moment after the window is.
    $field = Wait-Until -TimeoutMilliseconds 5000 -IntervalMilliseconds 100 -Condition {
        Find-SystemDialogControl -Dialog $dialog -Number $script:SystemDialogFields[$Kind] -Class "Edit"
    }
    $yes = Find-SystemDialogControl -Dialog $dialog -Number $script:SystemDialogYes -Class "Button"
    if ($null -ne $field -and $null -ne $yes) {
        $messages = Get-WindowMessages
        $textIs = 0x000C
        $clicked = 0x00F5
        $null = $messages::SendMessageW([IntPtr]$field.Current.NativeWindowHandle, $textIs, [IntPtr]::Zero, $Path)
        # A dialog that was not in front when its button was told may not have taken the click:
        # it is told again, a few times, for as long as the dialog is there.
        foreach ($attempt in 1..3) {
            $null = $messages::PostMessageW([IntPtr]$yes.Current.NativeWindowHandle, $clicked, [IntPtr]::Zero, [IntPtr]::Zero)
            $gone = Wait-Until -TimeoutMilliseconds 3000 -IntervalMilliseconds 100 -Condition {
                $null -eq (Find-SystemDialog -Window $Window)
            }
            if ($gone) {
                $outcome.Answered = $true
                break
            }
        }
    }
    $outcome.Milliseconds = $there.ElapsedMilliseconds
    return $outcome
}

# Closes every dialog of the system that belongs to a window, as the button in its corner does,
# and returns how many there were. For a script that ends early: no dialog of it stays on the
# screen of whoever sits at the machine.
function Close-SystemDialogs {
    param($Window)
    $closed = 0
    if ($null -eq $Window) {
        return $closed
    }
    while ($closed -lt 5) {
        $dialog = Find-SystemDialog -Window $Window
        if ($null -eq $dialog) {
            break
        }
        try {
            $dialog.GetCurrentPattern([System.Windows.Automation.WindowPattern]::Pattern).Close()
        } catch {
            break
        }
        $closed += 1
        Start-Sleep -Milliseconds 300
    }
    return $closed
}

# --- The status bar -----------------------------------------------------------------------------
#
# The line at the foot of the window has a name in the document. The rate of a download stands
# in its row of the list as well, so what the status bar says is asked of the status bar.

$script:StatusBarId = "status-bar"

# The texts of the status bar, in their order. None while the page shows no status bar.
function Get-StatusBarTexts {
    param([Parameter(Mandatory)]$Window)
    $texts = New-Object System.Collections.Generic.List[string]
    $bar = Find-PageElementById -Window $Window -Id $script:StatusBarId
    if ($null -eq $bar) {
        return $texts.ToArray()
    }
    $parts = $bar.FindAll(
        [System.Windows.Automation.TreeScope]::Descendants,
        [System.Windows.Automation.Condition]::TrueCondition)
    foreach ($part in $parts) {
        $name = $null
        try {
            $name = $part.Current.Name
        } catch {
            continue
        }
        if ($name) {
            $texts.Add($name)
        }
    }
    return $texts.ToArray()
}

# Waits until the status bar shows a text that matches a pattern, and returns the first that
# does, or $null if none comes.
function Wait-StatusBarText {
    param(
        [Parameter(Mandatory)]$Window,
        [Parameter(Mandatory)][string]$Pattern,
        [int]$TimeoutMilliseconds = 10000
    )
    return Wait-Until -TimeoutMilliseconds $TimeoutMilliseconds -IntervalMilliseconds 100 -Condition {
        try {
            Get-StatusBarTexts -Window $Window | Where-Object { $_ -match $Pattern } | Select-Object -First 1
        } catch {
            $null
        }
    }
}

# Presses a button the way a screen reader's "activate" does.
function Invoke-PageButton {
    param(
        [Parameter(Mandatory)]$Window,
        [Parameter(Mandatory)][string]$Name
    )
    $button = Wait-PageElement -Window $Window -Name $Name -Kind "Button"
    if ($null -eq $button) {
        throw "The window has no button named '$Name'."
    }
    $button.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
}

# Presses a button inside a dialog of the page, named by the dialog's name and its own, the way
# a screen reader's "activate" does: for a button whose name one of the page's own buttons has
# as well, as the "Add" of the Media dialog and the "Add" of the toolbar (Phase 9, subphase
# 9D). The dialog is the element of that name that is neither a button nor a text, and the
# button is looked for among what is inside it.
function Invoke-DialogButton {
    param(
        [Parameter(Mandatory)]$Window,
        [Parameter(Mandatory)][string]$Dialog,
        [Parameter(Mandatory)][string]$Name
    )
    $automation = [System.Windows.Automation.AutomationElement]
    $calledSo = New-Object System.Windows.Automation.PropertyCondition($automation::NameProperty, $Name)
    $aButton = New-Object System.Windows.Automation.PropertyCondition(
        $automation::ControlTypeProperty, [System.Windows.Automation.ControlType]::Button)
    $both = New-Object System.Windows.Automation.AndCondition($aButton, $calledSo)
    $button = Wait-Until -TimeoutMilliseconds 10000 -IntervalMilliseconds 100 -Condition {
        $found = $null
        foreach ($element in (Get-PageElements -Window $Window)) {
            $identity = Get-PageIdentity -Element $element
            if ($null -eq $identity -or $identity.Name -ne $Dialog -or $identity.Kind -eq "Button" -or $identity.Kind -eq "Text") {
                continue
            }
            try {
                $found = $element.FindFirst([System.Windows.Automation.TreeScope]::Descendants, $both)
            } catch {
                $found = $null
            }
            if ($null -ne $found) {
                break
            }
        }
        $found
    }
    if ($null -eq $button) {
        throw "The dialog '$Dialog' has no button named '$Name'."
    }
    $button.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
}

function Test-PageOptionSelected {
    param(
        [Parameter(Mandatory)]$Window,
        [Parameter(Mandatory)][string]$Name
    )
    $option = Find-PageElement -Window $Window -Name $Name -Kind "RadioButton"
    if ($null -eq $option) {
        return $false
    }
    return $option.GetCurrentPattern([System.Windows.Automation.SelectionItemPattern]::Pattern).Current.IsSelected
}

# Chooses an option and waits until the page shows it as chosen, which it does only after the
# engine has confirmed the change.
function Select-PageOption {
    param(
        [Parameter(Mandatory)]$Window,
        [Parameter(Mandatory)][string]$Name
    )
    $option = Wait-PageElement -Window $Window -Name $Name -Kind "RadioButton"
    if ($null -eq $option) {
        throw "The window has no option named '$Name'."
    }
    $option.GetCurrentPattern([System.Windows.Automation.SelectionItemPattern]::Pattern).Select()
    $confirmed = Wait-Until -TimeoutMilliseconds 5000 -IntervalMilliseconds 100 -Condition {
        Test-PageOptionSelected -Window $Window -Name $Name
    }
    if (-not $confirmed) {
        throw "The option '$Name' was chosen but the page never showed it as selected."
    }
}

# Waits until the page says in its status bar that it has connected to the engine, and returns
# what it says there, or $null if it never does.
function Wait-EngineStatus {
    param(
        [Parameter(Mandatory)]$Window,
        [int]$TimeoutMilliseconds = 15000
    )
    return Wait-Until -TimeoutMilliseconds $TimeoutMilliseconds -IntervalMilliseconds 100 -Condition {
        Get-PageTexts -Window $Window | Where-Object { $_ -like "Engine: connected*" } | Select-Object -First 1
    }
}

# The name of the list of the pages of the settings, which is there while the dialog is open.
$script:SettingsPages = "Pages of the settings"

# Opens the dialog of the settings, and waits until its options are there. Since step 9 of
# Phase 5B the settings have six pages, and the dialog opens on the first, General.
function Open-Settings {
    param([Parameter(Mandatory)]$Window)
    Invoke-PageButton -Window $Window -Name "Settings"
    $ready = Wait-PageElement -Window $Window -Name "Follow the system" -Kind "RadioButton"
    if ($null -eq $ready) {
        throw "The settings dialog did not open."
    }
}

# Shows a page of the open settings dialog, as a screen reader's "select" does on its tab, and
# waits until the tab says that it is the chosen one.
function Open-SettingsPage {
    param(
        [Parameter(Mandatory)]$Window,
        [Parameter(Mandatory)][ValidateSet("General", "Downloads", "Connections", "Queues", "Schedules", "Categories", "Browsers", "Resources", "Storage", "Advanced")][string]$Name
    )
    $tab = Wait-PageElement -Window $Window -Name $Name -Kind "TabItem"
    if ($null -eq $tab) {
        throw "The settings have no page named '$Name'."
    }
    $tab.GetCurrentPattern([System.Windows.Automation.SelectionItemPattern]::Pattern).Select()
    $shown = Wait-Until -TimeoutMilliseconds 5000 -IntervalMilliseconds 100 -Condition {
        $now = Find-PageElement -Window $Window -Name $Name -Kind "TabItem"
        $null -ne $now -and $now.GetCurrentPattern([System.Windows.Automation.SelectionItemPattern]::Pattern).Current.IsSelected
    }
    if (-not $shown) {
        throw "The page '$Name' of the settings was chosen but never shown."
    }
}

# Closes the settings dialog from its button, on whichever page it is.
function Close-Settings {
    param([Parameter(Mandatory)]$Window)
    Invoke-PageButton -Window $Window -Name "Close"
    $closed = Wait-Until -TimeoutMilliseconds 5000 -IntervalMilliseconds 100 -Condition {
        -not (Find-PageElement -Window $Window -Name $script:SettingsPages -Kind "Tab")
    }
    if (-not $closed) {
        throw "The settings dialog did not close."
    }
}

function Close-Window {
    param([Parameter(Mandatory)]$Window)
    $Window.GetCurrentPattern([System.Windows.Automation.WindowPattern]::Pattern).Close()
}

function Set-WindowMinimized {
    param([Parameter(Mandatory)]$Window)
    $pattern = $Window.GetCurrentPattern([System.Windows.Automation.WindowPattern]::Pattern)
    $pattern.SetWindowVisualState([System.Windows.Automation.WindowVisualState]::Minimized)
}

# Whether a window is minimised, maximised or neither (`Normal`), as the system says at this
# moment.
function Get-WindowVisualState {
    param([Parameter(Mandatory)]$Window)
    $pattern = $Window.GetCurrentPattern([System.Windows.Automation.WindowPattern]::Pattern)
    return "$($pattern.Current.WindowVisualState)"
}

# Brings a window that was minimised back to the place and the size it had.
function Set-WindowRestored {
    param([Parameter(Mandatory)]$Window)
    $pattern = $Window.GetCurrentPattern([System.Windows.Automation.WindowPattern]::Pattern)
    $pattern.SetWindowVisualState([System.Windows.Automation.WindowVisualState]::Normal)
}

# The program's process and every process below it: the system WebView's processes.
function Get-ProcessTree {
    param([Parameter(Mandatory)][int]$RootId)
    $all = @(Get-CimInstance -ClassName Win32_Process)
    $byParent = @{}
    foreach ($process in $all) {
        $parent = [int]$process.ParentProcessId
        if (-not $byParent.ContainsKey($parent)) {
            $byParent[$parent] = New-Object System.Collections.Generic.List[object]
        }
        $byParent[$parent].Add($process)
    }
    $tree = New-Object System.Collections.Generic.List[object]
    $root = $all | Where-Object { [int]$_.ProcessId -eq $RootId } | Select-Object -First 1
    if ($null -eq $root) {
        return @()
    }
    $queue = New-Object System.Collections.Generic.Queue[object]
    $queue.Enqueue($root)
    while ($queue.Count -gt 0) {
        $current = $queue.Dequeue()
        $tree.Add($current)
        $id = [int]$current.ProcessId
        if ($byParent.ContainsKey($id)) {
            foreach ($child in $byParent[$id]) {
                # A process id can be reused; a child cannot be older than its parent.
                if ($child.CreationDate -ge $current.CreationDate) {
                    $queue.Enqueue($child)
                }
            }
        }
    }
    return $tree.ToArray()
}

# --- The folders of the WebView ---------------------------------------------------------------------
#
# The WebView keeps its files below the cache of a run. Its browser keeps one file there for as
# long as the folder is its own, and the system removes that file when the browser lets go of it.
# A window that is opened while a browser that is closing still holds the folder starts its
# WebView in the spare folder below it, and so waits for nobody
# (apps\desktop\src-tauri\src\platform.rs; docs/roadmap.md, D93).

# The WebView's folder of this script's runs, or with -Spare the spare one below it.
function Get-WebViewFolder {
    param(
        [switch]$Spare,
        [ValidatePattern('^[a-z0-9-]*$')][string]$Below = ""
    )
    $ofTheRun = Get-RunFolders
    if ($Below) {
        $ofTheRun = Join-Path $ofTheRun $Below
    }
    $ofTheWebView = Join-Path $ofTheRun "cache\webview"
    if ($Spare) {
        return Join-Path $ofTheWebView "spare"
    }
    return $ofTheWebView
}

# Whether a folder of the WebView is held: whether the file is there that a browser keeps in it.
function Test-WebViewFolderHeld {
    param([Parameter(Mandatory)][string]$Folder)
    return Test-Path -LiteralPath (Join-Path $Folder "EBWebView\lockfile")
}

# Puts the file into a folder of the WebView that a browser keeps there, and returns it. The
# program then finds the folder held, as it does while a browser that is closing has not let go
# of it. No browser is started for this and none is kept from anything: the file is an empty one,
# and whoever put it there takes it away again (Clear-WebViewFolderHeld).
#
# Where a browser holds the folder at that moment, the browser of a window that was just closed,
# its file is there already, and it goes when the browser lets go: on a busy machine that takes
# many seconds. The script's file is put there as soon as the browser's has gone, so that the
# folder stays held from then on. If the browser has not let go after twenty seconds, nothing is
# put there and nothing is returned: the folder is held without the script.
function Set-WebViewFolderHeld {
    param([Parameter(Mandatory)][string]$Folder)
    $ofTheBrowser = Join-Path $Folder "EBWebView"
    $null = New-Item -ItemType Directory -Force -Path $ofTheBrowser
    $held = Join-Path $ofTheBrowser "lockfile"
    $put = Wait-Until -TimeoutMilliseconds 20000 -IntervalMilliseconds 50 -Condition {
        if (Test-Path -LiteralPath $held) {
            return $false
        }
        try {
            [IO.File]::WriteAllBytes($held, (New-Object byte[] 0))
            return $true
        } catch [IO.IOException] {
            # A browser took the folder between the look and the write.
            return $false
        }
    }
    if ($put) {
        return $held
    }
    return $null
}

# Takes away what Set-WebViewFolderHeld put there, if it put anything there and it is still
# there.
function Clear-WebViewFolderHeld {
    param([AllowNull()][string]$Held)
    if ($Held -and (Test-Path -LiteralPath $Held)) {
        Remove-Item -LiteralPath $Held -Force -ErrorAction SilentlyContinue
    }
}

# What a process in the tree is: the shell itself, or which part of the system WebView.
function Get-ProcessKind {
    param([Parameter(Mandatory)]$Process)
    # Since Phase 7 the engine is a process of its own, which the shell starts below itself.
    if ($Process.Name -eq "$script:EngineName.exe") {
        return "engine"
    }
    if ($Process.Name -ne $script:WebViewProcessName) {
        return "shell"
    }
    $commandLine = [string]$Process.CommandLine
    if ($commandLine -match "--utility-sub-type=([\w\.]+)") {
        return "webview utility ($($Matches[1] -replace '^.*\.mojom\.', ''))"
    }
    if ($commandLine -match "--type=([\w\-]+)") {
        return "webview $($Matches[1])"
    }
    return "webview browser"
}

# The system WebView's processes that belong to the runs of this script, wherever they sit in the
# tree: those that were started with a folder below the folder of the script's runs for their
# files. A script that starts nothing, and has named no folder, is told of those that keep their
# files in the application's own folder of the user (`clean-dev-data.ps1`).
function Get-WebViewProcesses {
    $theirs = (Get-ShellConfiguration).identifier
    if ($script:RunFolders) {
        $theirs = $script:RunFolders
    }
    $pattern = [regex]::Escape($theirs)
    return @(Get-CimInstance -ClassName Win32_Process -Filter "Name='$script:WebViewProcessName'" |
        Where-Object { $_.CommandLine -match $pattern })
}

# Waits until the system WebView's processes for this application have ended.
function Wait-WebViewEnded {
    param([int]$TimeoutMilliseconds = 15000)
    return [bool](Wait-Until -TimeoutMilliseconds $TimeoutMilliseconds -IntervalMilliseconds 200 -Condition {
            @(Get-WebViewProcesses).Count -eq 0
        })
}

# One table of the network log's constants, such as the numbers of its event types. Each table is a
# flat list of "NAME":number pairs, so it is cut out and read on its own; the rest of the constants
# are of no use here.
function Get-NetworkLogTable {
    param(
        [Parameter(Mandatory)][string]$Constants,
        [Parameter(Mandatory)][string]$Name
    )
    $match = [regex]::Match($Constants, '"' + [regex]::Escape($Name) + '":\s*\{([^{}]*)\}')
    if (-not $match.Success) {
        throw "The network log has no table named '$Name'. Its format has changed; the checks must be reviewed."
    }
    $table = @{}
    foreach ($pair in [regex]::Matches($match.Groups[1].Value, '"([^"]+)":\s*(-?\d+)')) {
        $table[$pair.Groups[1].Value] = [int]$pair.Groups[2].Value
    }
    return $table
}

# Reads the network log that WebView2 keeps when it is started with --log-net-log, and returns what
# matters for privacy: the names it looked up, the connections it attempted, what it sent, and the
# requests that reached its network layer.
#
# The log is written by the WebView's own network code, so it also shows what the listeners of the
# isolation test cannot see, such as a question to a name server. It holds one event per line, which
# is how it is read here; a log that was cut short when the program ended is still readable.
function Read-NetworkLog {
    param([Parameter(Mandatory)][string]$Path)

    $text = [IO.File]::ReadAllText($Path)
    $marker = '"events": ['
    $start = $text.IndexOf($marker)
    if ($start -lt 0) {
        throw "The network log has no list of events: $Path"
    }
    $constants = $text.Substring(0, $start)
    $eventTypes = Get-NetworkLogTable -Constants $constants -Name "logEventTypes"
    $errorCodes = Get-NetworkLogTable -Constants $constants -Name "netError"
    $errorNames = @{}
    foreach ($name in $errorCodes.Keys) {
        $errorNames[$errorCodes[$name]] = $name
    }

    # If WebView2 renames one of these, the checks would pass by seeing nothing. So every one of
    # them has to exist.
    $wanted = @{}
    foreach ($name in @(
            "HOST_RESOLVER_MANAGER_JOB", "TCP_CONNECT_ATTEMPT", "UDP_BYTES_SENT", "SOCKET_BYTES_SENT",
            "SSL_SOCKET_BYTES_SENT", "QUIC_SESSION_PACKET_SENT", "URL_REQUEST_START_JOB")) {
        if (-not $eventTypes.ContainsKey($name)) {
            throw "The network log does not define the event '$name'. Its format has changed; the checks must be reviewed."
        }
        $wanted[$eventTypes[$name]] = $name
    }

    $lookups = New-Object System.Collections.Generic.List[string]
    $attempts = New-Object System.Collections.Generic.List[string]
    $sends = New-Object System.Collections.Generic.List[string]
    $requests = New-Object System.Collections.Generic.List[object]
    $requestBySource = @{}
    $eventCount = 0
    $unreadable = 0
    $beginPhase = 1

    foreach ($line in ($text.Substring($start + $marker.Length) -split "`n")) {
        $line = $line.Trim()
        if (-not $line.StartsWith("{")) {
            continue
        }
        $eventCount += 1
        # The event's own type is the last field of the line.
        $typeMatch = [regex]::Match($line, '"type":\s*(\d+)\s*\}\s*\]?\s*,?\s*$')
        if (-not $typeMatch.Success) {
            $unreadable += 1
            continue
        }
        $type = [int]$typeMatch.Groups[1].Value
        if (-not $wanted.ContainsKey($type)) {
            continue
        }
        try {
            # The last event is followed by the bracket that closes the list.
            $entry = ($line -replace '\]?\s*,?\s*$', '') | ConvertFrom-Json
        } catch {
            $unreadable += 1
            continue
        }
        $parameters = $null
        if ($entry.PSObject.Properties.Name -contains "params") {
            $parameters = $entry.params
        }
        $fields = @()
        if ($null -ne $parameters) {
            $fields = @($parameters.PSObject.Properties.Name)
        }
        switch ($wanted[$type]) {
            "HOST_RESOLVER_MANAGER_JOB" {
                if ($entry.phase -eq $beginPhase -and $fields -contains "host") {
                    $lookups.Add([string]$parameters.host)
                }
            }
            "TCP_CONNECT_ATTEMPT" {
                if ($entry.phase -eq $beginPhase -and $fields -contains "address") {
                    $attempts.Add([string]$parameters.address)
                }
            }
            "URL_REQUEST_START_JOB" {
                $source = [string]$entry.source.id
                if ($entry.phase -eq $beginPhase -and $fields -contains "url") {
                    $request = [pscustomobject]@{ Url = [string]$parameters.url; Error = $null }
                    $requestBySource[$source] = $request
                    $requests.Add($request)
                } elseif ($fields -contains "net_error" -and $requestBySource.ContainsKey($source)) {
                    $code = [int]$parameters.net_error
                    $name = "error $code"
                    if ($errorNames.ContainsKey($code)) {
                        $name = $errorNames[$code]
                    }
                    $requestBySource[$source].Error = $name
                }
            }
            default {
                # One of the events that record bytes leaving on a socket.
                $size = "some"
                if ($fields -contains "byte_count") {
                    $size = [string]$parameters.byte_count
                }
                $to = ""
                if ($fields -contains "address") {
                    $to = " to $($parameters.address)"
                }
                $sends.Add("$($wanted[$type]): $size bytes$to")
            }
        }
    }

    return [pscustomobject]@{
        Path               = $Path
        Events             = $eventCount
        Unreadable         = $unreadable
        Lookups            = $lookups.ToArray()
        ConnectionAttempts = $attempts.ToArray()
        Sends              = $sends.ToArray()
        Requests           = $requests.ToArray()
    }
}

# Asks the running program to quit, the way `--quit` on the command line does. Returns the exit
# code of the request itself.
function Request-ProgramQuit {
    $request = Start-Program -Arguments @("--quit")
    $limit = Get-Patient 10000
    if (-not $request.WaitForExit($limit)) {
        throw "The quit request did not finish within $($limit / 1000) s."
    }
    return $request.ExitCode
}

# Quits anything the script left running, without failing if nothing is.
function Stop-ProgramQuietly {
    $running = @(Get-RunningPrograms)
    if ($running.Count -eq 0) {
        return
    }
    # A dialog of the system that a script asked for and did not get to answer is closed first.
    foreach ($one in $running) {
        try {
            $null = Close-SystemDialogs -Window (Get-MainWindow -ProcessId $one.Id)
        } catch {
            Write-Warning "A dialog of the system could not be closed: $_"
        }
    }
    try {
        $null = Request-ProgramQuit
    } catch {
        Write-Warning "The quit request failed: $_"
    }
    $gone = Wait-Until -TimeoutMilliseconds 10000 -Condition { @(Get-RunningPrograms).Count -eq 0 }
    if (-not $gone) {
        Write-Warning "$script:ProgramName is still running."
    }
    # The engine of a run that was given a folder ends with the program, which asks it to. One
    # that is still there after that was left behind by a run that failed: it is asked to end
    # by force, so that the next run does not find its folder held.
    $engines = @(Get-RunningEngines | Where-Object { Test-EngineOfTheseRuns -Process $_ })
    if ($engines.Count -gt 0) {
        Write-Warning "$($engines.Count) engine(s) of this script's runs are still running and are ended by force."
        foreach ($engine in $engines) {
            try {
                Stop-Process -Id $engine.Id -Force -ErrorAction Stop
            } catch {
                Write-Warning "The engine $($engine.Id) could not be ended: $_"
            }
        }
    }
}

# Whether an engine process is one of this script's runs: started with `--folders` on a folder
# below the folder of the script's runs. One of the user's own names no folder, and is not
# touched by any script.
function Test-EngineOfTheseRuns {
    param([Parameter(Mandatory)]$Process)
    if (-not $script:RunFolders) {
        return $false
    }
    try {
        $line = (Get-CimInstance Win32_Process -Filter "ProcessId = $($Process.Id)" -ErrorAction Stop).CommandLine
    } catch {
        return $false
    }
    if (-not $line) {
        return $false
    }
    return $line.Contains("--folders") -and $line.ToLowerInvariant().Contains($script:RunFolders.ToLowerInvariant())
}

# --- What a run that failed can say about the program -----------------------------------------------
#
# A script that reads the window sees only what UI Automation shows it. When that is nothing, the
# reason may lie with the program, with the system WebView or with UI Automation on that machine,
# and a log that says "no button named ..." does not tell which. These functions put what can be
# known from outside into the log: they read, and change nothing.

# What UI Automation shows below a window: the kind, the class and the name of its first elements,
# in the order of the tree.
function Get-WindowOutline {
    param(
        [Parameter(Mandatory)]$Window,
        [int]$Most = 40
    )
    $lines = New-Object System.Collections.Generic.List[string]
    try {
        $all = $Window.FindAll(
            [System.Windows.Automation.TreeScope]::Descendants,
            [System.Windows.Automation.Condition]::TrueCondition)
        foreach ($element in $all) {
            if ($lines.Count -ge $Most) {
                $lines.Add("... and $($all.Count - $Most) more")
                break
            }
            if ($element.Current.ClassName -eq $script:SystemDialogClass) {
                # A dialog of the system lists what a folder holds. Nothing of it is read: such a
                # dialog and what belongs to it stand last below the window.
                $lines.Add("a dialog of the system, of which nothing is read here")
                break
            }
            $identity = Get-PageIdentity -Element $element
            if ($null -eq $identity) { continue }
            $kind = $identity.Kind
            # A name may run over several lines, and may be long: one line of it is enough here.
            $name = ("$($element.Current.Name)" -replace "\s+", " ").Trim()
            if ($name.Length -gt 80) {
                $name = $name.Substring(0, 80) + "..."
            }
            $lines.Add(("{0} [{1}] '{2}'" -f $kind, $element.Current.ClassName, $name))
        }
    } catch {
        $lines.Add("the window could not be read: $_")
    }
    if ($lines.Count -eq 0) {
        $lines.Add("nothing at all")
    }
    return $lines.ToArray()
}

# The lines of the logs in a folder of logs: the program's (`dlm.log`) and, since Phase 7, the
# engine's beside it (`engine.log`), as one list in the order of their moments. A line of the
# engine's is marked `[engine]` after its moment, so that a reader knows which program said it.
# With -Tail only the last that many lines of each file are read.
function Get-ProgramLogLines {
    param(
        [Parameter(Mandatory)][string]$Folder,
        [int]$Tail = 0
    )
    $lines = New-Object System.Collections.Generic.List[object]
    foreach ($entry in @(@{ File = "dlm.log"; Mark = "" }, @{ File = "engine.log"; Mark = " [engine]" })) {
        $file = Join-Path $Folder $entry.File
        if (-not (Test-Path -LiteralPath $file)) {
            continue
        }
        if ($Tail -gt 0) {
            $read = @(Get-Content -LiteralPath $file -Tail $Tail -Encoding UTF8)
        } else {
            $read = @(Get-Content -LiteralPath $file -Encoding UTF8)
        }
        $index = 0
        foreach ($line in $read) {
            $parts = "$line" -split "\s+", 2
            $text = "$line"
            if ($entry.Mark -and $parts.Count -eq 2) {
                $text = "$($parts[0])$($entry.Mark)  $($parts[1])"
            }
            $lines.Add([pscustomobject]@{ Moment = $parts[0]; Index = $index; Text = $text })
            $index += 1
        }
    }
    # The moments are written in one form, which sorts as text; within one moment the order of
    # the file holds.
    return @($lines | Sort-Object -Property Moment, Index | ForEach-Object { $_.Text })
}

# The lines the program wrote to its own log since a moment, the newest last. The log says when
# the engine was ready, when the window existed, when the page had loaded and when the interface
# had connected, and it names what went wrong on the program's side.
function Get-ProgramLogSince {
    param(
        [Parameter(Mandatory)][DateTime]$Since,
        [int]$Most = 60,
        # The folder inside the folder of the script's runs that the run kept to (Start-Program).
        [ValidatePattern('^[a-z0-9-]*$')][string]$Below = ""
    )
    if (-not $script:RunFolders) {
        return @("(the script named no folder for its runs, so there is no log of them)")
    }
    $ofTheRun = $script:RunFolders
    if ($Below) {
        $ofTheRun = Join-Path $ofTheRun $Below
    }
    $file = Join-Path $ofTheRun "logs\dlm.log"
    if (-not (Test-Path -LiteralPath $file)) {
        return @("(the program wrote no log: $file is not there)")
    }
    $from = $Since.ToUniversalTime()
    $styles = [Globalization.DateTimeStyles]::AdjustToUniversal -bor [Globalization.DateTimeStyles]::AssumeUniversal
    $kept = New-Object System.Collections.Generic.List[string]
    # The program writes its log as UTF-8 without a mark, which Windows PowerShell does not
    # take for granted. Since Phase 7 the engine is a process of its own with a log of its own
    # beside the program's (`engine.log`); the lines of both are read, in the order of their
    # moments, each line marked with the program it came from.
    foreach ($line in @(Get-ProgramLogLines -Folder (Join-Path $ofTheRun "logs") -Tail 400)) {
        # Every line begins with the moment it was written, in universal time.
        $moment = [DateTime]::MinValue
        $first = ("$line" -split "\s+", 2)[0]
        $read = [DateTime]::TryParse($first, [Globalization.CultureInfo]::InvariantCulture, $styles, [ref]$moment)
        if ($read -and $moment -ge $from) {
            $kept.Add("$line")
        }
    }
    if ($kept.Count -eq 0) {
        return @("(the program wrote nothing to its log in this time)")
    }
    if ($kept.Count -gt $Most) {
        return @("... $($kept.Count - $Most) earlier lines not shown") + @($kept.ToArray() | Select-Object -Last $Most)
    }
    return $kept.ToArray()
}

# Says what is known about a program whose page could not be read: whether it still runs, which
# processes its WebView has, and what UI Automation shows below its window.
function Write-PageDiagnostics {
    param($Program, $Window)
    Write-Host "        what is known from outside about a page that could not be read:"
    $state = "not started"
    if ($null -ne $Program) {
        $Program.Refresh()
        $state = "running"
        if ($Program.HasExited) {
            $state = "over, with exit code $($Program.ExitCode)"
        }
    }
    Write-Host "          the program is $state"
    $kinds = @(Get-WebViewProcesses | ForEach-Object { Get-ProcessKind -Process $_ } | Group-Object |
        ForEach-Object { "$($_.Count) x $($_.Name)" })
    if ($kinds.Count -eq 0) {
        $kinds = @("none")
    }
    Write-Host "          the processes of its WebView: $($kinds -join ', ')"
    if ($script:RunFolders) {
        $held = @(
            "its own: $(Test-WebViewFolderHeld -Folder (Get-WebViewFolder))",
            "the spare one: $(Test-WebViewFolderHeld -Folder (Get-WebViewFolder -Spare))"
        )
        Write-Host "          whether a browser holds the WebView's folder: $($held -join '; ')"
    }
    Write-MachineLoad
    if ($null -eq $Window) {
        Write-Host "          it has no window"
        return
    }
    Write-Host "          what UI Automation shows below its window:"
    foreach ($line in (Get-WindowOutline -Window $Window)) {
        Write-Host "            $(Hide-UserFolder $line)"
    }
}

# Prints what the program wrote to its own log since a moment, under a run that failed.
function Write-ProgramLog {
    param(
        [Parameter(Mandatory)][DateTime]$Since,
        [ValidatePattern('^[a-z0-9-]*$')][string]$Below = ""
    )
    $which = "this run"
    if ($Below) {
        $which = "its run in the folder '$Below'"
    }
    Write-Host "what the program wrote to its own log during ${which}:"
    foreach ($line in (Get-ProgramLogSince -Since $Since -Below $Below)) {
        Write-Host "    $(Hide-UserFolder $line)"
    }
}

# Looks through every file of a folder for texts, each as it is written in UTF-8 and as it is
# written in UTF-16, which is how the programs of this system write most of what they keep.
# Says how many files and bytes it looked through (`Files`, `Bytes`), which files it could not
# read (`Unread`), and where it found a text (`Found`: the text and the file, each pair once).
# Of what the files hold, nothing else is said. A folder that is not there holds no file.
function Find-TextsInFolder {
    param(
        [Parameter(Mandatory)][string]$Folder,
        [Parameter(Mandatory)][string[]]$Texts
    )
    $outcome = [pscustomobject]@{
        Files  = 0
        Bytes  = [long]0
        Unread = New-Object System.Collections.Generic.List[string]
        Found  = New-Object System.Collections.Generic.List[string]
    }
    if (-not (Test-Path -LiteralPath $Folder)) {
        return $outcome
    }
    # Read with one character for each byte, a file is a text in which every byte is itself.
    $byteForByte = [System.Text.Encoding]::GetEncoding(28591)
    $forms = @(foreach ($text in $Texts) {
            [pscustomobject]@{ Text = $text; Form = $byteForByte.GetString([System.Text.Encoding]::UTF8.GetBytes($text)) }
            [pscustomobject]@{ Text = $text; Form = $byteForByte.GetString([System.Text.Encoding]::Unicode.GetBytes($text)) }
        })
    $root = (Resolve-Path -LiteralPath $Folder).Path.TrimEnd("\")
    foreach ($file in @(Get-ChildItem -LiteralPath $root -Recurse -File -Force)) {
        $inFolder = $file.FullName.Substring($root.Length).TrimStart("\")
        try {
            $held = $byteForByte.GetString([System.IO.File]::ReadAllBytes($file.FullName))
        } catch {
            $outcome.Unread.Add($inFolder)
            continue
        }
        $outcome.Files += 1
        $outcome.Bytes += $held.Length
        foreach ($form in $forms) {
            $hit = "'$($form.Text)' in $inFolder"
            if ($held.Contains($form.Form) -and -not $outcome.Found.Contains($hit)) {
                $outcome.Found.Add($hit)
            }
        }
    }
    return $outcome
}

# --- What the machine was doing beside a test ---------------------------------------------------------
#
# The waits of the scripts were chosen on a machine at rest. Where every processor is busy with
# other programs, the system WebView takes many times as long to end its processes: measured in
# step 8 of Phase 5B, 15 to more than 25 seconds where the same machine at rest takes one or
# two, with the page's process put to the lowest priority and given no processor time
# (docs/roadmap.md, D93). So a run that fails says how busy the processors were, and whoever
# reads it can tell a busy machine from a fault. Nothing is said in a run that passes, and no
# wait is made longer by any of this.

# The time the processors of this machine have been idle, as they count it themselves, and the
# moment of the reading. Two readings give how busy they were in between. $null where the
# system does not say.
function Get-MachineReading {
    try {
        $all = Get-CimInstance -ClassName Win32_PerfRawData_PerfOS_Processor -Filter "Name='_Total'" -ErrorAction Stop
        return [pscustomobject]@{ Idle = [double]$all.PercentProcessorTime; Clock = [double]$all.Timestamp_Sys100NS }
    } catch {
        return $null
    }
}

# How busy the processors were between two readings: a whole number of percent of all of them,
# with every program on the machine counted, this test and what it started among them. $null
# where one of the readings is missing.
function Get-MachineLoad {
    param($Before, $After)
    if ($null -eq $Before -or $null -eq $After) {
        return $null
    }
    $elapsed = $After.Clock - $Before.Clock
    if ($elapsed -le 0) {
        return $null
    }
    $busy = 100 * (1 - (($After.Idle - $Before.Idle) / $elapsed))
    return [int][Math]::Round([Math]::Max(0, [Math]::Min(100, $busy)))
}

# The reading every later one is compared with: taken when a script makes its list of checks.
$script:MachineReadingAtTheStart = $null

# Says how busy the processors are right now, over half a second, and how busy they have been
# since the script began. Says nothing where the system does not say.
function Write-MachineLoad {
    $first = Get-MachineReading
    Start-Sleep -Milliseconds 500
    $second = Get-MachineReading
    $now = Get-MachineLoad -Before $first -After $second
    if ($null -eq $now) {
        return
    }
    $said = "the processors of this machine, every program on it counted: $now % busy just now"
    $sinceTheStart = Get-MachineLoad -Before $script:MachineReadingAtTheStart -After $second
    if ($null -ne $sinceTheStart) {
        $said += ", $sinceTheStart % since this script began"
    }
    Write-Host "          $said"
}

# Collects named checks and prints them as they are made.
function New-CheckList {
    $script:MachineReadingAtTheStart = Get-MachineReading
    return [pscustomobject]@{
        Passed   = 0
        Failed   = 0
        Failures = (New-Object System.Collections.Generic.List[string])
        # How many of the checks that failed were followed by a word on the machine's load.
        LoadSaid = 0
    }
}

function Add-Check {
    param(
        [Parameter(Mandatory)]$List,
        [Parameter(Mandatory)][string]$Name,
        [Parameter(Mandatory)][bool]$Passed,
        [string]$Detail = ""
    )
    # What a check says is printed, and what is printed may be kept with a report.
    $Name = Hide-UserFolder $Name
    $suffix = ""
    if ($Detail) {
        $suffix = "  ($(Hide-UserFolder $Detail))"
    }
    if ($Passed) {
        $List.Passed += 1
        Write-Host "ok    $Name$suffix"
    } else {
        $List.Failed += 1
        $List.Failures.Add($Name)
        Write-Host "FAIL  $Name$suffix"
        # What the machine was doing at that moment, for the first checks that fail: a run in
        # which everything fails is not held up by it.
        if ($List.LoadSaid -lt 3) {
            $List.LoadSaid += 1
            Write-MachineLoad
        }
    }
}

function Complete-CheckList {
    param(
        [Parameter(Mandatory)]$List,
        [Parameter(Mandatory)][string]$Title
    )
    $total = $List.Passed + $List.Failed
    if ($List.Failed -eq 0) {
        Write-Host "${Title}: passed ($total checks)"
        return 0
    }
    Write-Host "${Title}: $($List.Failed) of $total checks failed"
    return 1
}
