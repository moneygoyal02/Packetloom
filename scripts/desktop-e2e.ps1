<#
.SYNOPSIS
    Drives the built program through its window, end to end, against the engine's test server.

.DESCRIPTION
    The end-to-end tests of the interface (docs/phase-5b-plan.md, Decision A and section 7): the
    release program with the engine inside, on a folder of its own, beside the engine's test
    server on the loopback interface, which a user may name as a source. The window is read and
    operated through UI Automation, as in scripts\smoke-test.ps1, so the test sees and presses
    what a screen reader user would. The steps of Phase 5B put their parts into it as the window
    learns them: the list, the commands for downloads and the dialogs that add are here; the
    answers and the settings follow.

    What it holds so far:

      - Two test servers start. One serves a file that takes a quarter of an hour at the rate it
        is served at, so that the download of it is at work for as long as the test runs. The
        other is for the downloads that are at rest when the program starts.
      - A list is put on record before the program starts, through the engine's own service
        (`packetloom-engine serve`) on the data folder of this run: ninety-six downloads that are paused
        from the start, two that are fetched to their end, one the server answers with "not
        found", and last the one that stays at work. The service queues that one again when it
        ends. The window adds downloads in a run of its own, further down.
      - The program starts on the folder of this run, and its window connects to the engine,
        which has taken up the download. The status bar says that one download is at work, and
        shows a rate: numbers the page can only have from the engine.
      - The list shows the hundred downloads, the newest first: the one at work with its size,
        how far it is, its rate and the time it still takes, then the failed one, the two
        complete ones and the paused ones. The groups beside it count them as the engine does.
        Of the hundred rows only those on screen and a few beside them are in the document.
      - The window is minimised and brought back. The download goes on meanwhile; the page asks
        for nothing and is sent nothing while nobody can see it, and follows the numbers again
        when it is seen. The program's delivery report says what was handed to the window in
        each second, and is laid beside the moments at which the script minimised the window
        and brought it back; the program's log says that it told its page each time. Given the
        keys, the list names the row they are on, as a screen reader is told, and that row has
        them again when the window is back. For these checks the window takes the keys for two
        moments, and what had them before gets them back.
      - The list is scrolled to its end and back; sorted by the head of a column, turned round by
        a second press and given its own order back by a third, with the head saying each time
        how the list is sorted, as a screen reader is told; searched, with the page saying how
        many downloads were found, and that none was; and shown by one of its groups. Scrolling
        the list and typing into the search field take the keys for a moment each, and what had
        them before gets them back.
      - The commands above the list say why they are not offered while nothing is selected. The
        row of the download at work is selected as a screen reader selects a row, and the
        download is paused, resumed, stopped and started with the buttons of the toolbar: its
        row and the status bar say each time where it is, the page says it to whoever listens
        and does not look, and each command is offered or says why it is not, by the state of
        the download. While the download is paused, the test server is asked for nothing and
        hands over nothing.
      - One of the two complete downloads is removed and its file kept, the other is removed
        with its file. The question names the download; its box for deleting the file is empty
        each time it is asked, also after it was ticked and the question answered with no; and
        of the files in the folder of the downloads only the one whose box was ticked is gone.
        The menu of the commands that have no button is opened and closed as a screen reader
        does it. With -Clipboard the address of a download is copied through that menu and
        looked for on the clipboard: the window takes the keys for it, what the clipboard held
        is put back, and a clipboard that holds something a script cannot read is left alone.
        Without the switch nothing touches the clipboard. Selecting a row and pressing a
        command can make the window take the keys for a moment each, and what had them before
        gets them back.
      - What the engine names for its database, its data, its log and its cache lies in the
        folder of this run, and nothing of it in the application's folder of the user.
      - A setting is changed through the window. Then the page is loaded again, with the button
        the window has for it: the new page begins in its first view, connects to the engine
        again and shows the setting, the list and the download at work, which it can only have
        read from the engine. The download went on while the page was away.
      - The program quits in order. Its log says that a page was loaded over another one, whose
        session with the engine ended, and says it once. Its delivery report says that the page
        asked for its events twice, once for each time it was loaded, and that nothing was sent
        to the window but the changed setting and what happened to the downloads: their
        numbers, their changes of state and the two removals.
      - The download is on record as queued again, with bytes it has fetched: the next start
        takes it up. The two that were removed are no longer on record, and the other
        ninety-seven are as they were. Started again on the same record, the program shows its
        window and its page connects; the engine finishes the file, which has the digest of its
        source and was served nothing it held already; and the window shows the download at the
        head of its list as complete, by the cells of its row. The three are judged each for
        itself. That run counts what it hands to its window too: when it has quit, its delivery
        report says whether the words of the download reached the window, and that none of them
        could not be handed over.
      - A second run of the program, on a folder of its own inside the folder of this test, with
        a long list: -Records downloads, 100,000 unless told otherwise, put on record paused, a
        thousand with each request. The list says it has all of them and shows the newest; no
        more rows are in the document than for a hundred; scrolled to its end and to its middle
        it shows the rows that stand there, each at its place; and it is sorted, searched and
        shown by a group as the short list was.
      - In that run a command is given for everything a search found, a thousand downloads that
        one button selects as a whole. The page says first how many downloads a command is for,
        which the engine counts: Pause is for none of them, and says so; Stop is for all of
        them and stops them; Remove takes them off the list, and asks with no box, since none
        of them has a file. The program quits in order, and the engine's own service counts what
        is left on record: every download but that thousand, paused as it was.
      - The first test server was asked for the file of its one download, and for nothing an
        engine must not ask. The second was asked nothing at all by the program: what is paused,
        complete or failed is left alone, in a list of a hundred and in the long one, and so is
        what is stopped or removed.
      - A third run of the program, on a record that holds no download, in a folder of its own
        and against a third test server: downloads are added through the window. The dialog
        for one address shows the folder the run names for downloads and says that it is a
        proposal; the server is asked about the file when the address field is left, and not
        before; another folder is chosen in the system's own dialog, which the page asks the
        shell for, and made the folder for downloads by its box. The download is added with a
        name, a digest, a user and a password, and its file is compared with what the server
        says it serves. The next dialog opens with that folder and with nothing else of the one
        before. An address that is on record is not added: the dialog says which download has
        it, and shows it in the list when asked. A download is added paused, with a user and a
        password that stay with it.
      - The dialog for many addresses reads a text file that is picked in the WebView's own
        file chooser, and more addresses that are put into its field. They are checked first,
        and no server is asked for it: each is listed with whether it would be taken and why
        not. One tick is taken away; what is left ticked is added and fetched, and nothing
        else.
      - A pair of streams is added through the Media dialog (Phase 9, subphase 9D), which asks
        for the words of the Media page to be acknowledged first and then looks the address up.
        The three tools of the media manager are the stand-in of the tests, copied under their
        names into a folder that is first on the PATH of that run, so that no real tool is
        fetched or started. The pair is fetched as two streams and merged, the row says so
        while it is, and the folder holds the merged file alone. Then the file is put into mkv
        from its details, by a job queued through Convert..., and its source is left as it was.
      - The two dialogs of the system come to the front for about a second each. Their fields
        and buttons are the system's classic controls, which answer no pattern of UI
        Automation to this script: it tells the field its text and the button that it was
        clicked, by the two window messages those patterns send. No key is pressed and the
        pointer is not moved; what a dialog lists of a folder is not read. What had the keys
        before gets them back, where the system lets it have them.
      - When that run has ended, its files are looked through for marked texts that were typed
        into the dialogs: the addresses, a query, the names, the folder, the users and the
        passwords. None of them is in the WebView's own files. The data folder holds the
        addresses, which are the record, and no user and no password as they were typed: those
        of the paused download are stored sealed, and the record says that they are there. The
        program's log names no user, no password and no query of an address. Nor do the
        WebView's files name the text file that was picked or the folder it was picked in: a
        WebView that is left to itself keeps that folder, and the program starts its own in the
        mode in which nothing of a session is written down.
      - The application's folder of the user is as it was before the test.

    Every run of the program keeps to a folder of this test's own, below target\tmp\desktop-runs
    (see scripts\smoke-test.ps1). A test that passes removes it; one that fails keeps it and
    says where it is. The long list takes about a quarter of a gibibyte of disk writes for
    100,000 downloads, most of it the engine's database.

    The program's window opens three times while this runs, and two dialogs of the system open
    above it for a moment each. Nothing is installed and no elevation is needed. Without -SkipBuild the test server and the harness are built first, as by the scripts
    of the engine; the program itself has to be built already (pnpm build).

    -Patience makes every wait that many times as long, for a machine that is slower than a
    developer's (see scripts\smoke-test.ps1). When a check fails, the test says what it can find
    out from outside about the program, and prints what the program wrote to its own log.

.EXAMPLE
    powershell -ExecutionPolicy Bypass -File scripts\desktop-e2e.ps1

.EXAMPLE
    powershell -ExecutionPolicy Bypass -File scripts\desktop-e2e.ps1 -SkipBuild -Patience 8

.EXAMPLE
    powershell -ExecutionPolicy Bypass -File scripts\desktop-e2e.ps1 -SkipBuild -Records 5000

.EXAMPLE
    powershell -ExecutionPolicy Bypass -File scripts\desktop-e2e.ps1 -SkipBuild -Clipboard
#>
[CmdletBinding()]
param(
    # How many times as long as on a developer's machine every wait may last.
    [ValidateRange(1, 60)][double]$Patience = 1,
    # How many downloads the long list of the second run holds: whole thousands, two of them at
    # the least, since one thousand is removed again, up to the million rows the list lays out.
    [ValidateRange(2000, 1000000)]
    [ValidateScript({
            if ($_ % 1000 -ne 0) {
                throw "-Records is a number of whole thousands: the downloads are added a thousand with each request."
            }
            $true
        })]
    [int]$Records = 100000,
    # Has the page copy an address to the clipboard, and looks for it there. What the clipboard
    # held is put back. Without this the clipboard of the machine is left alone.
    [switch]$Clipboard,
    # Use the test server as it was built before.
    [switch]$SkipBuild
)

. (Join-Path $PSScriptRoot "engine-common.ps1")
Set-Patience $Patience
$startedAt = [DateTime]::UtcNow
if ($Clipboard) {
    # The clipboard is read and given back through Windows Forms, on a thread of the kind the
    # clipboard of the system asks for. Windows PowerShell runs a script on one.
    Add-Type -AssemblyName System.Windows.Forms
    if ([Threading.Thread]::CurrentThread.GetApartmentState() -ne [Threading.ApartmentState]::STA) {
        throw "-Clipboard needs a single-threaded apartment: run this script with powershell.exe, or with pwsh -STA."
    }
}

$argumentsVariable = "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS"
if ([Environment]::GetEnvironmentVariable($argumentsVariable)) {
    throw "$argumentsVariable is set. The WebView would not be the one the program starts on its own. Clear it first."
}
Assert-ProgramNotRunning
# The program is looked for before anything is built or started.
$null = Get-ProgramPath
$programs = Build-EnginePrograms -Profile release -SkipBuild:$SkipBuild
# The stand-in of the tests for the tools of the media manager, which the third run is given as
# yt-dlp, FFmpeg and FFprobe (Phase 9, subphase 9D): no real tool is fetched or started.
$standIn = Get-MediaStandIn -SkipBuild:$SkipBuild

$checks = New-CheckList
Add-PatienceCheck $checks $PSBoundParameters
# What the application's folder of the user looks like before anything is started.
$ownBefore = Get-OwnFolderState
$folders = New-RunFolders -Name "e2e"
$deliveryReport = Join-Path $folders "delivery-report.json"
# The fifth run of the program keeps to a folder of this name inside the folder of the test.
$sixBelow = "queues"
# The second run of the program keeps to a folder of this name inside the folder of the test.
$longBelow = "long-list"
# And the third, in which downloads are added through the window, to this one.
$addBelow = "adding"
# And the fourth, in which the settings are changed through their pages, to this one.
$setBelow = "settings"

# How often an event of one name was handed to a window, and how often it could not be, as a
# delivery report has it. A name that is not in the report was never sent.
function Get-Delivered {
    param([Parameter(Mandatory)]$Report, [Parameter(Mandatory)][string]$Name)
    $row = @($Report.events | Where-Object { $_.event -eq $Name }) | Select-Object -First 1
    if ($null -eq $row) {
        return [pscustomobject]@{ Delivered = 0; NotDelivered = 0 }
    }
    return [pscustomobject]@{ Delivered = [long]$row.delivered; NotDelivered = [long]$row.not_delivered }
}

# What a delivery report says was handed to a window in the whole seconds between two moments,
# of events of one name or of every name: how many seconds those are, and how many events. The
# moments are in milliseconds since 1970, by the clock of the system, as the report's seconds are.
function Get-HandedOver {
    param(
        [Parameter(Mandatory)]$Report,
        [Parameter(Mandatory)][long]$From,
        [Parameter(Mandatory)][long]$To,
        [string]$Name = ""
    )
    $first = [long][Math]::Ceiling($From / 1000.0)
    $last = [long][Math]::Floor($To / 1000.0) - 1
    $delivered = 0L
    foreach ($row in @($Report.seconds)) {
        $second = [long]$row.unix_s
        if ($second -ge $first -and $second -le $last -and ($Name -eq "" -or $row.event -eq $Name)) {
            $delivered += [long]$row.delivered
        }
    }
    return [pscustomobject]@{ Seconds = [Math]::Max(0L, $last - $first + 1); Delivered = $delivered }
}

function Get-UnixMilliseconds {
    return [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()
}

# The name of the row at a place as the WebView makes it from the cells, which the script does
# not judge by (Get-ListRowText in common.ps1): read beside the cells, for the record of what
# the WebView of this machine does with it.
function Get-RowNameSaid {
    param([Parameter(Mandatory)]$Window, [Parameter(Mandatory)][int]$Position)
    try {
        $row = Find-PageElementById -Window $Window -Id "downloads-row-$Position"
        if ($null -eq $row) {
            return 'no such row is in the document'
        }
        return ("$($row.Current.Name)" -replace '\s+', ' ').Trim()
    } catch {
        return "the name could not be read: $($_.Exception.Message)"
    }
}

# The version of the WebView2 runtime this machine has, as its installer records it.
function Get-WebViewRuntimeVersion {
    foreach ($key in @(
            'HKLM:\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}',
            'HKLM:\SOFTWARE\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}',
            'HKCU:\SOFTWARE\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}')) {
        try {
            $version = (Get-ItemProperty -Path $key -ErrorAction Stop).pv
            if ($version) {
                return "$version"
            }
        } catch {
        }
    }
    return 'not recorded'
}

# Where the keys go at this moment: what kind of element has them, what it is called and what
# its name in the document is, and whether it belongs to the program, which is its own process
# and those of its WebView.
function Get-KeyboardFocus {
    param([Parameter(Mandatory)][System.Diagnostics.Process]$Program)
    try {
        $focused = [System.Windows.Automation.AutomationElement]::FocusedElement
        $identity = Get-PageIdentity -Element $focused
        if ($null -eq $identity) { throw 'No readable focused element.' }
        $kind = $identity.Kind
        $owner = [int]$focused.Current.ProcessId
        $ofTheProgram = $owner -eq $Program.Id -or @(Get-WebViewProcesses | Where-Object { [int]$_.ProcessId -eq $owner }).Count -gt 0
        $called = ($identity.Name -replace "\s+", " ").Trim()
        return [pscustomobject]@{ On = "$kind '$called'"; Id = "$($focused.Current.AutomationId)"; OfTheProgram = $ofTheProgram }
    } catch {
        return [pscustomobject]@{ On = "nothing that can be read"; Id = ""; OfTheProgram = $false }
    }
}

# Whether a row of the list has the keys, as a screen reader is told. The table has the focus
# and names the row the keys are on, so that row is the one that reports them.
function Test-RowHasTheKeys {
    param([Parameter(Mandatory)]$Window, [Parameter(Mandatory)][int]$Position)
    try {
        $row = Find-PageElementById -Window $Window -Id "downloads-row-$Position"
        return $null -ne $row -and [bool]$row.Current.HasKeyboardFocus
    } catch {
        # The row was being drawn again while it was asked.
        return $false
    }
}

# Whether the rows of the list from a place on say what is expected of them: one pattern for
# each row, in their order. `Rows` are rows as Get-ListRows returns them.
function Test-RowsFrom {
    param(
        [object[]]$Rows = @(),
        [Parameter(Mandatory)][int]$From,
        [Parameter(Mandatory)][string[]]$Patterns
    )
    for ($index = 0; $index -lt $Patterns.Count; $index++) {
        $place = $From + $index
        $row = @($Rows | Where-Object { $_.Position -eq $place }) | Select-Object -First 1
        if ($null -eq $row -or "$($row.Text)" -notmatch $Patterns[$index]) {
            return $false
        }
    }
    return $true
}

# The rows of the list that are in the document, in a line: what a check says it saw.
function Get-RowsSaid {
    param([Parameter(Mandatory)]$Window, [int]$Most = 4)
    try {
        $inDocument = @(Get-ListRows -Window $Window)
    } catch {
        return "the list could not be read"
    }
    if ($inDocument.Count -eq 0) {
        return "no row is in the document"
    }
    $said = @($inDocument | Select-Object -First $Most | ForEach-Object { "$($_.Position): $($_.Text)" })
    return "$($said -join ' | ') ... $($inDocument.Count) rows in the document, the places $($inDocument[0].Position) to $($inDocument[$inDocument.Count - 1].Position)"
}

# What a download of the long list is called at the end of its address: the thousand it was
# added with, and its place among them.
$partName = "part-{0:d3}-{1:d4}.bin"

# The name of a download of the long list by the order it was added in, counted from 0.
function Get-PartName {
    param([Parameter(Mandatory)][int]$Index)
    return $partName -f [int][Math]::Floor($Index / 1000.0), ($Index % 1000)
}

# Whether each of these rows of the long list says what stands at its place: the name of its
# download, and that it is paused. The list has the newest first by itself, so the download that
# was added last stands at place 0; with -OldestFirst the one that was added first does.
function Test-PartRows {
    param(
        [object[]]$Rows = @(),
        [Parameter(Mandatory)][int]$Count,
        [switch]$OldestFirst
    )
    if ($Rows.Count -eq 0) {
        return $false
    }
    foreach ($row in $Rows) {
        $index = $Count - 1 - $row.Position
        if ($OldestFirst) {
            $index = $row.Position
        }
        if ($index -lt 0 -or "$($row.Text)" -ne "$(Get-PartName $index) Paused") {
            return $false
        }
    }
    return $true
}

# Puts downloads on record through the engine's service, paused from the start, the addresses of
# one request at a time. Returns how many the service says it added.
function Add-PausedDownloads {
    param(
        [Parameter(Mandatory)]$Service,
        [Parameter(Mandatory)][string[]]$Addresses,
        [Parameter(Mandatory)][string]$Folder
    )
    $answer = Get-ServiceResult -Service $Service -Method "downloads.add_batch" -Params @{
        urls    = $Addresses
        options = @{ folder = $Folder; start_paused = $true }
    }
    return @($answer.items | Where-Object { (Get-JsonField $_ "outcome") -eq "added" }).Count
}

# How many requests a test server has been asked so far.
function Get-ServerRequests {
    param([Parameter(Mandatory)]$Server)
    return [long]((Send-ServerLine -Server $Server -Line "account") | ConvertFrom-Json).requests
}

# What the clipboard holds, in every form a script can read it in, kept so that it can be put
# back: in how many forms, and how many forms could not be read. Nothing of it is printed.
function Get-ClipboardHeld {
    $kept = New-Object System.Windows.Forms.DataObject
    $forms = 0
    $notRead = 0
    $holds = [System.Windows.Forms.Clipboard]::GetDataObject()
    if ($null -ne $holds) {
        foreach ($form in $holds.GetFormats($false)) {
            try {
                $value = $holds.GetData($form, $false)
                if ($null -eq $value) {
                    $notRead += 1
                } else {
                    $kept.SetData($form, $false, $value)
                    $forms += 1
                }
            } catch {
                $notRead += 1
            }
        }
    }
    return [pscustomobject]@{ Data = $kept; Forms = $forms; NotRead = $notRead }
}

# Puts back what Get-ClipboardHeld kept. A clipboard that held nothing is emptied again.
function Restore-ClipboardHeld {
    param([Parameter(Mandatory)]$Held)
    if ($Held.Forms -gt 0) {
        [System.Windows.Forms.Clipboard]::SetDataObject($Held.Data, $true)
    } else {
        [System.Windows.Forms.Clipboard]::Clear()
    }
}

# A whole number as the page writes it, with a comma between its thousands, on every machine.
function Get-CountSaid {
    param([Parameter(Mandatory)][long]$Count)
    return $Count.ToString("N0", [Globalization.CultureInfo]::InvariantCulture)
}

# The file of the first test server: a quarter of a gibibyte, at a quarter of a mebibyte a
# second. The download of it is at work for as long as this test runs, on any machine.
$fileSize = 268435456
$fileRate = 262144
# The file of the second: small enough to be fetched to its end in a moment.
$smallSize = 65536
# A rate as the status bar writes it.
$rateText = '^\d+(\.\d)? (B|KiB|MiB|GiB)/s$'
# The row of the download at work, as the list writes it: its name, its size, how far it is, its
# rate, the time it still takes, and its state.
$atWorkRow = '^from-the-test-server\.bin 256 MiB \d+ % \d+(\.\d)? (B|KiB|MiB)/s \d+:\d\d(:\d\d)? Fetching$'
# The first rows of the list of a hundred in its own order, the newest first.
$ownOrder = @(
    $atWorkRow,
    '^404 Failed$',
    '^report\.pdf 64\.0 KiB 100 % Completed$',
    '^notes\.txt 64\.0 KiB 100 % Completed$',
    '^holiday-096\.jpg Paused$',
    '^holiday-095\.jpg Paused$'
)
# And when the two complete ones have been removed.
$orderLeft = @(
    $atWorkRow,
    '^404 Failed$',
    '^holiday-096\.jpg Paused$',
    '^holiday-095\.jpg Paused$'
)
# The most rows of the list that may be in the document at a time. The window as the program
# opens it shows some twelve rows below the line of the commands, and the page keeps six more
# on each side of them.
$mostInDocument = 60
# How long the service of the engine may take to say that a download has reached a state.
$eventSeconds = [int][Math]::Ceiling((Get-Patient 30000) / 1000)
$searchField = "Search the downloads"

# What the third run types into the dialogs that add: texts that stand nowhere else, so that
# the files of the run can be looked through for them afterwards. A part of an address, the
# query of one, the name of a file, the page an address was found on, the folder that is chosen
# for downloads, the line of a text file that is no address, two users and two passwords; and
# the folder and the name of the text file that is picked.
$markPath = "marked-path-7q4z"
$markQuery = "marked-query-7q4z"
$markName = "marked-name-7q4z.bin"
$markReferrer = "marked-referrer-7q4z"
$markFolder = "marked-folder-7q4z"
$markLine = "marked-line-7q4z"
$markUser = "marked-user-7q4z"
$markPassword = "marked-password-7q4z"
$markUserOfMany = "marked-user-of-many-7q4z"
$markPasswordOfMany = "marked-password-of-many-7q4z"
$markListFolder = "marked-list-folder-7q4z"
$markListName = "marked-list-name-7q4z"
# The file the third test server serves: a mebibyte, fetched in a moment.
$addSize = 1048576
# The box of the dialogs that add which makes the folder they show the folder for downloads.
$rememberBox = "Use this folder for the downloads that follow"

# The fifth run (Phase 6, subphase 6F): the file its server serves, sixteen mebibytes, so that
# a limit on the rate can be measured on it and a download is still in the middle when its
# queue is stopped; the limit, as it is typed and as the status bar writes it; and how long the
# rate is measured over.
$sixSize = 16777216
$sixLimitKib = 512
# As the page writes a rate: whole units from a hundred of the unit on, one digit behind the
# point below that (`formatBytes` in apps/desktop/src/state/format.ts): "512 KiB/s", "2.0 MiB/s".
$sixLimitText = '512 KiB/s'
$sixMeasureSeconds = 20
# The schedule's name is marked like the texts typed into the dialogs, so that the files of the
# run can be looked through for it afterwards.
$sixSchedule = 'Soon-7q4z'

# Named before anything can fail, for what is said about a run that stopped early.
$server = $null
$small = $null
$addServer = $null
$setServer = $null
$setProxy = $null
$sixServer = $null
$service = $null
$program = $null
$window = $null
$longStarted = $false
$addStarted = $false
$setStarted = $false
$sixStarted = $false
try {
    # --- The test servers ----------------------------------------------------------------------
    $server = Start-FaultServer -Path $programs.Server -Arguments @("--size", "$fileSize", "--rate-total", "$fileRate")
    $serves = $server.Info
    Add-Check $checks "the test server listens on the loopback interface and says what it serves" (
        "$($serves.address)" -match '^127\.0\.0\.1:\d+$' -and [long]$serves.size -eq $fileSize -and
        "$($serves.sha256)" -match '^[0-9a-f]{64}$') "$($serves.size) bytes at $($serves.address), at most $fileRate a second"
    # A second one, for the downloads that are at rest when the program starts: two small files
    # that are fetched to their end, an address it answers with "not found", and the addresses
    # of the downloads that are put on record paused. What it was asked is counted, and laid
    # beside what it was asked when the test is over.
    $small = Start-FaultServer -Path $programs.Server -Arguments @("--size", "$smallSize")
    $atRest = "http://$($small.Info.address)"

    # --- A list is put on record before the program starts -------------------------------------
    # A list of a hundred downloads, in states a window does not bring about in a moment. The
    # engine's own service puts it on record, on the data folder the program is about to use:
    # what it leaves there is what the program's engine finds.
    $data = Join-Path $folders "data"
    $destination = Join-Path $folders "downloads"
    $null = New-Item -ItemType Directory -Force -Path $destination
    $service = Start-EngineService -Path $programs.Harness -DataDir $data
    $null = Send-ServiceHello -Service $service
    # To the servers of the script, whatever this machine is set to. The setting is on record.
    $null = Get-ServiceResult -Service $service -Method "settings.set" -Params @{ engine = @{ proxy = @{ kind = "none" } } }
    $null = Get-ServiceResult -Service $service -Method "events.subscribe" -Params @{ topics = @("downloads") }
    # Ninety-six that are paused from the start, the oldest of the list.
    $holidays = @(foreach ($number in 1..96) { "$atRest/files/holiday-{0:d3}.jpg" -f $number })
    $putPaused = Add-PausedDownloads -Service $service -Addresses $holidays -Folder $destination
    # Two that are fetched to their end.
    $fetchedWhole = 0
    foreach ($name in @("notes.txt", "report.pdf")) {
        $whole = Get-ServiceResult -Service $service -Method "downloads.add" -Params @{
            url     = "$atRest/files/$name"
            options = @{ folder = $destination }
        }
        $done = Wait-ServiceEvent -Service $service -Name "download.updated" -Id ([long]$whole.id) -State "completed" -TimeoutSeconds $eventSeconds
        if ($null -ne $done) {
            $fetchedWhole += 1
        }
    }
    # One the server answers with "not found".
    $refused = Get-ServiceResult -Service $service -Method "downloads.add" -Params @{
        url     = "$atRest/status/404"
        options = @{ folder = $destination }
    }
    $failed = Wait-ServiceEvent -Service $service -Name "download.updated" -Id ([long]$refused.id) -State "failed" -TimeoutSeconds $eventSeconds
    # And last, so that it is the newest, the one that is at work while this test runs.
    $added = Get-ServiceResult -Service $service -Method "downloads.add" -Params @{
        url     = $serves.url
        options = @{ folder = $destination; file_name = "from-the-test-server.bin" }
    }
    $id = [long]$added.id
    $fetched = Wait-ServiceEvent -Service $service -Name "download.updated" -Id $id -State "downloading" -TimeoutSeconds $eventSeconds
    $counted = Get-ServiceResult -Service $service -Method "downloads.counts"
    $ended = Stop-EngineService -Service $service
    # The service has ended: what it said last is looked through, and nothing is waited for.
    $queued = Wait-ServiceEvent -Service $service -Name "download.updated" -Id $id -State "queued" -TimeoutSeconds 1
    $service = $null
    Add-Check $checks "a hundred downloads are on record before the program starts: ninety-six paused, two complete, one failed, and one at work" (
        $putPaused -eq 96 -and $fetchedWhole -eq 2 -and $null -ne $failed -and [long]$counted.all -eq 100 -and
        [long]$counted.paused -eq 96 -and [long]$counted.completed -eq 2 -and [long]$counted.failed -eq 1 -and
        [long]$counted.downloading -eq 1) "all $($counted.all); paused $($counted.paused); completed $($counted.completed); failed $($counted.failed); downloading $($counted.downloading)"
    Add-Check $checks "the engine's service fetched the newest of them for a moment and queued it again as it ended" (
        $null -ne $fetched -and $null -ne $queued -and $ended.ExitCode -eq 0) "number $id; the service ended with exit code $($ended.ExitCode)"
    # What the second server was asked so far. The program must not ask it anything.
    $askedAtRest = Get-ServerRequests -Server $small

    # --- Start ---------------------------------------------------------------------------------
    $watch = [Diagnostics.Stopwatch]::StartNew()
    $program = Start-Program -Arguments @("--delivery-report", $deliveryReport)
    $window = Wait-MainWindow -ProcessId $program.Id
    Add-Check $checks "the program starts and shows its window" ($null -ne $window) "$($watch.ElapsedMilliseconds) ms"
    if ($null -eq $window) {
        throw "The program showed no window."
    }
    $status = Wait-EngineStatus -Window $window
    $said = "nothing"
    if ($status) {
        $said = "$status"
    }
    Add-Check $checks "the interface connects to the engine" ([bool]$status) "$said, $($watch.ElapsedMilliseconds) ms after the start"
    if (-not $status) {
        throw "The interface did not connect to the engine."
    }

    # --- The download at work, in the status bar -----------------------------------------------
    $atWork = Wait-StatusBarText -Window $window -Pattern '^1 at work, 0 waiting$' -TimeoutMilliseconds 15000
    Add-Check $checks "the status bar says that one download is at work: the engine took up what was on record, and the page had it counted" (
        [bool]$atWork) "$($watch.ElapsedMilliseconds) ms after the start"
    $rate = Wait-StatusBarText -Window $window -Pattern $rateText -TimeoutMilliseconds 10000
    Add-Check $checks "beside it the status bar shows a rate, which the page can only have from the numbers the engine sends" (
        [bool]$rate) "$rate"

    # --- The list, as the window shows it at first ---------------------------------------------
    $shownFirst = @(Wait-ListRows -Window $window -TimeoutMilliseconds 15000 -Holds {
            param($shown)
            Test-RowsFrom -Rows $shown -From 0 -Patterns $ownOrder
        })
    $rowsSaid = Get-ListRowCount -Window $window
    Add-Check $checks "the list says it has the hundred downloads that are on record" ($rowsSaid -eq 100) "rows it says it has: $rowsSaid"
    Add-Check $checks "it shows them the newest first: the one at work with its size, how far it is, its rate and the time it still takes; the failed one; the two complete ones; and the paused ones" (
        $shownFirst.Count -gt 0) (Get-RowsSaid -Window $window -Most 5)
    Add-Check $checks "of the hundred rows, those on screen and a few beside them are in the document, and no more" (
        $shownFirst.Count -ge 10 -and $shownFirst.Count -le $mostInDocument) "$($shownFirst.Count) rows in the document"
    $texts = Get-PageTexts -Window $window
    $groups = @("All 100", "At work 1", "Waiting 0", "Paused 96", "Waits for you 0", "Failed 1", "Completed 2")
    $groupsShown = @($groups | Where-Object { $texts -contains $_ })
    Add-Check $checks "the groups beside the list count the downloads as the engine does" (
        $groupsShown.Count -eq $groups.Count) "$($groupsShown -join '; ')"

    # --- The command-line client, against the engine of this run (Phase 7, subphase 7C) --------
    # The client reaches the engine the program started beside itself, at the endpoint named for
    # the folder of this run, shakes hands with the role cli, and counts what the window counts.
    $cliStatus = Invoke-Cli -Arguments @("status", "--json")
    $cliSaid = "exit $($cliStatus.ExitCode); $(@($cliStatus.Lines + $cliStatus.Errors) -join ' | ')"
    Add-Check $checks "the command-line client reaches the engine of this run at its endpoint, with the role cli, and the engine says its protocol and its folders" (
        $cliStatus.ExitCode -eq 0 -and $null -ne $cliStatus.Json -and
        [int]$cliStatus.Json.hello.protocol -eq 1 -and "$($cliStatus.Json.hello.role)" -eq "cli" -and
        "$($cliStatus.Json.info.paths.data_dir)".StartsWith((Get-RunFolders))) $cliSaid
    $cliPaused = Invoke-Cli -Arguments @("list", "--state", "paused", "--length", "0", "--json")
    Add-Check $checks "the client counts the paused downloads as the groups beside the list do" (
        $cliPaused.ExitCode -eq 0 -and $null -ne $cliPaused.Json -and [int]$cliPaused.Json.matching -eq 96) (
        "exit $($cliPaused.ExitCode); $(@($cliPaused.Lines + $cliPaused.Errors) -join ' | ')")

    # --- Seen, minimised, and seen again -------------------------------------------------------
    # The moments are kept, and laid beside the program's delivery report when it has ended.
    $seenFrom = Get-UnixMilliseconds
    Start-Sleep -Milliseconds 3500
    $seenTo = Get-UnixMilliseconds
    # The list is given the keys, to see where they are when the window is back. The table has
    # the focus and names the row the keys are on, its first. It has them for as short a time as
    # this takes, a moment before the window goes away and a moment after it is back: on a
    # machine somebody works at, every key that person presses meanwhile goes to this window.
    # What has the keys now gets them back.
    $before = Get-HolderOfTheKeys
    $hadTheKeys = $false
    $keysGiven = $null
    try {
        (Get-ListGrid -Window $window).SetFocus()
        $hadTheKeys = [bool](Wait-Until -TimeoutMilliseconds 2000 -Condition { Test-RowHasTheKeys -Window $window -Position 0 })
        $keysGiven = Get-KeyboardFocus -Program $program
    } catch {
        # A system that lets no script move the keys says so here, and the checks below say
        # that they could not judge.
        Write-Host "  the keys could not be given to the list: $_"
    }
    $servedBefore = Get-ServedBytes -Server $server
    Set-WindowMinimized -Window $window
    $minimisedAt = Get-UnixMilliseconds
    # The page hears that it cannot be seen, and tells the engine to stop sending: a moment.
    Start-Sleep -Milliseconds (Get-Patient 1500)
    $stateAtFirst = Get-WindowVisualState -Window $window
    $unseenFrom = Get-UnixMilliseconds
    Start-Sleep -Milliseconds 4500
    $unseenTo = Get-UnixMilliseconds
    $stateAtLast = Get-WindowVisualState -Window $window
    $servedAfter = Get-ServedBytes -Server $server
    Set-WindowRestored -Window $window
    # The page was hidden and shown again by the program itself, and has read its list again.
    # Whoever works with the keys must find them where they were: on the row of the list, and
    # not on a window that passes none of them on. Where the system does not give the window
    # the keys back at all, because it lets no script bring a window to the front, there is
    # nothing to judge.
    $backOnTheRow = [bool](Wait-Until -TimeoutMilliseconds 3000 -Condition { Test-RowHasTheKeys -Window $window -Position 0 })
    $keys = Get-KeyboardFocus -Program $program
    $givenBack = Set-HolderOfTheKeys -Holder $before
    # What the checks below say of a minimised window holds only if it was one all that time:
    # a key or a click that was meant for another window can bring this one back.
    Add-Check $checks "the window is minimised, and stays so until this script brings it back" (
        $stateAtFirst -eq "Minimized" -and $stateAtLast -eq "Minimized") "a moment after: $stateAtFirst; before it is brought back: $stateAtLast"
    $expected = [long](($unseenTo - $minimisedAt) / 1000.0 * $fileRate)
    Add-Check $checks "the download goes on while the window is minimised" (
        ($servedAfter - $servedBefore) -ge ($expected / 2)) "$($servedAfter - $servedBefore) bytes in $($unseenTo - $minimisedAt) ms; at the rate of the server about $expected"
    # The table takes the focus and names the row the keys are on. A page that took the keys
    # and names no row has lost them for whoever listens to a screen reader. Where the keys
    # stayed with another program, because the system lets no script move them, nothing is
    # judged.
    $tookTheKeys = $null -ne $keysGiven -and $keysGiven.OfTheProgram
    $namedRow = "not judged: the keys stayed with another program"
    if ($tookTheKeys) {
        $namedRow = "the keys were on $($keysGiven.On), which the document calls '$($keysGiven.Id)'"
    }
    Add-Check $checks "given the keys, the list names the row they are on: its first" ($hadTheKeys -or -not $tookTheKeys) $namedRow
    $judged = $hadTheKeys -and $keys.OfTheProgram
    $verdict = "not judged: the keys are with another program"
    if ($judged) {
        $verdict = "the keys are on $($keys.On), which the document calls '$($keys.Id)'"
    } elseif (-not $hadTheKeys) {
        $verdict = "not judged: no row of the list had the keys before"
    }
    Add-Check $checks "brought back, the keys are where they were: on the row of the list that had them" (
        $backOnTheRow -or -not $judged) "$verdict; given back to what had them before: $givenBack"
    $rateAgain = Wait-StatusBarText -Window $window -Pattern $rateText -TimeoutMilliseconds 10000
    $stillAtWork = Wait-StatusBarText -Window $window -Pattern '^1 at work, 0 waiting$' -TimeoutMilliseconds 5000
    $rowAgain = Wait-ListRow -Window $window -Position 0 -Pattern $atWorkRow -TimeoutMilliseconds 10000
    Add-Check $checks "brought back, the window shows the download at work and a rate again, in the status bar and in its row" (
        [bool]$rateAgain -and [bool]$stillAtWork -and [bool]$rowAgain) "$stillAtWork; $rateAgain; $rowAgain"
    $seenAgainFrom = Get-UnixMilliseconds
    Start-Sleep -Milliseconds 3500
    $seenAgainTo = Get-UnixMilliseconds

    # --- The list is scrolled ------------------------------------------------------------------
    # As a screen reader's scroll command does it. The rows that come on screen are read from
    # the engine if the page does not hold them, and the rows that go off it leave the document.
    $watch.Restart()
    Set-ListScroll -Window $window -Percent 100
    $lastRow = Wait-ListRow -Window $window -Position 99 -Pattern '^holiday-001\.jpg Paused$'
    $scrolledIn = $watch.ElapsedMilliseconds
    $atTheEnd = @(Get-ListRows -Window $window)
    $firstAtTheEnd = -1
    if ($atTheEnd.Count -gt 0) {
        $firstAtTheEnd = $atTheEnd[0].Position
    }
    Add-Check $checks "scrolled to its end, the list shows its last row, the oldest download, and its first rows are no longer in the document" (
        [bool]$lastRow -and $firstAtTheEnd -gt 0 -and $atTheEnd.Count -le $mostInDocument) "$lastRow, after $scrolledIn ms; $($atTheEnd.Count) rows in the document, from the place $firstAtTheEnd"
    Set-ListScroll -Window $window -Percent 0
    $backAtTheTop = @(Wait-ListRows -Window $window -Holds {
            param($shown)
            Test-RowsFrom -Rows $shown -From 0 -Patterns $ownOrder
        })
    Add-Check $checks "scrolled back, it shows its first rows again" ($backAtTheTop.Count -gt 0) (Get-RowsSaid -Window $window -Most 2)

    # --- The list is sorted --------------------------------------------------------------------
    # The engine sorts, and the page orders nothing: the head of a column asks for the list
    # anew. What a head says of the sort is what a screen reader is told.
    $largestFirst = @(
        $atWorkRow,
        '^report\.pdf 64\.0 KiB 100 % Completed$',
        '^notes\.txt 64\.0 KiB 100 % Completed$',
        '^404 Failed$',
        '^holiday-096\.jpg Paused$'
    )
    Invoke-ListHead -Window $window -Column "size"
    $sortedDown = @(Wait-ListRows -Window $window -Holds {
            param($shown)
            Test-RowsFrom -Rows $shown -From 0 -Patterns $largestFirst
        })
    $saidDown = Get-ListHeadSort -Window $window -Column "size"
    Add-Check $checks "the head of the column Size, pressed, has the list sorted by size, the largest first: the download at work, the two complete ones, and then those whose size nobody knows" (
        $sortedDown.Count -gt 0 -and $saidDown -eq "descending") "$(Get-RowsSaid -Window $window -Most 4); the head says: '$saidDown'"
    Invoke-ListHead -Window $window -Column "size"
    $sortedUp = @(Wait-ListRows -Window $window -Holds {
            param($shown)
            Test-RowsFrom -Rows $shown -From 0 -Patterns @('^holiday-001\.jpg Paused$', '^holiday-002\.jpg Paused$', '^holiday-003\.jpg Paused$')
        })
    $saidUp = Get-ListHeadSort -Window $window -Column "size"
    Add-Check $checks "pressed again, it turns the list round: those whose size nobody knows first, the oldest of them at the top" (
        $sortedUp.Count -gt 0 -and $saidUp -eq "ascending") "$(Get-RowsSaid -Window $window -Most 3); the head says: '$saidUp'"
    Invoke-ListHead -Window $window -Column "size"
    $ownAgain = @(Wait-ListRows -Window $window -Holds {
            param($shown)
            Test-RowsFrom -Rows $shown -From 0 -Patterns $ownOrder
        })
    $saidThen = @("name", "size", "state" | ForEach-Object { Get-ListHeadSort -Window $window -Column $_ })
    $headsSaid = @($saidThen | ForEach-Object { "'$_'" }) -join ", "
    Add-Check $checks "pressed a third time, it gives the list its own order back, the newest first, and no head says that the list is sorted by its column" (
        $ownAgain.Count -gt 0 -and @($saidThen | Where-Object { $_ -ne "" }).Count -eq 0) "$(Get-RowsSaid -Window $window -Most 2); the heads of Name, Size and State say: $headsSaid"

    # --- The list is searched ------------------------------------------------------------------
    # The engine looks, in the names and in the addresses. The page says how many it found.
    Set-PageFieldText -Window $window -Name $searchField -Text "holiday-09"
    $found = Wait-PageText -Window $window -Pattern '^7 found$'
    $foundRows = @(Wait-ListRows -Window $window -Holds {
            param($shown)
            $shown.Count -eq 7 -and (Test-RowsFrom -Rows $shown -From 0 -Patterns @('^holiday-096\.jpg Paused$')) -and
            (Test-RowsFrom -Rows $shown -From 6 -Patterns @('^holiday-090\.jpg Paused$'))
        })
    $rowsFound = Get-ListRowCount -Window $window
    Add-Check $checks "a text put into the search field has the engine look for it: the seven downloads with it in their addresses are shown, and the page says that seven were found" (
        [bool]$found -and $foundRows.Count -eq 7 -and $rowsFound -eq 7) "$found; rows the list says it has: $rowsFound; $(Get-RowsSaid -Window $window -Most 2)"
    Set-PageFieldText -Window $window -Name $searchField -Text "no such download"
    $noneFound = Wait-PageText -Window $window -Pattern '^0 found$'
    $saysNone = Wait-PageText -Window $window -Pattern '^No download here has .no such download. in its name or its address\.$' -TimeoutMilliseconds 5000
    $rowsOfNone = Get-ListRowCount -Window $window
    Add-Check $checks "a text that no download has leaves the list with its heads and no row, and the page says that none was found" (
        [bool]$noneFound -and [bool]$saysNone -and $rowsOfNone -eq 0 -and @(Get-ListRows -Window $window).Count -eq 0) "$noneFound; rows the list says it has: $rowsOfNone"
    Set-PageFieldText -Window $window -Name $searchField -Text ""
    $allAgain = @(Wait-ListRows -Window $window -Holds {
            param($shown)
            (Get-ListRowCount -Window $window) -eq 100 -and (Test-RowsFrom -Rows $shown -From 0 -Patterns $ownOrder)
        })
    $stillSaysFound = @(Get-PageTexts -Window $window | Where-Object { $_ -match ' found$' })
    Add-Check $checks "the field emptied, the list shows all hundred again, and the page no longer says how many were found" (
        $allAgain.Count -gt 0 -and $stillSaysFound.Count -eq 0) (Get-RowsSaid -Window $window -Most 2)

    # --- The list is shown by a group ----------------------------------------------------------
    Invoke-PageButtonLike -Window $window -Pattern '^Completed 2$'
    $ofTheGroup = @(Wait-ListRows -Window $window -Holds {
            param($shown)
            $shown.Count -eq 2 -and (Test-RowsFrom -Rows $shown -From 0 -Patterns @('^report\.pdf 64\.0 KiB 100 % Completed$', '^notes\.txt 64\.0 KiB 100 % Completed$'))
        })
    $rowsOfTheGroup = Get-ListRowCount -Window $window
    $called = "$((Get-ListGrid -Window $window).Current.Name)"
    Add-Check $checks "a group chosen beside the list shows the downloads of that group, here the two complete ones, and the table is called by the group" (
        $ofTheGroup.Count -eq 2 -and $rowsOfTheGroup -eq 2 -and $called -eq "Completed downloads") "the table is called '$called'; rows it says it has: $rowsOfTheGroup"
    Invoke-PageButtonLike -Window $window -Pattern '^All 100$'
    $ofAll = @(Wait-ListRows -Window $window -Holds {
            param($shown)
            (Get-ListRowCount -Window $window) -eq 100 -and (Test-RowsFrom -Rows $shown -From 0 -Patterns $ownOrder)
        })
    $calledThen = "$((Get-ListGrid -Window $window).Current.Name)"
    Add-Check $checks "the first group shows all hundred again" ($ofAll.Count -gt 0 -and $calledThen -eq "All downloads") "the table is called '$calledThen'"

    # --- The commands: the download at work is paused, resumed, stopped and started ------------
    # A row is selected as a screen reader selects it, and a command is pressed as it presses a
    # button. A command that is not offered is a button all the same, and says why to whoever
    # asks it. Each press can make the window take the keys for a moment, and what had them
    # before gets them back.
    $toolbar = "Commands for downloads"
    $noneSelected = "No download is selected, and the keys are on none."
    $offers = Wait-PageCommands -Window $window -Kind "ToolBar" -Name $toolbar -Expected @{
        Start  = $noneSelected
        Pause  = $noneSelected
        Resume = $noneSelected
        Stop   = $noneSelected
        Remove = $noneSelected
        More   = ""
    }
    Add-Check $checks "with nothing selected, no command above the list is offered, and each says why to whoever asks it" $offers.Held $offers.Said
    Select-ListRow -Window $window -Position 0
    $oneSelected = Wait-PageText -Window $window -Pattern '^1 selected$' -TimeoutMilliseconds 5000
    $offers = Wait-PageCommands -Window $window -Kind "ToolBar" -Name $toolbar -Expected @{
        Start  = "Start does nothing for a download that is at work."
        Pause  = ""
        Resume = "Resume does nothing for a download that is at work."
        Stop   = ""
        Remove = ""
    }
    Add-Check $checks "the row of the download at work, selected as a screen reader selects a row, says that it is selected; Pause, Stop and Remove are offered for it, and Start and Resume say why they are not" (
        (Test-ListRowSelected -Window $window -Position 0) -and [bool]$oneSelected -and $offers.Held) "$oneSelected; $($offers.Said)"

    $watch.Restart()
    Invoke-PageCommand -Window $window -Name "Pause"
    $pausedRow = Wait-ListRow -Window $window -Position 0 -Pattern '^from-the-test-server\.bin 256 MiB \d+ % Paused$' -TimeoutMilliseconds 15000
    $pausedIn = $watch.ElapsedMilliseconds
    $noneAtWork = Wait-StatusBarText -Window $window -Pattern '^0 at work, 0 waiting$' -TimeoutMilliseconds 10000
    $noRate = Wait-Until -TimeoutMilliseconds 5000 -IntervalMilliseconds 100 -Condition {
        @(Get-StatusBarTexts -Window $window | Where-Object { $_ -match $rateText }).Count -eq 0
    }
    Add-Check $checks "Pause, pressed for it, pauses the download: its row says so, and the status bar says that none is at work and shows no rate" (
        [bool]$pausedRow -and [bool]$noneAtWork -and [bool]$noRate) "$pausedRow, $pausedIn ms after the press; $noneAtWork"
    $saidDone = Wait-PageText -Window $window -Pattern '^Pause: done for 1 download\.$' -TimeoutMilliseconds 5000
    $saidState = Wait-PageText -Window $window -Pattern '^from-the-test-server\.bin: Paused$' -TimeoutMilliseconds 5000
    Add-Check $checks "the page says both to whoever listens and does not look: what the command did, and the state the selected download has come to" (
        [bool]$saidDone -and [bool]$saidState) "'$saidDone'; '$saidState'"
    # What the server has handed over comes to rest a moment after the pause: the engine has
    # closed its connection. From then on a download that is paused asks for nothing.
    $servedPaused = Get-ServedBytes -Server $server
    for ($round = 0; $round -lt 20; $round++) {
        Start-Sleep -Milliseconds 300
        $servedNow = Get-ServedBytes -Server $server
        if ($servedNow -eq $servedPaused) {
            break
        }
        $servedPaused = $servedNow
    }
    $requestsPaused = Get-ServerRequests -Server $server
    Start-Sleep -Milliseconds 3000
    $servedLater = Get-ServedBytes -Server $server
    $requestsLater = Get-ServerRequests -Server $server
    Add-Check $checks "paused, the download asks its server for nothing: no request and not a byte more in three seconds" (
        $servedLater -eq $servedPaused -and $requestsLater -eq $requestsPaused) "served: $servedPaused bytes, and $servedLater three seconds later; requests: $requestsPaused, and $requestsLater later; a download at work would have had about $(3 * $fileRate) bytes more"
    $offers = Wait-PageCommands -Window $window -Kind "ToolBar" -Name $toolbar -Expected @{
        Start  = ""
        Pause  = "Pause does nothing for a download that is paused."
        Resume = ""
        Stop   = ""
        Remove = ""
    }
    Add-Check $checks "for the paused download Pause is no longer offered, and says why; Start, Resume, Stop and Remove are" $offers.Held $offers.Said

    $watch.Restart()
    Invoke-PageCommand -Window $window -Name "Resume"
    $resumedRow = Wait-ListRow -Window $window -Position 0 -Pattern $atWorkRow -TimeoutMilliseconds 20000
    $resumedIn = $watch.ElapsedMilliseconds
    $atWorkAgain = Wait-StatusBarText -Window $window -Pattern '^1 at work, 0 waiting$' -TimeoutMilliseconds 10000
    $servedMore = Wait-Until -TimeoutMilliseconds 10000 -IntervalMilliseconds 100 -Condition {
        (Get-ServedBytes -Server $server) -gt $servedLater
    }
    $requestsResumed = Get-ServerRequests -Server $server
    Add-Check $checks "Resume takes it up again: its row shows its numbers, the status bar says that one download is at work, and the server is asked again and hands over more" (
        [bool]$resumedRow -and [bool]$atWorkAgain -and [bool]$servedMore -and $requestsResumed -gt $requestsLater) "$resumedRow, $resumedIn ms after the press; $atWorkAgain; requests: $requestsLater while it was paused, $requestsResumed now"

    Invoke-PageCommand -Window $window -Name "Stop"
    $stoppedRow = Wait-ListRow -Window $window -Position 0 -Pattern '^from-the-test-server\.bin 256 MiB \d+ % Stopped$' -TimeoutMilliseconds 15000
    $noneAtWorkAgain = Wait-StatusBarText -Window $window -Pattern '^0 at work, 0 waiting$' -TimeoutMilliseconds 10000
    # A stopped download is counted with the paused ones: both rest until somebody starts them.
    $countedStopped = Wait-PageText -Window $window -Pattern '^Paused 97$' -TimeoutMilliseconds 5000
    Add-Check $checks "Stop stops it: its row says so, the status bar says that none is at work, and the group of the paused ones counts it" (
        [bool]$stoppedRow -and [bool]$noneAtWorkAgain -and [bool]$countedStopped) "$stoppedRow; $noneAtWorkAgain; $countedStopped"
    $offers = Wait-PageCommands -Window $window -Kind "ToolBar" -Name $toolbar -Expected @{
        Start  = ""
        Pause  = "Pause does nothing for a download that is stopped."
        Resume = "Resume does nothing for a download that is stopped. Start begins it again."
        Stop   = "Stop does nothing for a download that is stopped."
        Remove = ""
    }
    Add-Check $checks "for the stopped download Resume is not offered, and says that Start begins it again; Start is offered" $offers.Held $offers.Said

    $watch.Restart()
    Invoke-PageCommand -Window $window -Name "Start"
    $startedRow = Wait-ListRow -Window $window -Position 0 -Pattern $atWorkRow -TimeoutMilliseconds 20000
    $startedIn = $watch.ElapsedMilliseconds
    $atWorkOnceMore = Wait-StatusBarText -Window $window -Pattern '^1 at work, 0 waiting$' -TimeoutMilliseconds 10000
    $rateOnceMore = Wait-StatusBarText -Window $window -Pattern $rateText -TimeoutMilliseconds 10000
    Add-Check $checks "Start begins it again: its row shows its numbers, and the status bar one download at work and a rate" (
        [bool]$startedRow -and [bool]$atWorkOnceMore -and [bool]$rateOnceMore) "$startedRow, $startedIn ms after the press; $atWorkOnceMore; $rateOnceMore"

    # --- The commands: a download is removed, without its file and with it ---------------------
    # Remove asks one question with two answers of their own: whether the record goes, which is
    # its button, and whether the file of a completed download is deleted with it, which is a
    # box. Nobody but the user ticks that box, and a tick is never kept for the next time.
    $notesFile = Join-Path $destination "notes.txt"
    $reportFile = Join-Path $destination "report.pdf"
    $bothThere = (Test-Path -LiteralPath $notesFile) -and (Test-Path -LiteralPath $reportFile)
    $question = "Remove notes.txt from the list?"
    $box = "Also delete the file of the completed download from the disk"
    Select-ListRow -Window $window -Position 3
    Invoke-PageCommand -Window $window -Name "Remove"
    $askedOfNotes = Wait-PageElement -Window $window -Name $question -Kind "Window" -TimeoutMilliseconds 5000
    $tickedAtFirst = Test-PageBoxTicked -Window $window -Name $box
    Set-PageBoxTicked -Window $window -Name $box
    $withTheFile = Wait-PageElement -Window $window -Name "Remove 1 download and delete 1 file" -Kind "Button" -TimeoutMilliseconds 5000
    Invoke-PageCommand -Window $window -Name "Cancel"
    $closed = Wait-Until -TimeoutMilliseconds 5000 -IntervalMilliseconds 100 -Condition {
        $null -eq (Find-PageElement -Window $window -Name $question -Kind "Window")
    }
    # A removal that was sent all the same would be seen by now.
    Start-Sleep -Milliseconds 800
    $rowsAfterNo = Get-ListRowCount -Window $window
    Add-Check $checks "Remove asks first: the question names the download and has a box for deleting its file, which is empty; ticked, the answer yes says that a file goes too; answered with no, nothing is removed" (
        $bothThere -and $null -ne $askedOfNotes -and $tickedAtFirst -eq $false -and $null -ne $withTheFile -and [bool]$closed -and
        $rowsAfterNo -eq 100 -and (Test-Path -LiteralPath $notesFile)) "the box was ticked at first: $tickedAtFirst; rows the list says it has after the answer no: $rowsAfterNo"

    Invoke-PageCommand -Window $window -Name "Remove"
    $askedAgain = Wait-PageElement -Window $window -Name $question -Kind "Window" -TimeoutMilliseconds 5000
    $tickedAgain = Test-PageBoxTicked -Window $window -Name $box
    Invoke-PageCommand -Window $window -Name "Remove 1 download"
    $withoutNotes = @(Wait-ListRows -Window $window -Holds {
            param($shown)
            (Get-ListRowCount -Window $window) -eq 99 -and (Test-RowsFrom -Rows $shown -From 0 -Patterns @(
                    $atWorkRow, '^404 Failed$', '^report\.pdf 64\.0 KiB 100 % Completed$', '^holiday-096\.jpg Paused$'))
        })
    $allThen = Wait-PageText -Window $window -Pattern '^All 99$' -TimeoutMilliseconds 5000
    $completedThen = Wait-PageText -Window $window -Pattern '^Completed 1$' -TimeoutMilliseconds 5000
    $saidRemoved = Wait-PageText -Window $window -Pattern '^Remove: done for 1 download\.$' -TimeoutMilliseconds 5000
    Add-Check $checks "asked again, the box is empty again. Answered with yes and the box left empty, the download is taken off the list, the groups count one fewer, and its file stays where it is" (
        $null -ne $askedAgain -and $tickedAgain -eq $false -and $withoutNotes.Count -gt 0 -and [bool]$allThen -and [bool]$completedThen -and
        [bool]$saidRemoved -and (Test-Path -LiteralPath $notesFile) -and (Test-Path -LiteralPath $reportFile)) "the box was ticked when asked again: $tickedAgain; $allThen; $completedThen; '$saidRemoved'; notes.txt is on the disk: $(Test-Path -LiteralPath $notesFile)"

    $filesBefore = @(Get-ChildItem -LiteralPath $destination -File -Name | Sort-Object)
    Select-ListRow -Window $window -Position 2
    Invoke-PageCommand -Window $window -Name "Remove"
    $askedOfReport = Wait-PageElement -Window $window -Name "Remove report.pdf from the list?" -Kind "Window" -TimeoutMilliseconds 5000
    $tickedForReport = Test-PageBoxTicked -Window $window -Name $box
    Set-PageBoxTicked -Window $window -Name $box
    Invoke-PageCommand -Window $window -Name "Remove 1 download and delete 1 file"
    $withoutReport = @(Wait-ListRows -Window $window -Holds {
            param($shown)
            (Get-ListRowCount -Window $window) -eq 98 -and (Test-RowsFrom -Rows $shown -From 0 -Patterns $orderLeft)
        })
    $allLeft = Wait-PageText -Window $window -Pattern '^All 98$' -TimeoutMilliseconds 5000
    $completedLeft = Wait-PageText -Window $window -Pattern '^Completed 0$' -TimeoutMilliseconds 5000
    $fileGone = Wait-Until -TimeoutMilliseconds 5000 -IntervalMilliseconds 100 -Condition {
        -not (Test-Path -LiteralPath $reportFile)
    }
    $filesAfter = @(Get-ChildItem -LiteralPath $destination -File -Name | Sort-Object)
    $filesGone = @($filesBefore | Where-Object { $filesAfter -notcontains $_ })
    Add-Check $checks "with the box ticked, the download is taken off the list and its file is deleted: that file, and no other" (
        $null -ne $askedOfReport -and $tickedForReport -eq $false -and $withoutReport.Count -gt 0 -and [bool]$allLeft -and
        [bool]$completedLeft -and [bool]$fileGone -and $filesGone.Count -eq 1 -and $filesGone[0] -eq "report.pdf" -and
        (Test-Path -LiteralPath $notesFile)) "$allLeft; $completedLeft; files that are gone from the folder of the downloads: $($filesGone -join ', '); files there now: $($filesAfter.Count)"

    # --- The commands that have no button of their own -----------------------------------------
    # The last button of the toolbar shows them as a menu. What was selected is gone with its
    # record, so a command is for the download the keys are on: the row that stands where the
    # removed one stood.
    $moreMenu = "More commands"
    Open-PageMenu -Window $window -Button "More" -Menu $moreMenu
    $saysOpen = Test-PageMenuOpen -Window $window -Button "More"
    $further = Wait-PageCommands -Window $window -Kind "Menu" -Name $moreMenu -Expected @{
        "Copy address"    = ""
        "Clear completed" = "No download is complete."
    }
    $wentAway = Close-PageMenu -Window $window -Button "More" -Menu $moreMenu
    Add-Check $checks "the last button of the toolbar opens a menu, as a screen reader opens one: Copy address is offered in it, and Clear completed says that no download is complete; told to close, the menu goes" (
        $saysOpen -and $further.Held -and $wentAway) "$($further.Said); the button said that its menu was open: $saysOpen; the menu went: $wentAway"

    if ($Clipboard) {
        # The page can write to the clipboard and cannot read it, and writes when the user asks
        # for an address and at no other time. The system WebView lets a page write while its
        # window has the keys, so the list is given them for as long as this takes, and what
        # had them before gets them back. What the clipboard held is put back as it was; if a
        # script cannot read all of it, and so could not put it back, the clipboard is left
        # alone and nothing is judged.
        $held = $null
        try {
            $held = Get-ClipboardHeld
        } catch {
            # A machine whose clipboard no script can read: there is nowhere to look afterwards.
            Write-Host "  the clipboard could not be read: $_"
        }
        if ($null -eq $held) {
            $copied = [pscustomobject]@{
                Holds = $true
                Said  = "not judged: a script cannot read the clipboard of this machine"
            }
        } elseif ($held.NotRead -gt 0) {
            $copied = [pscustomobject]@{
                Holds = $true
                Said  = "not judged: the clipboard holds something in $($held.NotRead) forms a script cannot read, and was left alone"
            }
        } else {
            Select-ListRow -Window $window -Position 0
            $copied = Invoke-HoldingTheKeys -Element (Get-ListGrid -Window $window) -Action {
                # The keys are with the page when the system says that they are on the row of
                # the list. What the row says of itself is not enough: it says so while another
                # program is in front as well.
                $onTheRow = Wait-Until -TimeoutMilliseconds 3000 -IntervalMilliseconds 100 -Condition {
                    $keysNow = Get-KeyboardFocus -Program $program
                    $keysNow.OfTheProgram -and $keysNow.Id -eq "downloads-row-0"
                }
                if (-not $onTheRow) {
                    [pscustomobject]@{
                        Holds = $true
                        Said  = "not judged: the system did not give the list the keys, and a page may write to the clipboard only while its window has them"
                    }
                    return
                }
                Open-PageMenu -Window $window -Button "More" -Menu $moreMenu
                try {
                    Invoke-PageMenuItem -Window $window -Name "Copy address"
                    $saidOfTheCopy = Wait-PageText -Window $window -Pattern '^(Copied 1 address to the clipboard\.|The address could not be copied\..*)$' -TimeoutMilliseconds 5000
                    $onTheClipboard = ""
                    if ([System.Windows.Forms.Clipboard]::ContainsText()) {
                        $onTheClipboard = [System.Windows.Forms.Clipboard]::GetText()
                    }
                } finally {
                    Restore-ClipboardHeld -Held $held
                }
                $isTheAddress = $onTheClipboard -ceq "$($serves.url)"
                $keysThen = Get-KeyboardFocus -Program $program
                if ("$saidOfTheCopy" -like "*Document is not focused*" -and -not $keysThen.OfTheProgram) {
                    # Somebody at the machine took the keys to another window meanwhile.
                    [pscustomobject]@{
                        Holds = $true
                        Said  = "not judged: the keys went to another program while the address was copied, and the page says that its window did not have them"
                    }
                    return
                }
                [pscustomobject]@{
                    Holds = "$saidOfTheCopy" -eq "Copied 1 address to the clipboard." -and $isTheAddress
                    Said  = "the page says: '$saidOfTheCopy'; the clipboard held the address of the download: $isTheAddress; what it held before, in $($held.Forms) forms, was put back"
                }
            }
        }
        Add-Check $checks "Copy address, chosen in that menu for the selected download, puts its address on the clipboard, and the page says so" $copied.Holds $copied.Said
    } else {
        Write-Host "  -Clipboard was not given: no address is copied, and the clipboard of this machine is left alone"
    }

    # --- Where the run keeps its files ---------------------------------------------------------
    # Since step 9 of Phase 5B the diagnostics are the Advanced page of the settings.
    Open-Settings -Window $window
    Open-SettingsPage -Window $window -Name "Advanced"
    $reported = Wait-Until -TimeoutMilliseconds 5000 -IntervalMilliseconds 100 -Condition {
        Get-PageTexts -Window $window | Where-Object { $_ -like "*dlm.sqlite3" } | Select-Object -First 1
    }
    $texts = Get-PageTexts -Window $window
    $expected = @(
        (Join-Path $folders "data\dlm.sqlite3"),
        (Join-Path $folders "data"),
        (Join-Path $folders "logs"),
        (Join-Path $folders "cache")
    )
    $named = @($expected | Where-Object { $texts -contains $_ })
    Add-Check $checks "the engine names its database, its data, its log and its cache in the folder of this run" (
        $named.Count -eq $expected.Count) "$reported"
    $own = Get-ApplicationFolder
    $ofTheUser = @($texts | Where-Object { "$_".StartsWith($own, [StringComparison]::OrdinalIgnoreCase) })
    Add-Check $checks "it names nothing in the application's folder of the user" ($ofTheUser.Count -eq 0)

    # --- A setting is changed, and the page is loaded again ------------------------------------
    Open-SettingsPage -Window $window -Name "General"
    $atDefaults = (Test-PageOptionSelected -Window $window -Name "Follow the system") -and
        (Test-PageOptionSelected -Window $window -Name "Keep running in the tray")
    Add-Check $checks "the settings of the window are at their defaults: nobody has changed one in this data folder" $atDefaults
    Select-PageOption -Window $window -Name "Dark"
    Add-Check $checks "a setting is changed through the window, and shown once the engine has confirmed it" (
        Test-PageOptionSelected -Window $window -Name "Dark")

    # The page shows the settings, open on their last page, with the button that loads the
    # page again. A page that is loaded again begins with the list and no dialog, so what is
    # shown tells the page that was there from the one that follows it.
    Open-SettingsPage -Window $window -Name "Advanced"
    $onAdvanced = @(Get-PageTexts -Window $window | Where-Object { $_ -like "*dlm.sqlite3" }).Count -gt 0 -and
        $null -ne (Find-PageElement -Window $window -Name "Pages of the settings" -Kind "Tab")
    Add-Check $checks "before it is loaded again, the page shows the settings open on their Advanced page" $onAdvanced
    $watch.Restart()
    $servedBeforeReload = Get-ServedBytes -Server $server
    Invoke-PageButton -Window $window -Name "Load the interface again"
    $again = Wait-Until -TimeoutMilliseconds 15000 -IntervalMilliseconds 100 -Condition {
        try {
            $now = Get-PageTexts -Window $window
            ($null -ne (Get-ListGrid -Window $window)) -and
            (@($now | Where-Object { $_ -like "Engine: connected*" }).Count -gt 0) -and
            (@($now | Where-Object { $_ -like "*dlm.sqlite3" }).Count -eq 0) -and
            ($now -notcontains "Pages of the settings")
        } catch {
            # The page that is going away was being read. It is read again in a moment.
            $false
        }
    }
    Add-Check $checks "loaded again, the page begins with the list and no dialog, and connects to the engine again" (
        [bool]$again) "$($watch.ElapsedMilliseconds) ms"
    if (-not $again) {
        throw "The page did not come back after it was loaded again."
    }
    $program.Refresh()
    Add-Check $checks "the program went on through it: the same process, and one of it" (
        -not $program.HasExited -and @(Get-RunningPrograms).Count -eq 1)

    # The new page holds nothing of the old one. What it shows of the settings it has read from
    # the engine, which went on while the page was away.
    Open-Settings -Window $window
    $readAnew = Wait-Until -TimeoutMilliseconds 5000 -IntervalMilliseconds 100 -Condition {
        (Test-PageOptionSelected -Window $window -Name "Dark") -and
        (Test-PageOptionSelected -Window $window -Name "Keep running in the tray")
    }
    Add-Check $checks "the new page shows the setting that was changed: it has read it from the engine" ([bool]$readAnew)
    Close-Settings -Window $window
    # And the list, which the page before it had read: the new one reads it for itself.
    $listedAnew = @(Wait-ListRows -Window $window -TimeoutMilliseconds 15000 -Holds {
            param($shown)
            (Get-ListRowCount -Window $window) -eq 98 -and (Test-RowsFrom -Rows $shown -From 0 -Patterns $orderLeft)
        })
    $selectedAnew = @(Get-PageTexts -Window $window | Where-Object { $_ -match ' selected$' })
    Add-Check $checks "the new page shows the list of the ninety-eight downloads that are left, in its own order, with the numbers of the one at work, and has none of them selected" (
        $listedAnew.Count -gt 0 -and $selectedAnew.Count -eq 0) (Get-RowsSaid -Window $window -Most 2)
    # And the download, which the page before it had followed: the new one follows it for itself.
    $countedAnew = Wait-StatusBarText -Window $window -Pattern '^1 at work, 0 waiting$' -TimeoutMilliseconds 10000
    $rateAnew = Wait-StatusBarText -Window $window -Pattern $rateText -TimeoutMilliseconds 10000
    $servedAfterReload = Get-ServedBytes -Server $server
    Add-Check $checks "its status bar says that the download is at work and shows its rate, and the download went on while the page was away" (
        [bool]$countedAnew -and [bool]$rateAnew -and $servedAfterReload -gt $servedBeforeReload) "$countedAnew; $rateAnew; $($servedAfterReload - $servedBeforeReload) bytes meanwhile"


    # Exercise the same quit request as the tray. A cancelled request keeps the engine alive.
    $null = Request-ProgramQuit
    $backButton = Wait-PageElement -Window $window -Name 'Go back' -Kind 'Button'
    $activeMessage = Wait-PageText -Window $window -Pattern 'One download is active'
    Add-Check $checks 'quit asks about the active download' ($null -ne $backButton -and [bool]$activeMessage)
    Invoke-PageButton -Window $window -Name 'Go back'
    $null = Wait-PageElement -Window $window -Name 'Add' -Kind 'Button'
    $beforeTray = Get-ServedBytes -Server $server
    Close-Window -Window $window
    $trayOnly = Wait-Until -TimeoutMilliseconds 10000 -Condition {
        -not (Get-MainWindow -ProcessId $program.Id) -and @(Get-WebViewProcesses).Count -eq 0
    }
    $trayFrom = Get-UnixMilliseconds
    Start-Sleep -Milliseconds 3500
    $trayTo = Get-UnixMilliseconds
    $inTray = Get-ServedBytes -Server $server
    Add-Check $checks 'with the WebView gone the transfer continues in the same process' (
        [bool]$trayOnly -and -not $program.HasExited -and $inTray -gt $beforeTray) "$($inTray - $beforeTray) more bytes"
    $reopenClock = [Diagnostics.Stopwatch]::StartNew()
    $showAgain = Start-Program
    $showEnded = $showAgain.WaitForExit((Get-Patient 10000))
    $window = Wait-MainWindow -ProcessId $program.Id -TimeoutMilliseconds 10000
    $backFetching = Wait-ListRow -Window $window -Position 0 -Pattern $atWorkRow -TimeoutMilliseconds 15000
    Add-Check $checks 'reopening the window shows the same download still at work' (
        $showEnded -and [bool]$backFetching) "$($reopenClock.ElapsedMilliseconds) ms to a row with speed"

    # The other close preference asks first. Choosing the tray is a one-time override.
    Open-Settings -Window $window
    Select-PageOption -Window $window -Name 'Quit the application'
    Close-Settings -Window $window
    Close-Window -Window $window
    $trayChoice = Wait-PageElement -Window $window -Name 'Stay in tray' -Kind 'Button'
    if ($null -eq $trayChoice) {
        throw 'Quit on close did not offer the tray for active downloads.'
    }
    Invoke-PageButton -Window $window -Name 'Stay in tray'
    $overridden = Wait-Until -TimeoutMilliseconds 10000 -Condition { -not (Get-MainWindow -ProcessId $program.Id) }
    Add-Check $checks 'Stay in tray overrides quit on close once, without ending the process' (
        [bool]$overridden -and -not $program.HasExited)
    $showAgain = Start-Program
    $null = $showAgain.WaitForExit((Get-Patient 10000))
    $window = Wait-MainWindow -ProcessId $program.Id -TimeoutMilliseconds 15000
    $null = Wait-EngineStatus -Window $window

    # --- Quit ----------------------------------------------------------------------------------
    $watch.Restart()
    $requestCode = Request-ProgramQuit
    $confirmQuit = Wait-PageElement -Window $window -Name 'Quit and resume next time' -Kind 'Button'
    if ($null -eq $confirmQuit) {
        throw 'No confirmation of quitting with the download at work.'
    }
    Invoke-PageButton -Window $window -Name 'Quit and resume next time'
    $quitWithin = Get-Patient 10000
    $quit = $program.WaitForExit($quitWithin)
    Add-Check $checks "--quit ends the program within $($quitWithin / 1000) s, with exit code 0" (
        $quit -and $requestCode -eq 0 -and $program.ExitCode -eq 0) "$($watch.ElapsedMilliseconds) ms"
    $nothingLeft = Wait-Until -TimeoutMilliseconds 5000 -IntervalMilliseconds 200 -Condition {
        @(Get-RunningPrograms).Count -eq 0 -and @(Get-RunningEngines).Count -eq 0 -and @(Get-WebViewProcesses).Count -eq 0
    }
    Add-Check $checks "no process is left behind" ([bool]$nothingLeft)

    # --- What the program wrote down about the run ---------------------------------------------
    # The log is read when the program has ended: its last lines reach the file then. Since
    # Phase 7 the engine is a process beside the program, with a log of its own in the same
    # folder (`engine.log`); the lines of both are read as one list (Get-ProgramLogLines).
    $logFile = Join-Path $folders "logs\dlm.log"
    $logLines = @()
    if (Test-Path -LiteralPath $logFile) {
        $logLines = @(Get-ProgramLogLines -Folder (Join-Path $folders "logs"))
    }
    $keptTo = @($logLines | Where-Object { $_ -like "*this run was given a folder*" })
    Add-Check $checks "the program's log is in the folder of this run, and says that the run was given one" (
        $keptTo.Count -eq 1) "lines in the log: $($logLines.Count)"
    # The first page of a window ends no session, for there is none. A page that is loaded over
    # another one ends that page's session, and the new page has to shake hands again.
    $loadedOver = @($logLines | Where-Object { $_ -like "*a page was loaded over another one*" })
    Add-Check $checks "it says once that a page was loaded over another one, whose session with the engine ended" (
        $loadedOver.Count -eq 1) "times it says so: $($loadedOver.Count)"
    # The system WebView does not hear by itself that its window was minimised: the program
    # tells its page, and says in its log that it did.
    $toldUnseen = @($logLines | Where-Object { $_ -like "*the window was minimised, and its page was told that nobody can see it*" })
    $toldSeen = @($logLines | Where-Object { $_ -like "*the window is back, and its page was told that it can be seen*" })
    Add-Check $checks "it says once that the window was minimised and its page told so, and once that the window was back" (
        $toldUnseen.Count -eq 1 -and $toldSeen.Count -eq 1) "minimised: $($toldUnseen.Count); back: $($toldSeen.Count)"

    # --- What was handed to the window ---------------------------------------------------------
    $written = Wait-Until -TimeoutMilliseconds 5000 -IntervalMilliseconds 100 -Condition {
        Test-Path -LiteralPath $deliveryReport
    }
    Add-Check $checks "the program wrote its delivery report when it ended" ([bool]$written)
    if ($written) {
        $report = Get-Content -LiteralPath $deliveryReport -Raw -Encoding UTF8 | ConvertFrom-Json
        Add-Check $checks "the report says that the page subscribed at launch, reload and both reopens" (
            [long]$report.subscriptions -eq 4) "times it asked: $($report.subscriptions)"
        $changed = Get-Delivered -Report $report -Name "settings.changed"
        Add-Check $checks "both changed settings were handed to the window" (
            $changed.Delivered -eq 2 -and $changed.NotDelivered -eq 0) "handed over: $($changed.Delivered); not handed over: $($changed.NotDelivered)"
        $numbers = Get-Delivered -Report $report -Name "download.progress"
        Add-Check $checks "that the numbers of the download were handed to the window, and none of them could not be" (
            $numbers.Delivered -gt 0 -and $numbers.NotDelivered -eq 0) "handed over: $($numbers.Delivered); not handed over: $($numbers.NotDelivered)"
        $removals = Get-Delivered -Report $report -Name "download.removed"
        Add-Check $checks "that the two removals were handed to the window, each once" (
            $removals.Delivered -eq 2 -and $removals.NotDelivered -eq 0) "handed over: $($removals.Delivered); not handed over: $($removals.NotDelivered)"
        $ofTheDownloads = @("settings.changed", "download.progress", "download.updated", "download.removed")
        $others = @($report.events | Where-Object { $ofTheDownloads -notcontains $_.event } | ForEach-Object { $_.event })
        Add-Check $checks "and that nothing else was sent to the window but what happened to the downloads" ($others.Count -eq 0) "$($others -join ', ')"
        # Each event that was handed over has the second it was handed over in, by the clock of
        # the system.
        $from = [long][Math]::Floor([double]$report.process_started_unix_ms / 1000)
        $to = [long][Math]::Ceiling([double]$report.written_unix_ms / 1000)
        $seconds = @($report.seconds)
        $inTime = @($seconds | Where-Object { [long]$_.unix_s -ge $from -and [long]$_.unix_s -le $to })
        $inSeconds = 0
        foreach ($second in $seconds) {
            $inSeconds += [long]$second.delivered
        }
        $inAll = 0
        foreach ($row in @($report.events)) {
            $inAll += [long]$row.delivered
        }
        Add-Check $checks "every event that was handed over has its second, within the time the program ran" (
            $seconds.Count -ge 1 -and $inTime.Count -eq $seconds.Count -and $inSeconds -eq $inAll -and
            [long]$report.delivered_beyond_the_seconds -eq 0) "seconds with an event: $($seconds.Count); events: $inAll"

        # Those seconds, beside the moments at which the window was minimised and brought back.
        $whileClosed = Get-HandedOver -Report $report -From $trayFrom -To $trayTo -Name 'download.progress'
        Add-Check $checks 'no progress messages delivered to a closed window' (
            $whileClosed.Seconds -ge 2 -and $whileClosed.Delivered -eq 0) "$($whileClosed.Delivered) in $($whileClosed.Seconds) whole seconds"
        $whileSeen = Get-HandedOver -Report $report -From $seenFrom -To $seenTo -Name "download.progress"
        Add-Check $checks "while the window could be seen, the numbers were handed to it second after second" (
            $whileSeen.Seconds -ge 2 -and $whileSeen.Delivered -ge $whileSeen.Seconds) "$($whileSeen.Delivered) times in $($whileSeen.Seconds) whole seconds"
        $whileUnseen = Get-HandedOver -Report $report -From $unseenFrom -To $unseenTo
        Add-Check $checks "while it was minimised, nothing at all was handed to it: a page nobody sees follows no download and no numbers" (
            $whileUnseen.Seconds -ge 2 -and $whileUnseen.Delivered -eq 0) "$($whileUnseen.Delivered) events in $($whileUnseen.Seconds) whole seconds, from $($unseenFrom - $minimisedAt) ms after it was minimised"
        $seenAgain = Get-HandedOver -Report $report -From $seenAgainFrom -To $seenAgainTo -Name "download.progress"
        Add-Check $checks "brought back, it was handed the numbers second after second again" (
            $seenAgain.Seconds -ge 2 -and $seenAgain.Delivered -ge $seenAgain.Seconds) "$($seenAgain.Delivered) times in $($seenAgain.Seconds) whole seconds"
    }

    # --- What the program left on record -------------------------------------------------------
    $listed = Invoke-Harness -Path $programs.Harness -Arguments @("list", "--data-dir", $data, "--events", "json") -TimeoutSeconds 60
    $onRecord = @($listed.Output -split "`r?`n" | Where-Object { $_.StartsWith("{") } | ForEach-Object { $_ | ConvertFrom-Json } |
        Where-Object { (Get-JsonField $_ "event") -eq "download" })
    $left = @($onRecord | Where-Object { [long](Get-JsonField $_ "id") -eq $id }) | Select-Object -First 1
    Add-Check $checks "the program left the download on record as queued, with bytes it has fetched: the next start takes it up" (
        $listed.ExitCode -eq 0 -and (Get-JsonField $left "state") -eq "queued" -and
        [long](Get-JsonField $left "bytes") -gt 0 -and [long](Get-JsonField $left "bytes") -lt $fileSize) "state: $(Get-JsonField $left 'state'), bytes: $(Get-JsonField $left 'bytes')"
    $states = @($onRecord | Group-Object { "$(Get-JsonField $_ 'state')" } | Sort-Object Name | ForEach-Object { "$($_.Count) $($_.Name)" }) -join ", "
    Add-Check $checks "the two downloads that were removed are no longer on record, and the others are as they were: ninety-six paused, one failed" (
        $onRecord.Count -eq 98 -and $states -eq "1 failed, 96 paused, 1 queued") "on record: $states"

    # --- What the first test server saw --------------------------------------------------------
    $account = Stop-FaultServer -Server $server
    $server = $null
    $asked = "it gave no account"
    if ($null -ne $account) {
        $asked = "$($account.requests) requests on $($account.connections) connections"
    }
    Add-Check $checks "the test server was asked for the file of that download, and for nothing an engine must not ask" (
        $null -ne $account -and [long]$account.requests -ge 2 -and [long]$account.violations -eq 0) $asked


    # Same loopback resource, no rate limit this time. Only the remaining bytes of the file
    # should be served, apart from validation probes. Never give this address to a new host.
    $originalPort = ([uri]$serves.url).Port
    $server = Start-FaultServer -Path $programs.Server -Arguments @('--size', "$fileSize", '--port', "$originalPort")
    if ($server.Info.url -ne $serves.url -or $server.Info.sha256 -ne $serves.sha256) {
        throw 'The same loopback resource was not available for restart.'
    }
    $watch.Restart()
    # A counted run, like the first: what the program hands to the restarted window is read
    # from its delivery report once it has quit, below.
    $restartReport = Join-Path $folders 'delivery-report-restart.json'
    $program = Start-Program -Arguments @('--delivery-report', $restartReport)
    $window = Wait-MainWindow -ProcessId $program.Id -TimeoutMilliseconds 15000
    # The new window is read as every window of this script is read: once its page says that
    # it has reached the engine. Until the closing run of Phase 5B the row of the list was
    # waited for straight away, and on a runner of the workflow that wait once ran out although
    # the engine had finished the file (docs/roadmap.md, D96); what the page showed then was not
    # recorded, and nothing but the row told the file. The checks below judge the page, the
    # file and the server's count each for itself, and say what the page shows either way.
    $connectedAgain = $null
    if ($null -ne $window) {
        $connectedAgain = Wait-EngineStatus -Window $window
    }
    $connectedSaid = 'the page did not say that it was connected'
    if ($connectedAgain) {
        $connectedSaid = "$connectedAgain"
    }
    Add-Check $checks 'started again on the same record, the program shows its window and its page connects to the engine' (
        $null -ne $window -and [bool]$connectedAgain) "$connectedSaid, $($watch.ElapsedMilliseconds) ms after the start"
    if ($null -eq $window) {
        throw 'The restarted program showed no window.'
    }
    # The file is finished by the engine's own doing, and says so for itself: every byte under
    # its final name, and no partial name beside it. The page is asked after that.
    $recoveredFile = Join-Path $destination 'from-the-test-server.bin'
    $fileFinished = Wait-Until -TimeoutMilliseconds 60000 -IntervalMilliseconds 200 -Condition {
        (Test-Path -LiteralPath $recoveredFile) -and
        (Get-Item -LiteralPath $recoveredFile).Length -eq $fileSize -and
        @(Get-ChildItem -LiteralPath $destination -Filter 'from-the-test-server.bin.*.dlmpart' -File).Count -eq 0
    }
    $wholeAt = $watch.ElapsedMilliseconds
    $savedBeforeQuit = [long](Get-JsonField $left 'bytes')
    $afterRestart = Get-ServedBytes -Server $server
    $recoveredHash = if (Test-Path -LiteralPath $recoveredFile) { Get-Sha256 -Path $recoveredFile } else { '' }
    Add-Check $checks 'restart finishes the saved file and the SHA-256 matches the original source' (
        [bool]$fileFinished -and $recoveredHash -eq $serves.sha256) "$recoveredHash; the file was whole $wholeAt ms after the start"
    Add-Check $checks 'restart did not fetch the saved prefix again' (
        $savedBeforeQuit -gt 0 -and $afterRestart -ge ($fileSize - $savedBeforeQuit) -and
        $afterRestart -le ($fileSize - $savedBeforeQuit + 65536)) "$savedBeforeQuit saved, $afterRestart served after restart"
    # And the page: the finished download stands at the head of the list and says that it is
    # complete, by its cells. The name of the row, which the WebView makes from the cells, is
    # read beside them for the record and not judged: on a runner of the workflow (WebView2
    # 131.0.2903.86) it stayed at "Checking" for the whole wait while the cells said
    # "Completed" (docs/roadmap.md, D96). What the page shows is in the detail whether the
    # check passes or not, with the groups beside the list and the WebView runtime's version.
    $completeAfterQuit = Wait-ListRow -Window $window -Position 0 -Pattern '^from-the-test-server\.bin 256 MiB 100 % Completed$' -TimeoutMilliseconds 15000
    $rowNameSaid = Get-RowNameSaid -Window $window -Position 0
    $barSaid = @(Get-StatusBarTexts -Window $window) -join ', '
    $groupsSaid = @(Get-PageTexts -Window $window | Where-Object { $_ -match '^(At work|Waiting|Completed) \d+$' }) -join ', '
    Add-Check $checks 'the restarted window shows the finished download at the head of its list as complete' (
        [bool]$completeAfterQuit) "$(Get-RowsSaid -Window $window -Most 2); the name of row 0 as the WebView makes it: $rowNameSaid; the groups: $groupsSaid; the status bar: $barSaid; WebView2 runtime $(Get-WebViewRuntimeVersion)"
    $null = Request-ProgramQuit
    if (-not $program.WaitForExit((Get-Patient 10000))) {
        throw 'The restarted program did not quit.'
    }
    $null = Stop-FaultServer -Server $server
    $server = $null
    # What the program handed to the restarted window, from the report it wrote when it ended.
    # A row that stayed behind on a runner of the workflow (docs/roadmap.md, D96) is explained
    # by it: whether the words of the download's changes were handed to the window at all, in
    # which seconds after the start, and whether any could not be. The words that were handed
    # over are in the detail whether the check holds or not.
    $restartWritten = Wait-Until -TimeoutMilliseconds 5000 -IntervalMilliseconds 100 -Condition {
        Test-Path -LiteralPath $restartReport
    }
    $handedSaid = 'the program wrote no delivery report'
    $handedOverWhole = $false
    if ($restartWritten) {
        $handed = Get-Content -LiteralPath $restartReport -Raw -Encoding UTF8 | ConvertFrom-Json
        $changes = Get-Delivered -Report $handed -Name 'download.updated'
        $numbersAfter = Get-Delivered -Report $handed -Name 'download.progress'
        $lostWord = Get-Delivered -Report $handed -Name 'events.lost'
        $notHanded = 0L
        foreach ($row in @($handed.events)) {
            $notHanded += [long]$row.not_delivered
        }
        $startSecond = [long][Math]::Floor([double]$handed.process_started_unix_ms / 1000)
        $changesBySecond = @($handed.seconds | Where-Object { $_.event -eq 'download.updated' } |
            ForEach-Object { "$([long]$_.unix_s - $startSecond) s: $($_.delivered)" })
        $handedSaid = "download.updated handed over: $($changes.Delivered), by the second after the start: $(if ($changesBySecond.Count -gt 0) { $changesBySecond -join ', ' } else { 'none' }); " +
            "download.progress: $($numbersAfter.Delivered); events.lost: $($lostWord.Delivered); not handed over, of every name: $notHanded; " +
            "the page subscribed $($handed.subscriptions) time(s)"
        $handedOverWhole = $notHanded -eq 0 -and $lostWord.Delivered -eq 0
    }
    Add-Check $checks 'the restarted program could hand every event to its window, and lost none on the way' (
        $restartWritten -and $handedOverWhole) $handedSaid

    # --- A second run of the program, on a long list -------------------------------------------
    # The list of a hundred fits into one window of rows as the page reads them. This one does
    # not: the page holds a part of it, and the document a part of that.
    $recordsSaid = Get-CountSaid $Records
    $longFolders = Join-Path $folders $longBelow
    $longData = Join-Path $longFolders "data"
    $longDestination = Join-Path $longFolders "downloads"
    $null = New-Item -ItemType Directory -Force -Path $longDestination
    $watch.Restart()
    $service = Start-EngineService -Path $programs.Harness -DataDir $longData
    $null = Send-ServiceHello -Service $service
    # Nothing of what the service says without being asked is wanted here: it is not asked for
    # its events, and answers each request with the thousand downloads it added.
    $putLong = 0
    for ($thousand = 0; $thousand -lt $Records / 1000; $thousand++) {
        $parts = @(foreach ($number in 0..999) { "$atRest/files/" + ($partName -f $thousand, $number) })
        $putLong += Add-PausedDownloads -Service $service -Addresses $parts -Folder $longDestination
    }
    $countedLong = Get-ServiceResult -Service $service -Method "downloads.counts"
    $endedLong = Stop-EngineService -Service $service
    $service = $null
    Add-Check $checks "$recordsSaid downloads are put on record for a second run of the program, all of them paused, a thousand with each request" (
        $putLong -eq $Records -and [long]$countedLong.all -eq $Records -and [long]$countedLong.paused -eq $Records -and
        $endedLong.ExitCode -eq 0) "added: $putLong; on record: $($countedLong.all), paused: $($countedLong.paused); $([Math]::Round($watch.Elapsed.TotalSeconds, 1)) s"

    Assert-ProgramNotRunning
    $watch.Restart()
    $longStarted = $true
    $program = Start-Program -Below $longBelow
    $window = Wait-MainWindow -ProcessId $program.Id
    if ($null -eq $window) {
        throw "The program showed no window on its second run."
    }
    $status = Wait-EngineStatus -Window $window
    if (-not $status) {
        throw "The interface did not connect to the engine on the second run of the program."
    }
    $newest = @(Wait-ListRows -Window $window -TimeoutMilliseconds 20000 -Holds {
            param($shown)
            $shown[0].Position -eq 0 -and (Test-PartRows -Rows $shown -Count $Records)
        })
    $shownAfter = $watch.ElapsedMilliseconds
    $rowsSaid = Get-ListRowCount -Window $window
    Add-Check $checks "the program starts on them, and its list says it has all $recordsSaid" (
        $rowsSaid -eq $Records) "rows it says it has: $rowsSaid; $status"
    Add-Check $checks "it shows the newest of them, each row at its place, and no more rows are in the document than for a list of a hundred" (
        $newest.Count -ge 10 -and $newest.Count -le $mostInDocument) "$(Get-RowsSaid -Window $window -Most 2); shown $shownAfter ms after the start"
    $texts = Get-PageTexts -Window $window
    $groups = @("All $recordsSaid", "At work 0", "Waiting 0", "Paused $recordsSaid", "Waits for you 0", "Failed 0", "Completed 0")
    $groupsShown = @($groups | Where-Object { $texts -contains $_ })
    $atRestSaid = Wait-StatusBarText -Window $window -Pattern '^0 at work, 0 waiting$' -TimeoutMilliseconds 5000
    $ratesSaid = @(Get-StatusBarTexts -Window $window | Where-Object { $_ -match $rateText })
    Add-Check $checks "the groups count them, and the status bar says that none is at work and shows no rate" (
        $groupsShown.Count -eq $groups.Count -and [bool]$atRestSaid -and $ratesSaid.Count -eq 0) "$($groupsShown -join '; '); $atRestSaid"

    # Scrolled to its end: the last row is the download that was added first.
    $watch.Restart()
    Set-ListScroll -Window $window -Percent 100
    $oldest = @(Wait-ListRows -Window $window -TimeoutMilliseconds 15000 -Holds {
            param($shown)
            $shown[$shown.Count - 1].Position -eq $Records - 1 -and (Test-PartRows -Rows $shown -Count $Records)
        })
    Add-Check $checks "scrolled to its end, the long list shows its last rows, each at its place, down to the download that was added first" (
        $oldest.Count -gt 0 -and $oldest.Count -le $mostInDocument) "$(Get-RowsSaid -Window $window -Most 1); shown $($watch.ElapsedMilliseconds) ms after the scroll"
    # And to its middle, which neither the first window of rows nor the last one holds.
    $watch.Restart()
    Set-ListScroll -Window $window -Percent 50
    $middle = @(Wait-ListRows -Window $window -TimeoutMilliseconds 15000 -Holds {
            param($shown)
            $shown[0].Position -gt $Records * 0.4 -and $shown[0].Position -lt $Records * 0.6 -and
            (Test-PartRows -Rows $shown -Count $Records)
        })
    Add-Check $checks "scrolled to its middle, it shows the rows that stand there, each at its place" (
        $middle.Count -gt 0 -and $middle.Count -le $mostInDocument) "$(Get-RowsSaid -Window $window -Most 1); shown $($watch.ElapsedMilliseconds) ms after the scroll"

    # Sorted. None of these downloads has the name of a file yet: a download is given one when
    # it starts, and until then the list calls it by the end of its address. The engine has
    # downloads without a name in the order they were added in, so sorted by name the oldest
    # stands first, and turned round the newest.
    $watch.Restart()
    Invoke-ListHead -Window $window -Column "name"
    $oldestFirst = @(Wait-ListRows -Window $window -TimeoutMilliseconds 15000 -Holds {
            param($shown)
            $shown[0].Position -eq 0 -and (Test-PartRows -Rows $shown -Count $Records -OldestFirst)
        })
    $sortedIn = $watch.ElapsedMilliseconds
    $saidUp = Get-ListHeadSort -Window $window -Column "name"
    Add-Check $checks "sorted by the head of the column Name, the long list begins anew at its first row, in the order the engine has it in: the oldest first" (
        $oldestFirst.Count -gt 0 -and $saidUp -eq "ascending") "$(Get-RowsSaid -Window $window -Most 1); the head says: '$saidUp'; shown $sortedIn ms after the head was pressed"
    Invoke-ListHead -Window $window -Column "name"
    $newestFirst = @(Wait-ListRows -Window $window -TimeoutMilliseconds 15000 -Holds {
            param($shown)
            $shown[0].Position -eq 0 -and (Get-ListHeadSort -Window $window -Column "name") -eq "descending" -and
            (Test-PartRows -Rows $shown -Count $Records)
        })
    Add-Check $checks "pressed again, the head turns the long list round" ($newestFirst.Count -gt 0) (Get-RowsSaid -Window $window -Most 1)
    Invoke-ListHead -Window $window -Column "name"
    $ownLong = @(Wait-ListRows -Window $window -TimeoutMilliseconds 15000 -Holds {
            param($shown)
            $shown[0].Position -eq 0 -and (Get-ListHeadSort -Window $window -Column "name") -eq "" -and
            (Test-PartRows -Rows $shown -Count $Records)
        })
    Add-Check $checks "and pressed a third time, it gives the long list its own order back" ($ownLong.Count -gt 0) (Get-RowsSaid -Window $window -Most 1)

    # Searched: one of the thousands the downloads were added in, and then one download.
    $thousandSearched = [int][Math]::Floor(($Records / 1000 - 1) / 2.0)
    $newestOfThem = Get-PartName ($thousandSearched * 1000 + 999)
    $watch.Restart()
    Set-PageFieldText -Window $window -Name $searchField -Text ("part-{0:d3}-" -f $thousandSearched)
    $foundLong = Wait-PageText -Window $window -Pattern '^1,000 found$' -TimeoutMilliseconds 15000
    $foundIn = $watch.ElapsedMilliseconds
    $thousandRows = @(Wait-ListRows -Window $window -Holds {
            param($shown)
            (Get-ListRowCount -Window $window) -eq 1000 -and $shown[0].Position -eq 0 -and $shown[0].Text -eq "$newestOfThem Paused"
        })
    Add-Check $checks "searched for the addresses of one thousand of them, the long list shows that thousand, and the page says that 1,000 were found" (
        [bool]$foundLong -and $thousandRows.Count -gt 0) "$foundLong, $foundIn ms after the text was put in; $(Get-RowsSaid -Window $window -Most 1)"
    $oneOfThem = Get-PartName ($thousandSearched * 1000 + 7)
    Set-PageFieldText -Window $window -Name $searchField -Text $oneOfThem
    $foundOne = Wait-PageText -Window $window -Pattern '^1 found$' -TimeoutMilliseconds 15000
    $oneRow = @(Wait-ListRows -Window $window -Holds {
            param($shown)
            (Get-ListRowCount -Window $window) -eq 1 -and $shown.Count -eq 1 -and $shown[0].Text -eq "$oneOfThem Paused"
        })
    Add-Check $checks "searched for the address of one download, it shows that one" (
        [bool]$foundOne -and $oneRow.Count -eq 1) "$foundOne; $(Get-RowsSaid -Window $window -Most 1)"

    # --- A command for everything that is listed -----------------------------------------------
    # The list shows that thousand again. One button selects all of it as one thing, whatever
    # part of it the page holds, and a command for that says first how many downloads it is
    # for: the engine counts them, and is told the command for a part of the list at a time.
    Set-PageFieldText -Window $window -Name $searchField -Text ("part-{0:d3}-" -f $thousandSearched)
    $thousandAgain = @(Wait-ListRows -Window $window -TimeoutMilliseconds 15000 -Holds {
            param($shown)
            (Get-ListRowCount -Window $window) -eq 1000 -and $shown[0].Position -eq 0 -and $shown[0].Text -eq "$newestOfThem Paused"
        })
    Invoke-PageCommand -Window $window -Name "Select all 1,000"
    $allSelected = Wait-PageText -Window $window -Pattern '^All 1,000 selected$' -TimeoutMilliseconds 5000
    $rowSaysSo = Wait-Until -TimeoutMilliseconds 3000 -IntervalMilliseconds 100 -Condition {
        Test-ListRowSelected -Window $window -Position 0
    }
    Add-Check $checks "a button above the list selects everything it shows, the thousand, and the rows say that they are selected" (
        $thousandAgain.Count -gt 0 -and [bool]$allSelected -and [bool]$rowSaysSo) "$allSelected"
    # Pause does nothing for a download that is paused. The engine is asked how many of the
    # thousand it would be for, and the page says that it is for none, and asks nothing.
    $pauseForNone = "Pause does nothing for any download that is listed here."
    Invoke-PageCommand -Window $window -Name "Pause"
    $saysNone = Wait-PageText -Window $window -Pattern ('^' + [regex]::Escape($pauseForNone) + '$') -TimeoutMilliseconds 10000
    # There is nothing to say yes to: the question has the one button that closes it.
    $noAnswerYes = $null -eq (Find-PageButtonLike -Window $window -Pattern '^Pause [\d,]+ downloads?$')
    Invoke-PageCommand -Window $window -Name "Close"
    $questionGone = Wait-Until -TimeoutMilliseconds 5000 -IntervalMilliseconds 100 -Condition {
        @(Get-PageTexts -Window $window | Where-Object { $_ -eq $pauseForNone }).Count -eq 0
    }
    Add-Check $checks "Pause, for everything that is selected, has the engine count what it would be for, and says that it does nothing for any of these paused downloads" (
        [bool]$saysNone -and $noAnswerYes -and [bool]$questionGone) "'$saysNone'"
    $watch.Restart()
    Invoke-PageCommand -Window $window -Name "Stop"
    $stopAsked = Wait-PageElement -Window $window -Name "Stop 1,000 downloads?" -Kind "Window" -TimeoutMilliseconds 10000
    Invoke-PageCommand -Window $window -Name "Stop 1,000 downloads"
    $stopSaid = Wait-PageText -Window $window -Pattern '^Stop: done for 1,000 downloads\.$' -TimeoutMilliseconds 30000
    $stoppedIn = $watch.ElapsedMilliseconds
    $stoppedRows = @(Wait-ListRows -Window $window -TimeoutMilliseconds 15000 -Holds {
            param($shown)
            (Get-ListRowCount -Window $window) -eq 1000 -and $shown[0].Position -eq 0 -and $shown[0].Text -eq "$newestOfThem Stopped" -and
            @($shown | Where-Object { $_.Text -notmatch ' Stopped$' }).Count -eq 0
        })
    $stillSelected = @(Get-PageTexts -Window $window | Where-Object { $_ -match ' selected$' })
    Add-Check $checks "Stop, for everything that is selected, says first how many downloads it is for, the thousand; answered with yes, it stops them all, and the page says so and has nothing selected any more" (
        $null -ne $stopAsked -and [bool]$stopSaid -and $stoppedRows.Count -gt 0 -and $stillSelected.Count -eq 0) "'$stopSaid', $stoppedIn ms after the command was pressed; $(Get-RowsSaid -Window $window -Most 1)"
    # Removed, all of them. None is complete, so the question has no box: there is no file of
    # a completed download to delete or to keep.
    Invoke-PageCommand -Window $window -Name "Select all 1,000"
    $allSelectedAgain = Wait-PageText -Window $window -Pattern '^All 1,000 selected$' -TimeoutMilliseconds 5000
    $watch.Restart()
    Invoke-PageCommand -Window $window -Name "Remove"
    $removeAsked = Wait-PageElement -Window $window -Name "Remove 1,000 downloads from the list?" -Kind "Window" -TimeoutMilliseconds 10000
    # A missing type cannot prove there are no checkboxes. Query the provider directly.
    $isBox = New-Object System.Windows.Automation.PropertyCondition(
        [System.Windows.Automation.AutomationElement]::ControlTypeProperty,
        [System.Windows.Automation.ControlType]::CheckBox)
    $boxes = $removeAsked.FindAll([System.Windows.Automation.TreeScope]::Descendants, $isBox)
    Invoke-PageCommand -Window $window -Name "Remove 1,000 downloads"
    $removeSaid = Wait-PageText -Window $window -Pattern '^Remove: done for 1,000 downloads\.$' -TimeoutMilliseconds 30000
    $removedIn = $watch.ElapsedMilliseconds
    $noneLeft = Wait-PageText -Window $window -Pattern '^0 found$' -TimeoutMilliseconds 15000
    $leftSaid = Get-CountSaid ($Records - 1000)
    $countedLeft = Wait-PageText -Window $window -Pattern ('^All ' + [regex]::Escape($leftSaid) + '$') -TimeoutMilliseconds 15000
    $pausedLeft = Wait-PageText -Window $window -Pattern ('^Paused ' + [regex]::Escape($leftSaid) + '$') -TimeoutMilliseconds 5000
    Add-Check $checks "Remove, for everything that is selected, asks with no box where none of the downloads is complete; answered with yes, it takes the thousand off the list: the search finds none of them, and the groups count $leftSaid" (
        [bool]$allSelectedAgain -and $null -ne $removeAsked -and $boxes.Count -eq 0 -and [bool]$removeSaid -and [bool]$noneLeft -and
        [bool]$countedLeft -and [bool]$pausedLeft) "'$removeSaid', $removedIn ms after the command was pressed; $noneLeft; $countedLeft; $pausedLeft"

    # The thousand that was removed is not the newest, so the first rows are what they were.
    Set-PageFieldText -Window $window -Name $searchField -Text ""
    $longAgain = @(Wait-ListRows -Window $window -TimeoutMilliseconds 15000 -Holds {
            param($shown)
            (Get-ListRowCount -Window $window) -eq $Records - 1000 -and $shown[0].Position -eq 0 -and (Test-PartRows -Rows $shown -Count $Records)
        })
    Add-Check $checks "the field emptied, the long list shows the $leftSaid downloads that are left, the newest first as before" ($longAgain.Count -gt 0) "rows the list says it has: $(Get-ListRowCount -Window $window); $(Get-RowsSaid -Window $window -Most 1)"

    # Shown by a group that holds none of them.
    Invoke-PageButtonLike -Window $window -Pattern '^Completed 0$'
    $emptyGroup = Wait-PageText -Window $window -Pattern '^No download is in this group\.$'
    $rowsOfTheGroup = Get-ListRowCount -Window $window
    Add-Check $checks "a group that holds none of them shows the list with its heads and no row, and says that no download is in the group" (
        [bool]$emptyGroup -and $rowsOfTheGroup -eq 0 -and @(Get-ListRows -Window $window).Count -eq 0) "$emptyGroup; rows the list says it has: $rowsOfTheGroup"
    Invoke-PageButtonLike -Window $window -Pattern ('^All ' + [regex]::Escape($leftSaid) + '$')
    $allLong = @(Wait-ListRows -Window $window -TimeoutMilliseconds 15000 -Holds {
            param($shown)
            (Get-ListRowCount -Window $window) -eq $Records - 1000 -and (Test-PartRows -Rows $shown -Count $Records)
        })
    Add-Check $checks "and the first group shows all $leftSaid again" ($allLong.Count -gt 0) (Get-RowsSaid -Window $window -Most 1)

    # The second run ends.
    $watch.Restart()
    $requestCode = Request-ProgramQuit
    $quit = $program.WaitForExit($quitWithin)
    $nothingLeft = Wait-Until -TimeoutMilliseconds 5000 -IntervalMilliseconds 200 -Condition {
        @(Get-RunningPrograms).Count -eq 0 -and @(Get-RunningEngines).Count -eq 0 -and @(Get-WebViewProcesses).Count -eq 0
    }
    Add-Check $checks "--quit ends the second run within $($quitWithin / 1000) s, with exit code 0, and no process is left behind" (
        $quit -and $requestCode -eq 0 -and $program.ExitCode -eq 0 -and [bool]$nothingLeft) "$($watch.ElapsedMilliseconds) ms"
    Add-Check $checks "the database of the long list was closed cleanly: no write-ahead log remains" (
        (Test-Path -LiteralPath (Join-Path $longData "dlm.sqlite3")) -and -not (Test-Path -LiteralPath (Join-Path $longData "dlm.sqlite3-wal")))

    # --- What the second test server saw -------------------------------------------------------
    # The addresses of every download that was at rest when a run of the program began are its
    # own. A program that left them alone asked it nothing.
    $accountAtRest = Stop-FaultServer -Server $small
    $small = $null
    $askedThen = "it gave no account"
    if ($null -ne $accountAtRest) {
        $askedThen = "$($accountAtRest.requests) requests at the end"
    }
    Add-Check $checks "the server of the downloads at rest was asked nothing by the program: what is paused, complete or failed is left alone, in a list of a hundred and in one of $recordsSaid, and so is what is stopped or removed" (
        $null -ne $accountAtRest -and [long]$accountAtRest.requests -eq $askedAtRest -and
        [long]$accountAtRest.violations -eq 0) "$askedAtRest requests before the program started; $askedThen"

    # --- What the second run left on record ----------------------------------------------------
    # The engine's own service counts what is in the data folder of that run.
    $service = Start-EngineService -Path $programs.Harness -DataDir $longData
    $null = Send-ServiceHello -Service $service
    $onRecordLong = Get-ServiceResult -Service $service -Method "downloads.counts"
    $endedThen = Stop-EngineService -Service $service
    $service = $null
    Add-Check $checks "the thousand that was stopped and removed is no longer on record: the engine's service counts $leftSaid downloads there, all of them paused" (
        [long]$onRecordLong.all -eq $Records - 1000 -and [long]$onRecordLong.paused -eq $Records - 1000 -and
        [long]$onRecordLong.stopped -eq 0 -and $endedThen.ExitCode -eq 0) "on record: $($onRecordLong.all); paused: $($onRecordLong.paused); stopped: $($onRecordLong.stopped)"

    # --- A third run of the program: downloads are added through the window --------------------
    # On a record that holds no download, in a folder of its own inside the folder of this test,
    # against a server of its own, so that what the two runs before it counted stays as it was.
    $addFolders = Join-Path $folders $addBelow
    $addData = Join-Path $addFolders "data"
    # What the program proposes for downloads in a run that was given a folder to keep to
    # (apps\desktop\src-tauri\src\folders.rs).
    $proposed = Join-Path $addFolders "downloads"
    $chosenFolder = Join-Path $addFolders $markFolder
    $listFolder = Join-Path $addFolders $markListFolder
    $listFile = Join-Path $listFolder "$markListName.txt"
    $null = New-Item -ItemType Directory -Force -Path $proposed, $chosenFolder, $listFolder
    $addServer = Start-FaultServer -Path $programs.Server -Arguments @("--size", "$addSize")
    $from = "http://$($addServer.Info.address)"
    # To the server of the script, whatever this machine is set to, as in the first run.
    $service = Start-EngineService -Path $programs.Harness -DataDir $addData
    $null = Send-ServiceHello -Service $service
    $null = Get-ServiceResult -Service $service -Method "settings.set" -Params @{ engine = @{ proxy = @{ kind = "none" } } }
    $null = Stop-EngineService -Service $service
    $service = $null

    # The three tools of the media manager, as the stand-in of the tests (Phase 9, subphase 9D):
    # copied under their names into a folder that goes first on the PATH of this run, so that the
    # engine finds them before any copy this machine has, with what the probe prints beside them
    # (the fixture of a video whose picture and sound come apart, without the pictures of its
    # source, so that no host is asked for one) and what a job of FFmpeg is to do (twelve steps,
    # a quarter of a second each). The PATH of the script is as it was once the program has
    # started: the engine takes the one it was started with.
    $toolsOnPath = Join-Path $addFolders "tools-on-path"
    $null = New-Item -ItemType Directory -Force -Path $toolsOnPath
    foreach ($tool in @("yt-dlp.exe", "ffmpeg.exe", "ffprobe.exe")) {
        Copy-Item -LiteralPath $standIn -Destination (Join-Path $toolsOnPath $tool)
    }
    $probeFixture = Join-Path (Get-RepositoryRoot) "crates\media-manager\tests\fixtures\probe\video.json"
    $probeDocument = [IO.File]::ReadAllText($probeFixture)
    $probeDocument = $probeDocument -replace '(?s)"thumbnails": \[.*?\],\s*', '' -replace '"thumbnail": "[^"]*",\s*', ''
    if ($probeDocument -match '"thumbnail') {
        throw "The fixture of the probe still names a picture of the source."
    }
    [IO.File]::WriteAllText((Join-Path $toolsOnPath "probe.json"), $probeDocument)
    [IO.File]::WriteAllText((Join-Path $toolsOnPath "job.txt"), "steps=12`nms=250`n")
    $pairTitle = "A walk through the old town (4K)"
    $pairAddress = "https://media.example/watch?v=e2e-pair&bytes_137=3000000&bytes_140=1000000&step=100000&ms=5"

    Assert-ProgramNotRunning
    $watch.Restart()
    $addStarted = $true
    $pathBefore = $env:PATH
    $env:PATH = "$toolsOnPath;$pathBefore"
    try {
        $program = Start-Program -Below $addBelow
    } finally {
        $env:PATH = $pathBefore
    }
    $window = Wait-MainWindow -ProcessId $program.Id
    if ($null -eq $window) {
        throw "The program showed no window on its third run."
    }
    $status = Wait-EngineStatus -Window $window
    if (-not $status) {
        throw "The interface did not connect to the engine on the third run of the program."
    }
    $nothingYet = Wait-PageText -Window $window -Pattern '^No downloads yet$'
    $addsOne = Find-PageElement -Window $window -Name "Add" -Kind "Button"
    $addsMany = Find-PageElement -Window $window -Name "Add many" -Kind "Button"
    Add-Check $checks "a third run of the program starts on a record that holds no download, and its window offers to add one and to add many" (
        [bool]$nothingYet -and $null -ne $addsOne -and $null -ne $addsMany -and (Get-ListRowCount -Window $window) -eq 0) "$status"

    # The dialog for one address, and the folder it shows.
    Invoke-PageButton -Window $window -Name "Add"
    $opened = Wait-PageElement -Window $window -Name "Address" -Kind "Edit"
    if ($null -eq $opened) {
        throw "The dialog that adds a download did not open."
    }
    $folderSaid = Get-PageFieldText -Window $window -Name "Folder"
    $texts = Get-PageTexts -Window $window
    $saysProposal = @($texts | Where-Object { $_ -like "This folder is a proposal*" }).Count -eq 1
    $boxAtFirst = Test-PageBoxTicked -Window $window -Name $rememberBox
    Add-Check $checks "the dialog that adds a download shows the folder this run names for downloads, says that it is a proposal, and leaves the box empty that would make it the folder for downloads" (
        $folderSaid -eq $proposed -and $saysProposal -and $boxAtFirst -eq $false) "the folder it shows: $folderSaid"

    # The address, and what the server says of the file.
    $first = "$from/files/$markPath/report.pdf?token=$markQuery"
    $askedAtFirst = Get-ServerRequests -Server $addServer
    Set-PageFieldText -Window $window -Name "Address" -Text $first
    Start-Sleep -Milliseconds (Get-Patient 700)
    $askedWhileGiven = Get-ServerRequests -Server $addServer
    $notAskedSaid = @(Get-PageTexts -Window $window | Where-Object { $_ -like "The server is asked about the file when*" }).Count -eq 1
    # The address field is left for the next one: the keys go to the field of the folder.
    Set-PageFieldFocus -Window $window -Name "Folder"
    $nameSaid = Wait-PageText -Window $window -Pattern '^report\.pdf$'
    $texts = Get-PageTexts -Window $window
    $askedWhenLeft = Get-ServerRequests -Server $addServer
    Add-Check $checks "the server is asked about the file when the address field is left, and not while the address is put into it: the dialog then shows the name, the size and the type the server says" (
        $askedWhileGiven -eq $askedAtFirst -and $notAskedSaid -and [bool]$nameSaid -and ($texts -contains "1.0 MiB") -and
        ($texts -contains "application/octet-stream") -and $askedWhenLeft -gt $askedAtFirst) "requests to the server: $askedAtFirst before, $askedWhileGiven with the address in the field, $askedWhenLeft when the field was left"

    # The folder, chosen in the dialog of the system that the page asks the shell for. That
    # dialog comes to the front; what had the keys before gets them back.
    $holder = Get-HolderOfTheKeys
    Invoke-PageButton -Window $window -Name "Choose"
    $picked = Complete-SystemDialog -Window $window -Kind Folder -Path $chosenFolder
    $keysBack = Set-HolderOfTheKeys -Holder $holder
    $folderChosen = Wait-Until -TimeoutMilliseconds 5000 -IntervalMilliseconds 100 -Condition {
        (Get-PageFieldText -Window $window -Name "Folder") -eq $chosenFolder
    }
    Add-Check $checks "a folder that is chosen in the system's own dialog, which the page asks the shell for, is the folder the dialog shows" (
        $picked.Shown -and $picked.Answered -and $picked.Title -eq "Choose the folder for downloads" -and [bool]$folderChosen) "the system's dialog was there for $($picked.Milliseconds) ms; the keys went back to what had them: $keysBack"
    if (-not $folderChosen) {
        throw "The folder could not be chosen in the system's dialog."
    }

    # Everything else the dialog is given, and the word to add.
    Set-PageBoxTicked -Window $window -Name $rememberBox
    Open-PageFold -Window $window -Name "More options"
    Set-PageFieldText -Window $window -Name "Name of the file" -Text $markName
    Set-PageFieldText -Window $window -Name "The page the address was found on" -Text "$from/$markReferrer.html"
    Set-PageFieldText -Window $window -Name "Digest the file must have" -Text "sha-256:$($addServer.Info.sha256)"
    Set-PageFieldText -Window $window -Name "User" -Text $markUser
    Set-PageFieldText -Window $window -Name "Password" -Text $markPassword
    $passwordField = Find-PageElement -Window $window -Name "Password" -Kind "Edit"
    $isPassword = $null -ne $passwordField -and [bool]$passwordField.Current.IsPassword
    $inFolderBefore = @(Get-ChildItem -LiteralPath $chosenFolder -Force).Count
    Invoke-PageButton -Window $window -Name "Add download"
    $closed = Wait-Until -TimeoutMilliseconds 10000 -IntervalMilliseconds 100 -Condition {
        $null -eq (Find-PageElement -Window $window -Name "Address" -Kind "Edit")
    }
    $saidAdded = Wait-PageText -Window $window -Pattern ('^Added ' + [regex]::Escape($markName) + '\.$')
    $completeRow = Wait-ListRow -Window $window -Position 0 -Pattern ('^' + [regex]::Escape($markName) + ' 1\.0 MiB 100 % Completed$') -TimeoutMilliseconds 30000
    $fetchedFile = Join-Path $chosenFolder $markName
    $fetchedSha = "no file"
    if (Test-Path -LiteralPath $fetchedFile) {
        $fetchedSha = Get-Sha256 -Path $fetchedFile
    }
    Add-Check $checks "the download is added by the word of the dialog and by nothing before it: the dialog closes, the page says that the download was added, and its row says that it is complete" (
        $inFolderBefore -eq 0 -and [bool]$closed -and [bool]$saidAdded -and [bool]$completeRow -and (Get-ListRowCount -Window $window) -eq 1) "$completeRow"
    Add-Check $checks "the file is in the folder that was chosen, under the name the dialog was given, and is the file the server says it serves" (
        $fetchedSha -eq "$($addServer.Info.sha256)") "SHA-256 of the file: $fetchedSha"
    Add-Check $checks "the password was typed into a field that says of itself that it shows none of what it holds" ($isPassword)

    # The next dialog: the folder is the setting now, and nothing of the dialog before is in it.
    Invoke-PageButton -Window $window -Name "Add"
    $null = Wait-PageElement -Window $window -Name "Address" -Kind "Edit"
    $folderThen = Get-PageFieldText -Window $window -Name "Folder"
    $texts = Get-PageTexts -Window $window
    $proposesThen = @($texts | Where-Object { $_ -like "This folder is a proposal*" }).Count
    $boxThen = Test-PageBoxTicked -Window $window -Name $rememberBox
    Add-Check $checks "the folder that was chosen is the folder for downloads from then on, as its box said: the next dialog opens with it, proposes nothing, and has no box for it" (
        $folderThen -eq $chosenFolder -and $proposesThen -eq 0 -and $null -eq $boxThen) "the folder it shows: $folderThen"
    $addressThen = Get-PageFieldText -Window $window -Name "Address"
    Open-PageFold -Window $window -Name "More options"
    $heldThen = @(
        $addressThen,
        (Get-PageFieldText -Window $window -Name "Name of the file"),
        (Get-PageFieldText -Window $window -Name "The page the address was found on"),
        (Get-PageFieldText -Window $window -Name "Digest the file must have"),
        (Get-PageFieldText -Window $window -Name "User")
    )
    # A field for a password may not say what it holds. One that says so, says that it holds nothing.
    $passwordThen = Get-PageFieldText -Window $window -Name "Password"
    Add-Check $checks "a dialog that is opened again holds nothing of the one before: no address, no name, no page, no digest, no user and no password" (
        @($heldThen | Where-Object { $_ -ne "" }).Count -eq 0 -and ($null -eq $passwordThen -or $passwordThen -eq "")) "the field of the password says that it holds '$passwordThen'"

    # The address that is on record already.
    Set-PageFieldText -Window $window -Name "Address" -Text $first
    Invoke-PageButton -Window $window -Name "Add download"
    $onRecordSaid = Wait-PageText -Window $window -Pattern '^This address is on record already$'
    $whichSaid = Wait-PageText -Window $window -Pattern ('^It is ' + [regex]::Escape($markName) + ': Completed, added \d{4}-\d\d-\d\d \d\d:\d\d\. Nothing was added\.$')
    $offers = @("Show it in the list", "Add it again", "Cancel" | Where-Object { $null -ne (Find-PageElement -Window $window -Name $_ -Kind "Button") })
    Add-Check $checks "an address that is on record already is not added: the dialog says which download has it, and offers to show that download, to add the address again, or to leave it" (
        [bool]$onRecordSaid -and [bool]$whichSaid -and $offers.Count -eq 3) "$whichSaid"
    Invoke-PageButton -Window $window -Name "Show it in the list"
    $closed = Wait-Until -TimeoutMilliseconds 10000 -IntervalMilliseconds 100 -Condition {
        $null -eq (Find-PageElement -Window $window -Name "Address" -Kind "Edit")
    }
    $shownRow = Wait-ListRow -Window $window -Position 0 -Pattern ('^' + [regex]::Escape($markName) + ' ')
    $selected = Wait-Until -TimeoutMilliseconds 5000 -IntervalMilliseconds 100 -Condition {
        Test-ListRowSelected -Window $window -Position 0
    }
    $searchedFor = Get-PageFieldText -Window $window -Name $searchField
    $oneSelected = @(Get-PageTexts -Window $window | Where-Object { $_ -eq "1 selected" }).Count -eq 1
    Add-Check $checks "asked to show it, the page lists the download that has the address, found by that address, and selects it; nothing was added" (
        [bool]$closed -and [bool]$shownRow -and [bool]$selected -and $oneSelected -and $searchedFor -eq $first -and
        (Get-ListRowCount -Window $window) -eq 1) "the list is searched for: $searchedFor"
    Set-PageFieldText -Window $window -Name $searchField -Text ""
    $null = Wait-Until -TimeoutMilliseconds 5000 -IntervalMilliseconds 100 -Condition {
        @(Get-PageTexts -Window $window | Where-Object { $_ -eq "1 selected" }).Count -eq 0
    }

    # A download that is added paused, with a user and a password: they stay with it.
    Invoke-PageButton -Window $window -Name "Add"
    $null = Wait-PageElement -Window $window -Name "Address" -Kind "Edit"
    Set-PageFieldText -Window $window -Name "Address" -Text "$from/files/$markPath/kept.bin"
    Open-PageFold -Window $window -Name "More options"
    Set-PageFieldText -Window $window -Name "User" -Text $markUser
    Set-PageFieldText -Window $window -Name "Password" -Text $markPassword
    Set-PageBoxTicked -Window $window -Name "Put it on record paused"
    Invoke-PageButton -Window $window -Name "Add download"
    $pausedRow = Wait-ListRow -Window $window -Position 0 -Pattern '^kept\.bin Paused$'
    $askedOncePaused = Get-ServerRequests -Server $addServer
    Start-Sleep -Milliseconds (Get-Patient 1500)
    $askedWhilePaused = Get-ServerRequests -Server $addServer
    Add-Check $checks "a download that is added paused is on record paused, has learned nothing of its file, and its server is asked nothing while it rests" (
        [bool]$pausedRow -and $askedWhilePaused -eq $askedOncePaused -and (Get-ListRowCount -Window $window) -eq 2) "$pausedRow; requests to the server: $askedOncePaused, and $askedWhilePaused a moment later"

    # The dialog for many addresses: a text file, picked in the file chooser of the WebView,
    # which comes to the front as the dialog for a folder did.
    $inFile = @("$from/files/$markPath/from-a-file-1.bin", "$from/files/$markPath/from-a-file-2.bin")
    [System.IO.File]::WriteAllText($listFile, "# $markLine`r`n$($inFile[0])`r`nno address stands in this line`r`n<$($inFile[1])>`r`n")
    Invoke-PageButton -Window $window -Name "Add many"
    $openedMany = Wait-PageElement -Window $window -Name "Addresses" -Kind "Edit"
    if ($null -eq $openedMany) {
        throw "The dialog that adds many downloads did not open."
    }
    $holder = Get-HolderOfTheKeys
    Invoke-PageButton -Window $window -Name "Read a text file"
    $pickedFile = Complete-SystemDialog -Window $window -Kind File -Path $listFile
    $keysBack = Set-HolderOfTheKeys -Holder $holder
    $ofTheFile = ($inFile -join "`n") + "`n"
    $fieldHolds = Wait-Until -TimeoutMilliseconds 5000 -IntervalMilliseconds 100 -Condition {
        (Get-PageFieldText -Window $window -Name "Addresses") -eq $ofTheFile
    }
    $readSaid = Wait-PageText -Window $window -Pattern '^2 addresses read\.$' -TimeoutMilliseconds 5000
    Add-Check $checks "a text file that is picked in the WebView's own file chooser is read for its addresses: the two it holds stand in the field, and nothing else of the file" (
        $pickedFile.Shown -and $pickedFile.Answered -and [bool]$fieldHolds -and [bool]$readSaid) "the file chooser was there for $($pickedFile.Milliseconds) ms; the keys went back to what had them: $keysBack; $readSaid"
    if (-not $fieldHolds) {
        throw "The text file could not be picked in the file chooser."
    }

    # More addresses: one that is on record, one that is none, and two new ones.
    $notOne = "http://256.256.256.256/$markPath/x.bin"
    $manyMore = @($first, $notOne, "$from/files/$markPath/many-1.bin", "$from/files/$markPath/many-2.bin")
    Set-PageFieldText -Window $window -Name "Addresses" -Text ($ofTheFile + ($manyMore -join "`n"))
    $sixRead = Wait-PageText -Window $window -Pattern '^6 addresses read\.$' -TimeoutMilliseconds 5000
    Open-PageFold -Window $window -Name "More options"
    Set-PageFieldText -Window $window -Name "User" -Text $markUserOfMany
    Set-PageFieldText -Window $window -Name "Password" -Text $markPasswordOfMany
    $askedBeforeCheck = Get-ServerRequests -Server $addServer
    Invoke-PageButtonLike -Window $window -Pattern '^Check 6 addresses$'
    $checkedSaid = Wait-PageText -Window $window -Pattern '^4 would be taken, 2 would not\. No server has been asked\.$'
    $texts = Get-PageTexts -Window $window
    $reasons = @(
        "the address is on record already, as download 1",
        "the address cannot be read: invalid IPv4 address"
    )
    $reasonsSaid = @($reasons | Where-Object { $texts -contains $_ })
    $tickedAtFirst = @($inFile + $manyMore | Where-Object { (Test-PageBoxTicked -Window $window -Name $_) -eq $true })
    $askedAfterCheck = Get-ServerRequests -Server $addServer
    Add-Check $checks "the addresses are checked before any is added, and no server is asked for it: each is listed with whether it would be taken, the two that would not be with the reason, and only what would be taken is ticked" (
        [bool]$sixRead -and [bool]$checkedSaid -and $reasonsSaid.Count -eq 2 -and $tickedAtFirst.Count -eq 4 -and
        (Test-PageBoxTicked -Window $window -Name $first) -eq $false -and (Test-PageBoxTicked -Window $window -Name $notOne) -eq $false -and
        $askedAfterCheck -eq $askedBeforeCheck) "$checkedSaid Requests to the server: $askedBeforeCheck before the check, $askedAfterCheck after it"

    # One tick is taken away; an address that would not be taken takes no tick.
    Clear-PageBox -Window $window -Name $manyMore[3]
    try {
        $refusedBox = Find-PageElement -Window $window -Name $first -Kind "CheckBox"
        Invoke-AndReturnTheKeys {
            $refusedBox.GetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern).Toggle()
        }
    } catch {
        # A box that cannot be ticked may refuse to be asked.
    }
    $threeLeft = Wait-Until -TimeoutMilliseconds 5000 -IntervalMilliseconds 100 -Condition {
        Find-PageButtonLike -Window $window -Pattern '^Add 3 downloads$'
    }
    $stillNot = (Test-PageBoxTicked -Window $window -Name $first) -eq $false
    Invoke-PageButtonLike -Window $window -Pattern '^Add 3 downloads$'
    $closed = Wait-Until -TimeoutMilliseconds 15000 -IntervalMilliseconds 100 -Condition {
        $null -eq (Find-PageElement -Window $window -Name "Addresses" -Kind "Edit")
    }
    $saidMany = Wait-PageText -Window $window -Pattern '^Added 3 downloads\.$'
    $allThere = Wait-Until -TimeoutMilliseconds 30000 -IntervalMilliseconds 200 -Condition {
        $now = Get-PageTexts -Window $window
        ($now -contains "All 5") -and ($now -contains "Completed 4") -and ($now -contains "Paused 1")
    }
    $wanted = @("from-a-file-1.bin", "from-a-file-2.bin", "many-1.bin")
    $asServed = @($wanted | Where-Object {
            $one = Join-Path $chosenFolder $_
            (Test-Path -LiteralPath $one) -and (Get-Sha256 -Path $one) -eq "$($addServer.Info.sha256)"
        })
    $notWanted = @("many-2.bin", "x.bin" | Where-Object { Test-Path -LiteralPath (Join-Path $chosenFolder $_) })
    Add-Check $checks "what was left ticked is added, and nothing else: the page says that three downloads were added, each is fetched to its end as the server serves it, and the address whose tick was taken away and the two that would not be taken are not fetched" (
        [bool]$threeLeft -and $stillNot -and [bool]$closed -and [bool]$saidMany -and [bool]$allThere -and
        $asServed.Count -eq 3 -and $notWanted.Count -eq 0 -and (Get-ListRowCount -Window $window) -eq 5) "files as the server serves them: $($asServed -join ', ')"


    # Details, with three decisions made through the window. Use a distinct address for
    # each and check each file, not just the status reported by the page.
    $existingPath = Join-Path $chosenFolder 'exists.bin'
    [IO.File]::WriteAllText($existingPath, 'keep this until overwrite is confirmed')
    foreach ($caseName in @('exists.bin', 'signin.bin', 'expires.bin')) {
        Invoke-PageButton -Window $window -Name 'Add'
        $null = Wait-PageElement -Window $window -Name 'Address' -Kind 'Edit'
        Set-PageFieldText -Window $window -Name 'Address' -Text "$from/$caseName"
        Invoke-PageButton -Window $window -Name 'Add download'
        $waitingPattern = '^' + [regex]::Escape($caseName) + ' .*Waits for you$'
        $waitingRow = Wait-ListRow -Window $window -Position 0 -Pattern $waitingPattern -TimeoutMilliseconds 15000
        if (-not $waitingRow) {
            throw "No wait for $caseName."
        }
        Select-ListRow -Window $window -Position 0
        Invoke-PageButton -Window $window -Name 'Details'
        $detailsShown = Wait-PageText -Window $window -Pattern '^Saved parts$'
        Add-Check $checks "Details shows what was saved for $caseName" ([bool]$detailsShown) "$waitingRow"
        switch ($caseName) {
            'exists.bin' {
                Invoke-PageButton -Window $window -Name 'Overwrite'
                $confirmButton = Wait-PageElement -Window $window -Name 'Confirm: Overwrite' -Kind 'Button'
                Add-Check $checks 'a file is untouched until overwrite is confirmed' (
                    $null -ne $confirmButton -and [IO.File]::ReadAllText($existingPath) -eq 'keep this until overwrite is confirmed')
                Invoke-PageButton -Window $window -Name 'Confirm: Overwrite'
            }
            'signin.bin' {
                Set-PageFieldText -Window $window -Name 'User' -Text $markUser
                Set-PageFieldText -Window $window -Name 'Password' -Text $markPassword
                Invoke-PageButton -Window $window -Name 'Sign in'
            }
            'expires.bin' {
                Set-PageFieldText -Window $window -Name 'New address' -Text "$from/replacement/expires.bin"
                Invoke-PageButton -Window $window -Name 'Replace address'
            }
        }
        $canHash = Wait-PageElement -Window $window -Name 'Calculate SHA-256' -Kind 'Button' -TimeoutMilliseconds 15000
        if ($null -eq $canHash) {
            throw "The download of $caseName did not finish after the answer."
        }
        Invoke-PageButton -Window $window -Name 'Calculate SHA-256'
        $hashSaid = Wait-PageText -Window $window -Pattern ('^Current file: sha-256:' + $addServer.Info.sha256 + '$')
        $hashOnDisk = Get-Sha256 -Path (Join-Path $chosenFolder $caseName)
        Add-Check $checks "the panel and the file agree with the server after the answer for $caseName" (
            [bool]$hashSaid -and $hashOnDisk -eq $addServer.Info.sha256)
        Invoke-PageButton -Window $window -Name 'Close'
        $null = Wait-PageElement -Window $window -Name 'Add' -Kind 'Button'
    }

    # A pair of streams through the stand-ins, and a remux of what they were merged into (Phase 9,
    # subphase 9D; docs/phase-9-plan.md, section 7). The Media dialog asks for the words of the
    # Media page to be acknowledged first, looks the address up through the stand-in for yt-dlp,
    # and lists the pair the tool would merge first; added, it is fetched as two streams, which
    # the stand-in for FFmpeg merges, and the row says so while it does. Then the file is put
    # into mkv from its details, by a job queued through Convert...,  and its source is left as it
    # was.
    Invoke-PageButton -Window $window -Name "Add media"
    $mediaOpened = Wait-PageElement -Window $window -Name "I understand" -Kind "Button"
    if ($null -eq $mediaOpened) {
        throw "The Media dialog did not open with the words to acknowledge."
    }
    $addressHeld = Find-PageElement -Window $window -Name "Address of the page" -Kind "Edit"
    $heldBack = $null -eq $addressHeld -or -not $addressHeld.Current.IsEnabled
    Invoke-PageButton -Window $window -Name "I understand"
    $acknowledged = Wait-Until -TimeoutMilliseconds 10000 -IntervalMilliseconds 100 -Condition {
        $field = Find-PageElement -Window $window -Name "Address of the page" -Kind "Edit"
        $null -ne $field -and $field.Current.IsEnabled -and $null -eq (Find-PageElement -Window $window -Name "I understand" -Kind "Button")
    }
    Add-Check $checks "the Media dialog holds its address back until the words of the Media page are acknowledged, and takes it once they are" (
        $heldBack -and [bool]$acknowledged)
    Set-PageFieldText -Window $window -Name "Address of the page" -Text $pairAddress
    Invoke-PageButton -Window $window -Name "Look it up"
    $titleSaid = Wait-PageText -Window $window -Pattern ('^' + [regex]::Escape($pairTitle) + '$') -TimeoutMilliseconds 30000
    $pairOption = "137+140 (picture and sound apart, merged by FFmpeg after the transfer)"
    $pairOffered = Wait-PageElement -Window $window -Name $pairOption -Kind "RadioButton"
    Add-Check $checks "looked up through the stand-in for yt-dlp, the page is shown with its title, and the pair of streams the tool would merge is offered with the words that FFmpeg merges it after the transfer" (
        [bool]$titleSaid -and $null -ne $pairOffered) "$titleSaid"
    if ($null -eq $pairOffered) {
        throw "The Media dialog offered no pair."
    }
    Select-PageOption -Window $window -Name $pairOption
    $pairFolder = Get-PageFieldText -Window $window -Name "Folder"
    if (-not $pairFolder) {
        throw "The Media dialog shows no folder."
    }
    Invoke-DialogButton -Window $window -Dialog "Add media" -Name "Add"
    $pairRow = '^' + [regex]::Escape("$pairTitle.mp4") + ' '
    $merging = Wait-ListRow -Window $window -Position 0 -Pattern ($pairRow + '.*Merg') -TimeoutMilliseconds 30000
    $merged = Wait-ListRow -Window $window -Position 0 -Pattern ($pairRow + '.*Completed$') -TimeoutMilliseconds 30000
    $mergedFile = Join-Path $pairFolder "$pairTitle.mp4"
    $mergedBytes = if (Test-Path -LiteralPath $mergedFile) { (Get-Item -LiteralPath $mergedFile).Length } else { -1 }
    # The stand-in notes how it was started in a `.runs` file beside each output; those are not
    # the engine's.
    $leftOfThePair = @(Get-ChildItem -LiteralPath $pairFolder -File | Where-Object { $_.Name -like "$pairTitle*" -and $_.Name -ne "$pairTitle.mp4" -and $_.Extension -ne ".runs" })
    Add-Check $checks "the pair is fetched as two streams through the stand-in for yt-dlp and merged by the stand-in for FFmpeg: the row says that it is being merged, then that it is complete, and the folder holds the merged file alone, as long as the longer stream, with no stream and no part beside it" (
        [bool]$merging -and [bool]$merged -and $mergedBytes -eq 3000000 -and $leftOfThePair.Count -eq 0) "while merging: $merging; then: $merged; beside the file: $(@($leftOfThePair | ForEach-Object { $_.Name }) -join ', ')"
    if (-not $merged) {
        throw "The pair was not merged."
    }
    $mergedHash = Get-Sha256 -Path $mergedFile

    # The remux, from the details of the merged download.
    Select-ListRow -Window $window -Position 0
    Invoke-PageButton -Window $window -Name "Details"
    $convertButton = "Convert" + [char]0x2026
    Invoke-PageButton -Window $window -Name $convertButton
    $intoMkv = "Put into mkv (stream copy of the picture and the sound; subtitles, attachments and data streams are left out)"
    $remuxOffered = Wait-PageElement -Window $window -Name $intoMkv -Kind "RadioButton" -TimeoutMilliseconds 15000
    Add-Check $checks "Convert... in the details asks the engine what the file allows, and the copy of FFmpeg in use offers to put it into mkv, with the words that subtitles, attachments and data streams are left out" (
        $null -ne $remuxOffered)
    if ($null -eq $remuxOffered) {
        throw "The remux into mkv was not offered."
    }
    Select-PageOption -Window $window -Name $intoMkv
    $outputNamed = Wait-Until -TimeoutMilliseconds 5000 -IntervalMilliseconds 100 -Condition {
        (Get-PageFieldText -Window $window -Name "Name of the output") -eq "$pairTitle.mkv"
    }
    Invoke-PageButton -Window $window -Name "Queue the job"
    $queuedSaid = Wait-PageText -Window $window -Pattern '^Queued as job \d+\. The row says how it goes\.$'
    # The list is behind the details while they are open, and is read once they are closed; the
    # job takes three seconds through the stand-in.
    Invoke-PageButton -Window $window -Name "Close"
    $null = Wait-PageElement -Window $window -Name "Add" -Kind "Button"
    $remuxing = Wait-ListRow -Window $window -Position 0 -Pattern ($pairRow + '.*Remux') -TimeoutMilliseconds 30000
    $remuxed = Wait-ListRow -Window $window -Position 0 -Pattern ($pairRow + '.*Completed$') -TimeoutMilliseconds 30000
    Select-ListRow -Window $window -Position 0
    Invoke-PageButton -Window $window -Name "Details"
    $jobSaid = Wait-PageText -Window $window -Pattern '^Remux, completed \(job \d+\)$'
    $remuxedFile = Join-Path $pairFolder "$pairTitle.mkv"
    $remuxedBytes = if (Test-Path -LiteralPath $remuxedFile) { (Get-Item -LiteralPath $remuxedFile).Length } else { -1 }
    $sourceAsItWas = (Test-Path -LiteralPath $mergedFile) -and (Get-Sha256 -Path $mergedFile) -eq $mergedHash
    $partsLeft = @(Get-ChildItem -LiteralPath $pairFolder -File | Where-Object { $_.Name -like "*.part" })
    Add-Check $checks "the remux is queued with the name of its output proposed, the row says that the file is being put into mkv and then that the download is complete, the details name the job as a remux that completed, and the folder holds the mkv beside the source, which is as it was, with no part left" (
        [bool]$outputNamed -and [bool]$queuedSaid -and [bool]$remuxing -and [bool]$remuxed -and [bool]$jobSaid -and
        $remuxedBytes -eq 3000000 -and $sourceAsItWas -and $partsLeft.Count -eq 0) "queued: $queuedSaid; while remuxing: $remuxing; then: $remuxed; the details: $jobSaid"
    Invoke-PageButton -Window $window -Name "Close"
    $null = Wait-PageElement -Window $window -Name "Add" -Kind "Button"

    # What the page still shows of what was typed into its dialogs.
    $secrets = @($markUser, $markPassword, $markUserOfMany, $markPasswordOfMany)
    $texts = Get-PageTexts -Window $window
    $shownSecrets = @($texts | Where-Object { $text = $_; @($secrets | Where-Object { $text.Contains($_) }).Count -gt 0 })
    Add-Check $checks "after its dialogs the page shows no user and no password that was typed into them" ($shownSecrets.Count -eq 0)

    # The third run ends.
    $watch.Restart()
    $requestCode = Request-ProgramQuit
    $quit = $program.WaitForExit($quitWithin)
    $nothingLeft = Wait-Until -TimeoutMilliseconds 5000 -IntervalMilliseconds 200 -Condition {
        @(Get-RunningPrograms).Count -eq 0 -and @(Get-RunningEngines).Count -eq 0 -and @(Get-WebViewProcesses).Count -eq 0
    }
    Add-Check $checks "--quit ends the third run within $($quitWithin / 1000) s, with exit code 0, and no process is left behind" (
        $quit -and $requestCode -eq 0 -and $program.ExitCode -eq 0 -and [bool]$nothingLeft) "$($watch.ElapsedMilliseconds) ms"

    # --- What the files of the third run hold of what was typed --------------------------------
    # The WebView keeps files of its own, below the cache of the run. Nothing that was typed
    # into a dialog, picked in one or said by one may be in them (docs/phase-5b-plan.md, section
    # 8, check 3): each text is looked for as it is written in UTF-8 and in UTF-16.
    $typed = @($markPath, $markQuery, $markName, $markReferrer, $markFolder, $markLine) + $secrets
    $webViewFiles = Join-Path $addFolders "cache\webview"
    $inWebView = Find-TextsInFolder -Folder $webViewFiles -Texts $typed
    Add-Check $checks "the WebView's own files hold nothing that was typed into the dialogs or read by them: no address, no name of a file, no folder for downloads, no user and no password" (
        $inWebView.Files -gt 0 -and $inWebView.Unread.Count -eq 0 -and $inWebView.Found.Count -eq 0) "$($inWebView.Files) files, $($inWebView.Bytes) bytes looked through; found: $($inWebView.Found.Count) $($inWebView.Found -join '; '); not read: $($inWebView.Unread.Count)"
    # Where the text file was picked is what the file chooser of the WebView is told, and a
    # WebView that is left to itself keeps that folder for its next file chooser: measured in
    # step 6 of Phase 5B, in its settings and in two files beside them. The program starts its
    # WebView in the mode in which it writes nothing of a session down (window.rs), and this
    # holds it to that.
    $ofTheList = Find-TextsInFolder -Folder $webViewFiles -Texts @($markListFolder, $markListName)
    $listSaid = "they name neither"
    if ($ofTheList.Found.Count -gt 0) {
        $listSaid = "found: $($ofTheList.Found -join '; ')"
    }
    Add-Check $checks "the WebView's own files name neither the text file that was picked nor the folder it was picked in" (
        $ofTheList.Unread.Count -eq 0 -and $ofTheList.Found.Count -eq 0) $listSaid
    # The data folder holds the record: the addresses are in it, and that this search finds
    # them shows that it finds what is there. A user and a password are in it sealed.
    $inData = Find-TextsInFolder -Folder $addData -Texts $secrets
    $recordInData = Find-TextsInFolder -Folder $addData -Texts @($markPath)
    Add-Check $checks "the data folder holds the addresses, which are the record, and no user and no password as they were typed" (
        $inData.Files -gt 0 -and $inData.Unread.Count -eq 0 -and $inData.Found.Count -eq 0 -and $recordInData.Found.Count -gt 0) "$($inData.Files) files, $($inData.Bytes) bytes looked through; found: $($inData.Found.Count) $($inData.Found -join '; ')"
    $inLog = Find-TextsInFolder -Folder (Join-Path $addFolders "logs") -Texts ($secrets + @($markQuery))
    Add-Check $checks "the program's log names no user, no password and no query of an address" (
        $inLog.Files -gt 0 -and $inLog.Unread.Count -eq 0 -and $inLog.Found.Count -eq 0) "$($inLog.Files) files, $($inLog.Bytes) bytes looked through; found: $($inLog.Found.Count) $($inLog.Found -join '; ')"

    # --- What the third run left on record -----------------------------------------------------
    $service = Start-EngineService -Path $programs.Harness -DataDir $addData
    $null = Send-ServiceHello -Service $service
    $onRecordAdded = Get-ServiceResult -Service $service -Method "downloads.counts"
    $settingsAdded = Get-ServiceResult -Service $service -Method "settings.get"
    $listAdded = Get-ServiceResult -Service $service -Method "downloads.list" -Params @{ length = 50 }
    $keptOne = @($listAdded.rows | Where-Object { "$(Get-JsonField $_ 'url')".EndsWith("/kept.bin") }) | Select-Object -First 1
    $keptStored = $null
    if ($null -ne $keptOne) {
        $keptDetail = Get-ServiceResult -Service $service -Method "downloads.get" -Params @{ id = [long]$keptOne.id }
        $keptStored = Get-JsonField $keptDetail "credentials_stored"
    }
    $replaced = $listAdded.rows | Where-Object { $_.url -eq "$from/replacement/expires.bin" } | Select-Object -First 1
    $reusedBytes = 0
    if ($null -ne $replaced) {
        $afterChange = Get-ServiceResult -Service $service -Method 'downloads.get' -Params @{ id = [long]$replaced.id; history = 50 }
        foreach ($entry in $afterChange.history) {
            if ($entry.kind -eq 'taken_up') {
                $reusedBytes = [long]$entry.bytes
            }
        }
    }
    Add-Check $checks 'replacing an expired address kept saved bytes on the same record' ($reusedBytes -gt 0) "$reusedBytes bytes"
    $endedAdded = Stop-EngineService -Service $service
    $service = $null
    $folderOnRecord = Get-JsonField (Get-JsonField $settingsAdded "engine") "download_folder"
    Add-Check $checks "the engine's own service counts nine downloads on the record of the third run, eight complete (the merged pair among them) and one paused, and names the folder that was chosen as the folder for downloads" (
        [long]$onRecordAdded.all -eq 9 -and [long]$onRecordAdded.completed -eq 8 -and [long]$onRecordAdded.paused -eq 1 -and
        $folderOnRecord -eq $chosenFolder -and $endedAdded.ExitCode -eq 0) "on record: $($onRecordAdded.all); completed: $($onRecordAdded.completed); paused: $($onRecordAdded.paused)"
    Add-Check $checks "the user and the password of the paused download are stored with it, sealed: the record says that they are there, and the data folder does not hold them as they were typed" (
        $keptStored -eq $true -and $inData.Found.Count -eq 0) "credentials_stored: $keptStored"

    # --- What the third test server saw --------------------------------------------------------
    $accountAdded = Stop-FaultServer -Server $addServer
    $addServer = $null
    $askedAdded = "it gave no account"
    if ($null -ne $accountAdded) {
        $askedAdded = "$($accountAdded.requests) requests on $($accountAdded.connections) connections"
    }
    Add-Check $checks "the server of the downloads that were added was asked for their files, and for nothing an engine must not ask" (
        $null -ne $accountAdded -and [long]$accountAdded.requests -ge 4 -and [long]$accountAdded.violations -eq 0) $askedAdded

    # --- A fourth run of the program: the settings, through their pages ------------------------
    # Since step 9 of Phase 5B the settings have six pages (docs/phase-5b-plan.md, section 4.8).
    # On a record of its own, the folder for downloads, a ceiling of one download at work, a
    # proxy with a sign-in, the Performance mode and the history are set through the window,
    # and two downloads are added: they go into that folder, one after the other, through that
    # proxy and signed in to it. The program is quit and started again, and the pages show
    # every setting as it was set. The password of the proxy is in none of the pages, none of
    # the WebView's files and none of the program's log, and the data folder holds it sealed
    # only. What holds from the next start alone, the history that is kept and the snapshots,
    # is held to being kept: their effect is the engine's tests'.
    $setFolders = Join-Path $folders $setBelow
    $setData = Join-Path $setFolders "data"
    $setDownloads = Join-Path $setFolders "into-this-folder"
    $null = New-Item -ItemType Directory -Force -Path $setDownloads
    $proxyUser = "proxy-user-7q4z"
    $proxyPassword = "proxy-password-7q4z"
    # Two files of a mebibyte, at a quarter of a mebibyte a second in all: one of them is at work
    # for a few seconds while the other waits.
    $setServer = Start-FaultServer -Path $programs.Server -Arguments @("--size", "1048576", "--rate-total", "262144")
    $setFrom = "http://$($setServer.Info.address)"
    $setProxy = Start-FaultProxy -Path $programs.Server -Arguments @("--kind", "http", "--user", $proxyUser, "--password", $proxyPassword)
    $proxyAddress = "http://$($setProxy.Info.address)"

    Assert-ProgramNotRunning
    $setStarted = $true
    $program = Start-Program -Below $setBelow
    $window = Wait-MainWindow -ProcessId $program.Id
    if ($null -eq $window -or -not (Wait-EngineStatus -Window $window)) {
        throw "The program did not start, or did not connect to its engine, on its fourth run."
    }
    Open-Settings -Window $window
    # Nine since subphase 6F of Phase 6: the queues, the schedules and the categories have a page
    # each (docs/phase-6-plan.md, section 4.8). Ten since subphase 7F of Phase 7: the browsers
    # (scripts\desktop-e2e-browsers.ps1 goes through that page). Eleven since subphase 8C of
    # Phase 8: the media (docs/phase-8-plan.md, section 2.13). Twelve since subphase 8F: the
    # playlists (section 4.9).
    $pages = @("General", "Downloads", "Connections", "Queues", "Schedules", "Categories", "Browsers", "Media", "Playlists", "Resources", "Storage", "Advanced" |
        Where-Object { $null -ne (Find-PageElement -Window $window -Name $_ -Kind "TabItem") })
    Add-Check $checks "the settings have twelve pages: General, Downloads, Connections, Queues, Schedules, Categories, Browsers, Media, Playlists, Resources, Storage and Advanced" (
        $pages.Count -eq 12) "pages: $($pages -join ', ')"

    # Downloads: the folder, typed and saved.
    Open-SettingsPage -Window $window -Name "Downloads"
    Set-PageFieldText -Window $window -Name "Folder" -Text $setDownloads
    Invoke-PageButton -Window $window -Name "Save the folder"
    $folderTaken = Wait-PageText -Window $window -Pattern ('goes into ' + [regex]::Escape($setDownloads) + '\.$')
    Add-Check $checks "a folder that is typed on the Downloads page is saved, and the page says that downloads go into it" ([bool]$folderTaken)

    # Connections: one download at work at once, and the proxy with its sign-in.
    Open-SettingsPage -Window $window -Name "Connections"
    Set-PageNumber -Window $window -Name "Downloads at work at once, at most" -Number 1
    Invoke-PageButton -Window $window -Name "Save: downloads at work at once"
    $ceilingTaken = Wait-PageText -Window $window -Pattern '^No more than 1, by your setting\.'
    Select-PageOption -Window $window -Name "Use this proxy"
    Set-PageFieldText -Window $window -Name "Address of the proxy" -Text $proxyAddress
    Set-PageFieldText -Window $window -Name "User for the proxy" -Text $proxyUser
    Set-PageFieldText -Window $window -Name "Password for the proxy" -Text $proxyPassword
    $passwordField = Find-PageElement -Window $window -Name "Password for the proxy" -Kind "Edit"
    $isPassword = $null -ne $passwordField -and [bool]$passwordField.Current.IsPassword
    Invoke-PageButton -Window $window -Name "Save the proxy"
    $signInStored = Wait-PageText -Window $window -Pattern 'A sign-in is stored for this proxy\. It is not shown\.'
    $userAfter = Get-PageFieldText -Window $window -Name "User for the proxy"
    $textsAfter = Get-PageTexts -Window $window
    $passwordShown = @($textsAfter | Where-Object { $_ -like "*$proxyPassword*" }).Count
    Add-Check $checks "a ceiling of one download at work, and a proxy with a sign-in, are saved on the Connections page: the page says that a sign-in is stored, empties the fields it was typed into, and shows the password nowhere" (
        [bool]$ceilingTaken -and [bool]$signInStored -and $isPassword -and $userAfter -eq "" -and $passwordShown -eq 0) "the ceiling of one was taken: $([bool]$ceilingTaken); the field of the password said of itself that it shows nothing: $isPassword"

    # Resources and Storage.
    Open-SettingsPage -Window $window -Name "Resources"
    Select-PageOption -Window $window -Name "Performance"
    $ceilingsShown = @("1", "3", "5" | Where-Object { $null -ne (Find-PageElement -Window $window -Name $_) }).Count -eq 3
    Open-SettingsPage -Window $window -Name "Storage"
    Set-PageNumber -Window $window -Name "Keep entries for this many days" -Number 7
    Set-PageNumber -Window $window -Name "Keep at most this many entries" -Number 500
    Invoke-PageButton -Window $window -Name "Save the history"
    $historySaved = Wait-PageText -Window $window -Pattern '^Saved\.$'
    Clear-PageBox -Window $window -Name "Make a copy of the database once a day, when the engine starts"
    Add-Check $checks "the mode is chosen on the Resources page, which shows what each mode allows, and the history and the snapshots are set on the Storage page" (
        $ceilingsShown -and [bool]$historySaved) ""
    Close-Settings -Window $window
    $modeShown = Wait-StatusBarText -Window $window -Pattern '^Performance mode$'
    Add-Check $checks "the status bar shows the mode that was chosen" ([bool]$modeShown)

    # Two downloads, added in the dialog: the folder it offers is the one of the settings.
    $setAdded = @()
    foreach ($name in @("first-of-two.bin", "second-of-two.bin")) {
        Invoke-PageButton -Window $window -Name "Add"
        $null = Wait-PageElement -Window $window -Name "Address" -Kind "Edit"
        $offered = Get-PageFieldText -Window $window -Name "Folder"
        Set-PageFieldText -Window $window -Name "Address" -Text "$setFrom/files/$name"
        Invoke-PageButton -Window $window -Name "Add download"
        $null = Wait-Until -TimeoutMilliseconds 10000 -IntervalMilliseconds 100 -Condition {
            $null -eq (Find-PageElement -Window $window -Name "Address" -Kind "Edit")
        }
        $setAdded += $offered
    }
    $oneAtATime = Wait-StatusBarText -Window $window -Pattern '^1 at work, 1 waiting$' -TimeoutMilliseconds 10000
    Add-Check $checks "with a ceiling of one, two downloads that are added are one at work and one waiting, in the folder the settings name" (
        [bool]$oneAtATime -and @($setAdded | Where-Object { $_ -ne $setDownloads }).Count -eq 0) "$oneAtATime; the folder the dialog offered: $($setAdded -join ', ')"
    $bothDone = Wait-StatusBarText -Window $window -Pattern '^0 at work, 0 waiting$' -TimeoutMilliseconds 60000
    $hashes = @("first-of-two.bin", "second-of-two.bin" | ForEach-Object {
            $file = Join-Path $setDownloads $_
            if (Test-Path -LiteralPath $file) { Get-Sha256 -Path $file } else { "no file" }
        })
    Add-Check $checks "both files are fetched into that folder, and are the files the server serves" (
        [bool]$bothDone -and @($hashes | Where-Object { $_ -ne "$($setServer.Info.sha256)" }).Count -eq 0) "$($hashes -join ', ')"
    # Every passage that reached the server: a proxy may be asked once without a sign-in and
    # answer that it wants one, which is no passage to the source.
    $passages = @(Get-ProxyPassages -Proxy $setProxy | Where-Object { "$(Get-JsonField $_ 'outcome')" -eq "reached" })
    $signedIn = @($passages | Where-Object { "$(Get-JsonField $_ 'user')" -eq $proxyUser })
    $proxyAccount = Get-ProxyAccount -Proxy $setProxy
    Add-Check $checks "the downloads went through the proxy that was set, signed in to it as the user that was typed" (
        $passages.Count -ge 2 -and $signedIn.Count -eq $passages.Count -and [long]$proxyAccount.violations -eq 0) "$($passages.Count) passages through the proxy, $($signedIn.Count) of them signed in as that user"

    # Quit, start again, and look at every page.
    $null = Request-ProgramQuit
    $null = $program.WaitForExit((Get-Patient 10000))
    $program = Start-Program -Below $setBelow
    $window = Wait-MainWindow -ProcessId $program.Id
    if ($null -eq $window -or -not (Wait-EngineStatus -Window $window)) {
        throw "The program did not start again on its fourth record."
    }
    Open-Settings -Window $window
    Open-SettingsPage -Window $window -Name "Downloads"
    $folderKept = [bool](Wait-PageText -Window $window -Pattern ('goes into ' + [regex]::Escape($setDownloads) + '\.$'))
    Open-SettingsPage -Window $window -Name "Connections"
    $ceilingKept = [bool](Wait-PageText -Window $window -Pattern '^No more than 1, by your setting\.')
    # The page says the two in one line, which UI Automation may hand over as two texts.
    $proxyKept = (Test-PageOptionSelected -Window $window -Name "Use this proxy") -and
        [bool](Wait-PageText -Window $window -Pattern ('Downloads go through ' + [regex]::Escape($proxyAddress) + '\.')) -and
        [bool](Wait-PageText -Window $window -Pattern 'A sign-in is stored for this proxy\.')
    Open-SettingsPage -Window $window -Name "Resources"
    $modeKept = Test-PageOptionSelected -Window $window -Name "Performance"
    Open-SettingsPage -Window $window -Name "Storage"
    $historyKept = (Get-PageNumber -Window $window -Name "Keep entries for this many days") -eq 7 -and
        (Get-PageNumber -Window $window -Name "Keep at most this many entries") -eq 500
    $snapshotsKept = (Test-PageBoxTicked -Window $window -Name "Make a copy of the database once a day, when the engine starts") -eq $false
    $setTexts = @()
    foreach ($name in "General", "Downloads", "Connections", "Resources", "Storage", "Advanced") {
        Open-SettingsPage -Window $window -Name $name
        $setTexts += Get-PageTexts -Window $window
    }
    Close-Settings -Window $window
    Add-Check $checks "after a restart every page shows its setting as it was set: the folder, the ceiling, the proxy with its sign-in stored, the mode, the history and the snapshots" (
        $folderKept -and $ceilingKept -and $proxyKept -and $modeKept -and $historyKept -and $snapshotsKept) "folder $folderKept; ceiling $ceilingKept; proxy $proxyKept; mode $modeKept; history $historyKept; snapshots off $snapshotsKept"
    $passwordOnPages = @($setTexts | Where-Object { $_ -like "*$proxyPassword*" }).Count
    $quitSet = Request-ProgramQuit
    $null = $program.WaitForExit((Get-Patient 10000))
    # What the WebView's processes still hold is read once they have gone.
    $null = Wait-WebViewEnded
    $inSetWebView = Find-TextsInFolder -Folder (Join-Path $setFolders "cache\webview") -Texts @($proxyPassword)
    $inSetLog = Find-TextsInFolder -Folder (Join-Path $setFolders "logs") -Texts @($proxyPassword)
    $inSetData = Find-TextsInFolder -Folder $setData -Texts @($proxyPassword)
    Add-Check $checks "the password of the proxy is on none of the pages, in none of the WebView's files, in no log and not in the data folder as it was typed" (
        $passwordOnPages -eq 0 -and $quitSet -eq 0 -and $program.HasExited -and $inSetWebView.Files -gt 0 -and $inSetWebView.Found.Count -eq 0 -and $inSetWebView.Unread.Count -eq 0 -and
        $inSetLog.Found.Count -eq 0 -and $inSetData.Files -gt 0 -and $inSetData.Found.Count -eq 0) "pages: $passwordOnPages; quit: $quitSet; WebView: $($inSetWebView.Files) files looked through, $($inSetWebView.Unread.Count) not read; data: $($inSetData.Files) files; found: $($inSetWebView.Found.Count + $inSetLog.Found.Count + $inSetData.Found.Count)"
    $service = Start-EngineService -Path $programs.Harness -DataDir $setData
    $null = Send-ServiceHello -Service $service
    $setSettings = Get-ServiceResult -Service $service -Method "settings.get"
    $null = Stop-EngineService -Service $service
    $service = $null
    $setEngine = Get-JsonField $setSettings "engine"
    $setWay = Get-JsonField $setEngine "proxy"
    $setHistory = Get-JsonField $setEngine "history"
    Add-Check $checks "the engine's own service has the settings as they were set, and says that the sign-in of the proxy is stored" (
        (Get-JsonField $setEngine "download_folder") -eq $setDownloads -and [long](Get-JsonField $setEngine "max_active_downloads") -eq 1 -and
        (Get-JsonField $setEngine "mode") -eq "performance" -and (Get-JsonField $setEngine "snapshots") -eq $false -and
        [long](Get-JsonField $setHistory "days") -eq 7 -and [long](Get-JsonField $setHistory "entries") -eq 500 -and
        (Get-JsonField $setWay "kind") -eq "named" -and (Get-JsonField $setWay "address") -eq $proxyAddress -and
        (Get-JsonField $setWay "credentials_stored") -eq $true) "proxy: $(Get-JsonField $setWay 'kind') $(Get-JsonField $setWay 'address')"
    $null = Stop-FaultProxy -Proxy $setProxy
    $setProxy = $null
    $null = Stop-FaultServer -Server $setServer
    $setServer = $null

    # --- A fifth run of the program: the queues, the limit, the schedules and the categories ---
    # Phase 6, subphase 6F (docs/phase-6-plan.md, sections 4.8 and 5). On a record of its own
    # the engine's service puts a second queue, Night, with a ceiling of one, gives the default
    # queue a ceiling of one too, and puts five downloads on record, paused: two in the default
    # queue and three in Night. Through the window a limit is set first, then everything is
    # resumed: the queues run them in their order, one from each queue at a time, and the limit
    # is measured by the server's count. Night is stopped in the middle of a download and
    # started again; a download is moved to the top of Night and another to the default queue;
    # the limit is turned off from the status bar, and every file is finished with its digest.
    # A schedule that starts in a minute is seen to start Night, and its stop a minute later is
    # seen to stop it. A category is given a folder, and a file whose name is of that category
    # lands in it. After a restart every queue, schedule and category is as it was, and the
    # engine's own service says the same.
    $sixFolders = Join-Path $folders $sixBelow
    $sixData = Join-Path $sixFolders "data"
    $sixDownloads = Join-Path $sixFolders "downloads"
    $sixFilms = Join-Path $sixFolders "films"
    $null = New-Item -ItemType Directory -Force -Path $sixDownloads
    $null = New-Item -ItemType Directory -Force -Path $sixFilms
    $sixServer = Start-FaultServer -Path $programs.Server -Arguments @("--size", "$sixSize")
    $sixFrom = "http://$($sixServer.Info.address)"

    $service = Start-EngineService -Path $programs.Harness -DataDir $sixData
    $null = Send-ServiceHello -Service $service
    $null = Get-ServiceResult -Service $service -Method "settings.set" -Params @{ engine = @{ proxy = @{ kind = "none" }; download_folder = $sixDownloads } }
    $night = Get-ServiceResult -Service $service -Method "queues.create" -Params @{ name = "Night"; max_active = 1 }
    $nightId = [long]$night.id
    $null = Get-ServiceResult -Service $service -Method "queues.update" -Params @{ id = 1; max_active = 1 }
    # Paused, so that the service fetches nothing of them: the program resumes them, once the
    # limit is set, and the queues run them.
    foreach ($name in @("day-1.bin", "day-2.bin")) {
        $null = Get-ServiceResult -Service $service -Method "downloads.add" -Params @{ url = "$sixFrom/files/$name"; options = @{ folder = $sixDownloads; start_paused = $true } }
    }
    foreach ($name in @("night-1.bin", "night-2.bin", "night-3.bin")) {
        $null = Get-ServiceResult -Service $service -Method "downloads.add" -Params @{ url = "$sixFrom/files/$name"; options = @{ folder = $sixDownloads; queue = $nightId; start_paused = $true } }
    }
    $sixCounted = Get-ServiceResult -Service $service -Method "downloads.counts"
    $null = Stop-EngineService -Service $service
    $service = $null
    $servedBefore = Get-ServedBytes -Server $sixServer
    Add-Check $checks "a second queue with a ceiling of one, the default queue at a ceiling of one, and five downloads in the two, paused, are on record before the fifth run" (
        $nightId -gt 1 -and [long]$sixCounted.all -eq 5 -and [long]$sixCounted.paused -eq 5 -and $servedBefore -eq 0) "queue $nightId; $($sixCounted.all) on record, $($sixCounted.paused) paused; the server served $servedBefore bytes to the service"

    Assert-ProgramNotRunning
    $sixStarted = $true
    $watch.Restart()
    $program = Start-Program -Below $sixBelow
    $window = Wait-MainWindow -ProcessId $program.Id
    if ($null -eq $window -or -not (Wait-EngineStatus -Window $window)) {
        throw "The program did not start, or did not connect to its engine, on its fifth run."
    }
    $null = Wait-StatusBarText -Window $window -Pattern '^0 at work, 0 waiting$' -TimeoutMilliseconds 15000

    # --- The limit, set on the Connections page before anything runs ---------------------------
    Open-Settings -Window $window
    Open-SettingsPage -Window $window -Name "Connections"
    Set-PageNumber -Window $window -Name "At most" -Number $sixLimitKib
    Invoke-PageButton -Window $window -Name "Save the speed limit"
    $limitSaid = Wait-PageText -Window $window -Pattern ("^At most " + [regex]::Escape($sixLimitText) + " for all downloads together, by your setting\.$")
    Close-Settings -Window $window
    $limitInBar = Wait-StatusBarText -Window $window -Pattern ("^Limit " + [regex]::Escape($sixLimitText) + "$")
    Add-Check $checks "a limit for everything is typed and saved on the Connections page, and the status bar shows it in force" (
        [bool]$limitSaid -and [bool]$limitInBar) "$limitInBar"

    # --- Everything is resumed: one place for each queue ---------------------------------------
    # The floor of D103 with a ceiling of one each: one download of each queue is at work, the
    # first of each in the queue's order, and the other three wait.
    $null = Wait-ListRows -Window $window -Holds { param($rows) $rows.Count -eq 5 }
    Invoke-PageButton -Window $window -Name "Select all 5"
    Invoke-PageCommand -Window $window -Name "Resume"
    Invoke-PageButton -Window $window -Name "Resume 5 downloads"
    $oneEach = Wait-StatusBarText -Window $window -Pattern '^2 at work, 3 waiting$' -TimeoutMilliseconds 15000
    $nightGroup = Wait-Until -TimeoutMilliseconds 10000 -IntervalMilliseconds 100 -Condition {
        Find-PageButtonLike -Window $window -Pattern '^Night \d+$'
    }
    $nightGroupName = if ($null -ne $nightGroup) { $nightGroup.Current.Name } else { "no group of the queue Night" }
    Add-Check $checks "with two queues at a ceiling of one each, two downloads are at work, one from each queue, and the groups beside the list show the queue with its count" (
        [bool]$oneEach -and $nightGroupName -eq "Night 3") "$oneEach; $nightGroupName"

    # --- The limit, measured by the engine's intake --------------------------------------------
    # Once the limit has had a moment to hold: what the two downloads at work took together,
    # against the limit, by the bytes the row of each download gained over the measuring time
    # as the engine counts them (`downloads.list` at the engine's own door, as the page is
    # told them), since Phase 10, subphase 10B (docs/phase-10-plan.md, section 4.8; row 38).
    # The server counts what it wrote into its sockets, which runs ahead of what the engine's
    # limiter let through by whatever the kernel's buffers hold: a connection opened during the
    # measuring time brings a fresh buffer's worth (docs/roadmap.md, section 2.1, the sixty-third
    # run, 128.7 per cent on a runner while the engine's intake was at the limit). The server's
    # count and its counts of connections are said beside the reading, as information.
    Start-Sleep -Seconds 3
    $door = Connect-RunEngine -Folder $sixFolders
    $null = Send-ServiceHello -Service $door -Role cli
    $rowsAtStart = @((Get-ServiceResult -Service $door -Method "downloads.list" -Params @{ length = 50 }).rows)
    $servedAtStart = Get-ServedBytes -Server $sixServer
    $connectionsAtStart = Send-ServerLine -Server $sixServer -Line "served"
    $measuring = [Diagnostics.Stopwatch]::StartNew()
    Start-Sleep -Seconds $sixMeasureSeconds
    $rowsAtEnd = @((Get-ServiceResult -Service $door -Method "downloads.list" -Params @{ length = 50 }).rows)
    $measuredSeconds = $measuring.Elapsed.TotalSeconds
    $servedAtEnd = Get-ServedBytes -Server $sixServer
    $connectionsAtEnd = Send-ServerLine -Server $sixServer -Line "served"
    Disconnect-RunEngine -Service $door
    $heldAtStart = @{}
    foreach ($row in $rowsAtStart) { $heldAtStart[[long]$row.id] = [long]$row.downloaded_size }
    $gained = 0L
    $gainedByRow = foreach ($row in $rowsAtEnd) {
        $before = if ($heldAtStart.ContainsKey([long]$row.id)) { $heldAtStart[[long]$row.id] } else { 0L }
        $more = [long]$row.downloaded_size - $before
        $gained += $more
        "$(Get-JsonField $row 'file_name'): {0:n0}" -f $more
    }
    $intakeRate = $gained / $measuredSeconds
    $servedRate = ($servedAtEnd - $servedAtStart) / $measuredSeconds
    $limitBytes = $sixLimitKib * 1024
    $connectionsSaid = foreach ($line in @($connectionsAtStart, $connectionsAtEnd)) {
        if ($line -match '"connections":(\d+),"peak_connections":(\d+),"open_connections":(\d+)') { "$($Matches[1]) made, $($Matches[3]) open" } else { "unknown" }
    }
    Add-Check $checks "the engine's intake over the measuring time shows the limit in force: the rows of the downloads together gained between 70 and 115 per cent of it" (
        $rowsAtEnd.Count -eq 5 -and $intakeRate -ge 0.70 * $limitBytes -and $intakeRate -le 1.15 * $limitBytes) ("{0:n0} bytes a second over {1:n1} s, against a limit of {2:n0} ({3}); the server wrote {4:n0} bytes a second meanwhile; connections at the start: {5}; at the end: {6}" -f $intakeRate, $measuredSeconds, $limitBytes, ($gainedByRow -join ", "), $servedRate, $connectionsSaid[0], $connectionsSaid[1])

    # --- The monitor's panel, open while the two are at work -----------------------------------
    # The fold "Monitor" of the Resources page (Phase 10, subphase 10A; docs/phase-10-plan.md,
    # section 7, "End to end"): opened, it follows the engine's samples, and its row of the
    # downloads says what the status bar says; closed again before the settings are left.
    # The status bar is read before the settings open: a dialog of the page hides it from a
    # screen reader while it is up.
    $barNow = Wait-StatusBarText -Window $window -Pattern '^\d+ at work, \d+ waiting$' -TimeoutMilliseconds 5000
    $barCounts = if ($barNow -match '^(\d+) at work, (\d+) waiting$') { "$($Matches[1]), $($Matches[2])" } else { "unknown" }
    Open-Settings -Window $window
    Open-SettingsPage -Window $window -Name "Resources"
    $monitorFold = Wait-PageElement -Window $window -Name "Monitor" -TimeoutMilliseconds 10000
    $foldKind = if ($null -ne $monitorFold) { (Get-PageIdentity -Element $monitorFold).Kind } else { "none" }
    Invoke-PageDisclosure -Window $window -Name "Monitor"
    $monitorTable = Wait-PageElement -Window $window -Name "The engine at this moment" -TimeoutMilliseconds 15000
    $monitorRow = Wait-Until -TimeoutMilliseconds 15000 -IntervalMilliseconds 250 -Condition {
        $said = Get-PageTextAfter -Window $window -Label "Downloads at work, waiting"
        if ($said -eq $barCounts) { $said }
    }
    if ($null -eq $monitorRow) {
        $monitorRow = Get-PageTextAfter -Window $window -Label "Downloads at work, waiting"
    }
    $processorRow = Get-PageTextAfter -Window $window -Label "Processor, of one"
    Add-Check $checks "the fold Monitor of the Resources page, opened while two downloads are at work, shows the engine's sample within a few seconds, and its row of the downloads says what the status bar says" (
        $null -ne $monitorTable -and $null -ne $monitorRow -and $monitorRow -eq $barCounts -and "$processorRow" -match '^\d+\.\d %$') "fold: $foldKind; downloads: '$monitorRow' against the bar's '$barNow'; processor: '$processorRow'"
    Invoke-PageDisclosure -Window $window -Name "Monitor"
    Close-Settings -Window $window

    # --- Night is stopped in the middle of a download, and its list is put in another order ----
    Invoke-PageButtonLike -Window $window -Pattern '^Night \d+$'
    $nightList = Wait-PageElement -Window $window -Name "Downloads of the queue Night" -TimeoutMilliseconds 10000
    $nightRows = Wait-ListRows -Window $window -Holds {
        param($rows)
        $rows.Count -eq 3 -and $rows[0].Text -match '^night-1\.bin' -and $rows[1].Text -match '^night-2\.bin' -and $rows[2].Text -match '^night-3\.bin'
    }
    $headsAside = -not (Get-ListHeadSort -Window $window -Column "name") -and -not (Get-ListHeadSort -Window $window -Column "added")
    Add-Check $checks "the group of a queue shows the queue's downloads in the queue's order, the first of the queue first, and the heads of the columns sort nothing meanwhile" (
        $null -ne $nightList -and $nightRows.Count -eq 3 -and $headsAside) "rows: $(($nightRows | ForEach-Object { $_.Text }) -join ' | ')"

    Open-Settings -Window $window
    Open-SettingsPage -Window $window -Name "Queues"
    $nightWords = Wait-GroupText -Window $window -Group "Night" -Pattern '^Running\. 2 waiting, 1 at work, 3 in all\.'
    Invoke-GroupButton -Window $window -Group "Night" -Name "Stop"
    $nightIdle = Wait-GroupText -Window $window -Group "Night" -Pattern '^Idle\. 3 waiting, 0 at work, 3 in all\.'
    Close-Settings -Window $window
    $oneAtWork = Wait-StatusBarText -Window $window -Pattern '^1 at work, 4 waiting$' -TimeoutMilliseconds 10000
    $nightHeld = Wait-ListRows -Window $window -Holds {
        param($rows)
        $rows.Count -eq 3 -and @($rows | Where-Object { $_.Text -match 'Waiting$' }).Count -eq 3
    }
    Add-Check $checks "the Queues page shows each queue with its words and counts, and a queue that is stopped there takes its download at work out of its place: it waits, with the others, until the queue is started" (
        [bool]$nightWords -and [bool]$nightIdle -and [bool]$oneAtWork -and $nightHeld.Count -eq 3) "$nightWords; then $nightIdle; $oneAtWork"

    # The last of Night to the top, by the command behind the last button of the toolbar.
    Select-ListRow -Window $window -Position 2
    Open-PageMenu -Window $window -Button "More" -Menu "More commands"
    Invoke-PageMenuItem -Window $window -Name "Move to the top"
    $movedUp = Wait-ListRows -Window $window -Holds {
        param($rows)
        $rows.Count -eq 3 -and $rows[0].Text -match '^night-3\.bin' -and $rows[1].Text -match '^night-1\.bin' -and $rows[2].Text -match '^night-2\.bin'
    }
    Add-Check $checks "a download of the queue is moved to the top of the queue, and the list shows the queue's new order" (
        $movedUp.Count -eq 3) "rows: $(($movedUp | ForEach-Object { $_.Text }) -join ' | ')"
    # And the one now last to the default queue, which asks which queue in a question of its own.
    Select-ListRow -Window $window -Position 2
    Open-PageMenu -Window $window -Button "More" -Menu "More commands"
    # The line ends in an ellipsis, one character, written as its number: Windows PowerShell
    # reads this file in the code page of the system, and a character beyond ASCII would not
    # be the one the page shows (`cargo xtask check-architecture` holds the scripts to ASCII).
    Invoke-PageMenuItem -Window $window -Name "Move to queue$([char]0x2026)"
    $null = Wait-PageElement -Window $window -Name "Move night-2.bin to which queue?" -TimeoutMilliseconds 5000
    Select-PageOption -Window $window -Name "Downloads"
    Invoke-PageButton -Window $window -Name "Move 1 download"
    $movedOut = Wait-ListRows -Window $window -Holds {
        param($rows)
        $rows.Count -eq 2 -and $rows[0].Text -match '^night-3\.bin' -and $rows[1].Text -match '^night-1\.bin'
    }
    $dayGroup = Wait-Until -TimeoutMilliseconds 10000 -IntervalMilliseconds 100 -Condition {
        Find-PageButtonLike -Window $window -Pattern '^Downloads 3$'
    }
    Add-Check $checks "a download is moved to another queue, at its end: it leaves the list of the queue it was in, and the groups count it in the other" (
        $movedOut.Count -eq 2 -and $null -ne $dayGroup) "rows: $(($movedOut | ForEach-Object { $_.Text }) -join ' | ')"

    # --- Night is started again, the limit is turned off from the status bar, and every file is finished
    Open-Settings -Window $window
    Open-SettingsPage -Window $window -Name "Queues"
    Invoke-GroupButton -Window $window -Group "Night" -Name "Start"
    $nightRunning = Wait-GroupText -Window $window -Group "Night" -Pattern '^Running\. \d+ waiting, \d+ at work, 2 in all\.'
    Close-Settings -Window $window
    Invoke-PageButton -Window $window -Name "Turn the speed limit off"
    $limitOff = Wait-StatusBarText -Window $window -Pattern '^Limit off$'
    $turnOnAgain = Wait-PageElement -Window $window -Name "Turn the speed limit on again ($sixLimitText)" -Kind "Button" -TimeoutMilliseconds 5000
    $allDone = Wait-StatusBarText -Window $window -Pattern '^0 at work, 0 waiting$' -TimeoutMilliseconds 90000
    $sixHashes = @("day-1.bin", "day-2.bin", "night-1.bin", "night-2.bin", "night-3.bin" | ForEach-Object {
            $file = Join-Path $sixDownloads $_
            if (Test-Path -LiteralPath $file) { Get-Sha256 -Path $file } else { "no file" }
        })
    Add-Check $checks "the queue is started again, the limit is turned off from the status bar, which then offers to turn it on again at the same rate, and every file is finished with the digest the server states, the one that was stopped in the middle among them" (
        [bool]$nightRunning -and [bool]$limitOff -and $null -ne $turnOnAgain -and [bool]$allDone -and @($sixHashes | Where-Object { $_ -ne "$($sixServer.Info.sha256)" }).Count -eq 0) "$($sixHashes -join ', ')"

    # --- A schedule that starts in a minute, and stops a minute after that -----------------------
    # The clock of this machine, as the schedule's form takes a time of day: the start is the
    # next minute but one, so that it is at least a minute away, and the stop the minute after.
    $scheduleStart = (Get-Date).AddMinutes(2)
    $scheduleStart = $scheduleStart.AddSeconds(-$scheduleStart.Second)
    $scheduleStop = $scheduleStart.AddMinutes(1)
    Open-Settings -Window $window
    Open-SettingsPage -Window $window -Name "Queues"
    # Night is idle for the schedule to start.
    Invoke-GroupButton -Window $window -Group "Night" -Name "Stop"
    $null = Wait-GroupText -Window $window -Group "Night" -Pattern '^Idle\.'
    Open-SettingsPage -Window $window -Name "Schedules"
    $adding = "Add a schedule"
    Set-GroupFieldText -Window $window -Group $adding -Name "Name" -Text $sixSchedule
    Set-GroupFieldText -Window $window -Group $adding -Name "Start" -Text $scheduleStart.ToString("HH:mm")
    Set-GroupFieldText -Window $window -Group $adding -Name "Stop" -Text $scheduleStop.ToString("HH:mm")
    Set-GroupBoxTicked -Window $window -Group $adding -Name "Night"
    Invoke-GroupButton -Window $window -Group $adding -Name "Add: add a schedule"
    $scheduleShown = Wait-GroupText -Window $window -Group $sixSchedule -Pattern ('^Next start: \d{4}-\d{2}-\d{2} ' + $scheduleStart.ToString("HH:mm"))
    Close-Settings -Window $window
    Add-Check $checks "a schedule is added on the Schedules page, for the queue Night, and the page shows the next start as the engine computes it" (
        [bool]$scheduleShown) "$scheduleShown"
    # Seen to fire: Night runs from the start, and is idle again from the stop. Each is waited
    # for until a minute after its moment: the engine looks in slices of at most a minute.
    $untilStart = [int]($scheduleStart - (Get-Date)).TotalMilliseconds + 75000
    $startFired = Wait-Until -TimeoutMilliseconds ([Math]::Max($untilStart, 1000)) -IntervalMilliseconds 1000 -Condition {
        Find-PageButtonLike -Window $window -Pattern '^Night \d+$'
    }
    $startFiredAt = Get-Date
    $untilStop = [int]($scheduleStop - (Get-Date)).TotalMilliseconds + 75000
    $stopFired = Wait-Until -TimeoutMilliseconds ([Math]::Max($untilStop, 1000)) -IntervalMilliseconds 1000 -Condition {
        Find-PageButtonLike -Window $window -Pattern '^Night idle \d+$'
    }
    $stopFiredAt = Get-Date
    Add-Check $checks "the schedule fires while the program runs: its start starts the queue, which the groups beside the list show as running, and its stop a minute later stops it" (
        $null -ne $startFired -and $null -ne $stopFired -and $startFiredAt -ge $scheduleStart.AddSeconds(-5) -and $stopFiredAt -ge $scheduleStop.AddSeconds(-5)) "start $($scheduleStart.ToString('HH:mm')), seen running at $($startFiredAt.ToString('HH:mm:ss')); stop $($scheduleStop.ToString('HH:mm')), seen idle at $($stopFiredAt.ToString('HH:mm:ss'))"

    # --- A category with a folder, and a file that lands in it --------------------------------
    Open-Settings -Window $window
    Open-SettingsPage -Window $window -Name "Categories"
    Set-GroupFieldText -Window $window -Group "Video" -Name "Folder" -Text $sixFilms
    Invoke-GroupButton -Window $window -Group "Video" -Name "Save the category Video"
    $videoSaved = Wait-GroupText -Window $window -Group "Video" -Pattern '^Saved\.$'
    Close-Settings -Window $window
    Invoke-PageButton -Window $window -Name "Add"
    $null = Wait-PageElement -Window $window -Name "Address" -Kind "Edit"
    Set-PageFieldText -Window $window -Name "Address" -Text "$sixFrom/files/holiday.mp4"
    # The server is asked about the file when the address field is left, as in the third run,
    # and not while the address is put into it: the category and its folder are proposed from
    # what the server's answer says (D108, point 5; D111). The keys go to the field of the
    # folder, which is not touched by that.
    Set-PageFieldFocus -Window $window -Name "Folder"
    $proposedVideo = Wait-PageText -Window $window -Pattern '^Proposed by the name or the kind of the file: Video\.$'
    $folderOffered = Wait-Until -TimeoutMilliseconds 5000 -IntervalMilliseconds 100 -Condition {
        if ((Get-PageFieldText -Window $window -Name "Folder") -eq $sixFilms) { $sixFilms }
    }
    Invoke-PageButton -Window $window -Name "Add download"
    $null = Wait-Until -TimeoutMilliseconds 10000 -IntervalMilliseconds 100 -Condition {
        $null -eq (Find-PageElement -Window $window -Name "Address" -Kind "Edit")
    }
    # The list still shows the queue Night, and the film goes into the default queue: the
    # group of every download is chosen, in which the newest stands first. The row is waited
    # for to say that the file is complete; the status bar alone is not, since it can still
    # say "0 at work" from before the download was taken up, and say it again once the
    # download is done, both within a moment.
    Invoke-PageButtonLike -Window $window -Pattern '^All \d+$'
    $filmRow = Wait-ListRow -Window $window -Position 0 -Pattern '^holiday\.mp4 16\.0 MiB 100 % Completed$' -TimeoutMilliseconds 60000
    $filmDone = Wait-StatusBarText -Window $window -Pattern '^0 at work, 0 waiting$' -TimeoutMilliseconds 10000
    $filmFile = Join-Path $sixFilms "holiday.mp4"
    $filmHash = if (Test-Path -LiteralPath $filmFile) { Get-Sha256 -Path $filmFile } else { "no file" }
    $filmElsewhere = Test-Path -LiteralPath (Join-Path $sixDownloads "holiday.mp4")
    Add-Check $checks "a category is given a folder on the Categories page, the dialog proposes the category and its folder for a file whose name is of it, and the file lands in that folder" (
        [bool]$videoSaved -and [bool]$proposedVideo -and $null -ne $folderOffered -and [bool]$filmRow -and [bool]$filmDone -and
        $filmHash -eq "$($sixServer.Info.sha256)" -and -not $filmElsewhere) "proposed: $proposedVideo; folder offered: $folderOffered; row: $filmRow; $filmHash; in the folder for downloads instead: $filmElsewhere"

    # --- Quit, start again, and look at every queue, schedule and category ---------------------
    $null = Request-ProgramQuit
    $null = $program.WaitForExit((Get-Patient 10000))
    $program = Start-Program -Below $sixBelow
    $window = Wait-MainWindow -ProcessId $program.Id
    if ($null -eq $window -or -not (Wait-EngineStatus -Window $window)) {
        throw "The program did not start again on its fifth record."
    }
    $limitRemembered = $null -ne (Wait-PageElement -Window $window -Name "Turn the speed limit on again ($sixLimitText)" -Kind "Button" -TimeoutMilliseconds 10000)
    Open-Settings -Window $window
    Open-SettingsPage -Window $window -Name "Queues"
    $nightKept = $null -ne (Wait-GroupElement -Window $window -Group "Night" -Name "Save the queue Night" -Kind "Button")
    $nightCeiling = (Get-GroupNumber -Window $window -Group "Night" -Name "Downloads at work at once, at most") -eq 1
    Open-SettingsPage -Window $window -Name "Schedules"
    $soonKept = $null -ne (Wait-GroupElement -Window $window -Group $sixSchedule -Name "Save the schedule $sixSchedule" -Kind "Button")
    $soonStart = (Get-GroupFieldText -Window $window -Group $sixSchedule -Name "Start") -eq $scheduleStart.ToString("HH:mm")
    $soonStop = (Get-GroupFieldText -Window $window -Group $sixSchedule -Name "Stop") -eq $scheduleStop.ToString("HH:mm")
    Open-SettingsPage -Window $window -Name "Categories"
    $videoKept = (Get-GroupFieldText -Window $window -Group "Video" -Name "Folder") -eq $sixFilms
    Close-Settings -Window $window
    Add-Check $checks "after a restart every queue, schedule and category is as it was: Night with its ceiling, the schedule with its start and stop, Video with its folder, and the limit that was turned off is remembered" (
        $nightKept -and $nightCeiling -and $soonKept -and $soonStart -and $soonStop -and $videoKept -and $limitRemembered) "queue $nightKept, ceiling of one $nightCeiling; schedule $soonKept, start $soonStart, stop $soonStop; category $videoKept; limit remembered $limitRemembered"
    $quitSix = Request-ProgramQuit
    $null = $program.WaitForExit((Get-Patient 10000))
    $service = Start-EngineService -Path $programs.Harness -DataDir $sixData
    $null = Send-ServiceHello -Service $service
    $sixQueues = Get-ServiceResult -Service $service -Method "queues.list"
    $sixSchedules = Get-ServiceResult -Service $service -Method "schedules.list"
    $sixCategories = Get-ServiceResult -Service $service -Method "categories.list"
    $null = Stop-EngineService -Service $service
    $service = $null
    $nightOnRecord = @($sixQueues.queues | Where-Object { (Get-JsonField $_ "name") -eq "Night" -and [long](Get-JsonField $_ "max_active") -eq 1 }).Count
    $soonOnRecord = @($sixSchedules.schedules | Where-Object { (Get-JsonField $_ "name") -eq $sixSchedule -and (Get-JsonField $_ "start") -eq $scheduleStart.ToString("HH:mm") }).Count
    $videoOnRecord = @($sixCategories.categories | Where-Object { (Get-JsonField $_ "name") -eq "Video" -and (Get-JsonField $_ "folder") -eq $sixFilms }).Count
    Add-Check $checks "the engine's own service has the queue, the schedule and the category as they were set through the window" (
        $quitSix -eq 0 -and $nightOnRecord -eq 1 -and $soonOnRecord -eq 1 -and $videoOnRecord -eq 1) "queues: $(@($sixQueues.queues).Count); schedules: $(@($sixSchedules.schedules).Count); categories: $(@($sixCategories.categories).Count)"

    # --- What the files of the fifth run hold of what was typed into the pages -----------------
    # The schedule's name and the category's folder were typed into the pages of the settings.
    # The WebView's own files may hold neither (docs/phase-6-plan.md, section 8, check 3), as
    # they hold nothing typed into the dialogs of the third run; the data folder holds both,
    # the record, which shows that the search finds what is there.
    # The WebView's processes are given time to end first, as the third run gives them, so that
    # every file of theirs can be read.
    $sixWebViewEnded = Wait-WebViewEnded -TimeoutMilliseconds (Get-Patient 30000)
    $sixTyped = @($sixSchedule, $sixFilms)
    $inSixWebView = Find-TextsInFolder -Folder (Join-Path $sixFolders "cache\webview") -Texts $sixTyped
    $inSixData = Find-TextsInFolder -Folder $sixData -Texts $sixTyped
    $typedOnRecord = @($sixTyped | Where-Object { $text = $_; @($inSixData.Found | Where-Object { $_.StartsWith("'$text' in ") }).Count -gt 0 }).Count
    Add-Check $checks "the WebView's own files hold nothing that was typed into the pages of the schedules and the categories, and the data folder holds both as the record" (
        $inSixWebView.Files -gt 0 -and $inSixWebView.Unread.Count -eq 0 -and $inSixWebView.Found.Count -eq 0 -and $typedOnRecord -eq 2) "$($inSixWebView.Files) files, $($inSixWebView.Bytes) bytes looked through; found: $($inSixWebView.Found.Count) $($inSixWebView.Found -join '; '); not read: $($inSixWebView.Unread.Count); WebView ended: $sixWebViewEnded; on record: $typedOnRecord of 2"
    $null = Stop-FaultServer -Server $sixServer
    $sixServer = $null
} catch {
    Add-Check $checks "the test ran to its end" $false "$_"
    # Where the test stopped, the window may show why.
    $shown = $null
    if ($null -ne $program -and -not $program.HasExited) {
        $shown = Get-MainWindow -ProcessId $program.Id
    }
    # A dialog of the system that was asked for and not answered is closed before anything is
    # read below the window: what it lists is nobody's to read.
    $leftOpen = Close-SystemDialogs -Window $shown
    if ($leftOpen -gt 0) {
        Write-Host "        a dialog of the system was open when the test stopped, and was closed"
    }
    Write-PageDiagnostics -Program $program -Window $shown
} finally {
    # Answer only a modal question in the instance this test started. Never apply a
    # decision to a normal user session or to another test's window.
    if ($null -ne $program -and -not $program.HasExited) {
        try {
            $null = Request-ProgramQuit
            $ownWindow = Get-MainWindow -ProcessId $program.Id
            if ($null -ne $ownWindow) {
                $question = Wait-PageElement -Window $ownWindow -Name 'Quit and resume next time' -Kind 'Button' -TimeoutMilliseconds 2500
                if ($null -ne $question) {
                    Invoke-PageButton -Window $ownWindow -Name 'Quit and resume next time'
                    $null = $program.WaitForExit(5000)
                }
            }
        } catch {
            Write-Warning 'The test window was not available for cleanup.'
        }
    }
    Stop-ProgramQuietly
    if ($null -ne $service) {
        Stop-EngineServiceByForce $service
    }
    if ($null -ne $server) {
        $null = Stop-FaultServer -Server $server
    }
    if ($null -ne $small) {
        $null = Stop-FaultServer -Server $small
    }
    if ($null -ne $addServer) {
        $null = Stop-FaultServer -Server $addServer
    }
    if ($null -ne $setServer) {
        $null = Stop-FaultServer -Server $setServer
    }
    if ($null -ne $setProxy) {
        $null = Stop-FaultProxy -Proxy $setProxy
    }
    if ($null -ne $sixServer) {
        $null = Stop-FaultServer -Server $sixServer
    }
}

# Everything above ran on the folder of this test. The application's folder of the user must be
# what it was before: not made if it was not there, and no file in it written.
Add-OwnFolderCheck $checks $ownBefore

$exitCode = Complete-CheckList $checks "end-to-end test"
if ($exitCode -ne 0) {
    Write-ProgramLog -Since $startedAt
    if ($longStarted) {
        Write-ProgramLog -Since $startedAt -Below $longBelow
    }
    if ($addStarted) {
        Write-ProgramLog -Since $startedAt -Below $addBelow
    }
    if ($setStarted) {
        Write-ProgramLog -Since $startedAt -Below $setBelow
    }
    if ($sixStarted) {
        Write-ProgramLog -Since $startedAt -Below $sixBelow
    }
    Write-Host "the folder of this run is kept: $(Hide-UserFolder $folders)"
} else {
    $null = Wait-WebViewEnded
    Remove-RunFolders
}
exit $exitCode
