# What a push of documents and ledgers can get wrong, read without a compiler (Phase 12,
# subphase 12A; docs/phase-12-plan.md, section 4.1; docs/roadmap.md, D172, point H). The job
# `documents` of .github/workflows/docs.yml runs this where ci.yml stays out (its `paths-ignore`),
# and the development machine runs it before such a commit. Five readings, each over the files
# git tracks:
#
# 1. The ledgers (docs/reports/data/phase-*/written.csv; docs/roadmap.md, D54): the header of
#    eight names, eight fields in every row, the numbers that are numbers, and the sum of what the
#    runs wrote, printed in GiB beside each file.
# 2. The tables of the documents: every row of a table ends with its bar, outside fenced code.
# 3. The line endings of the documents, the ledgers, the scripts and the workflows: UTF-8 without
#    a byte-order mark, LF alone, a final newline.
# 4. The PowerShell scripts hold no character beyond ASCII (xtask, `ascii_scripts`).
# 5. No tracked file names the folder of a user: the folder of the user who runs this check, in
#    the forms xtask's `user_folders` looks for, and any folder of an account written as Windows,
#    Linux or macOS write them, a placeholder in angle brackets excepted.
#
# Prints one line a reading, `ok` or `FAIL` with the file and the line, and ends with 1 if any
# reading failed. Nothing is compiled, nothing is written.
param(
    [string]$Root = (Split-Path -Parent $PSScriptRoot)
)

$ErrorActionPreference = "Stop"
Set-Location $Root
$script:Failures = 0

function Say-Ok {
    param([string]$What)
    Write-Host ("ok    " + $What)
}

function Say-Fail {
    param([string]$What)
    $script:Failures += 1
    Write-Host ("FAIL  " + $What)
}

function Get-TrackedFiles {
    $listed = & git ls-files -z
    if ($LASTEXITCODE -ne 0) { throw "git ls-files failed" }
    return ($listed -split "`0") | Where-Object { $_ -ne "" }
}

function Read-Bytes {
    param([string]$Path)
    return [System.IO.File]::ReadAllBytes($Path)
}

# A small reader of one line of CSV: fields apart at commas outside quotes, a quoted field with
# its quotes taken off and a doubled quote read as one. Returns $null for a line whose quotes do
# not close.
function Split-CsvLine {
    param([string]$Line)
    $fields = New-Object System.Collections.Generic.List[string]
    $field = New-Object System.Text.StringBuilder
    $quoted = $false
    $i = 0
    while ($i -lt $Line.Length) {
        $c = $Line[$i]
        if ($quoted) {
            if ($c -eq '"') {
                if (($i + 1) -lt $Line.Length -and $Line[$i + 1] -eq '"') {
                    $null = $field.Append('"')
                    $i += 1
                } else {
                    $quoted = $false
                }
            } else {
                $null = $field.Append($c)
            }
        } elseif ($c -eq '"') {
            $quoted = $true
        } elseif ($c -eq ',') {
            $fields.Add($field.ToString())
            $null = $field.Clear()
        } else {
            $null = $field.Append($c)
        }
        $i += 1
    }
    if ($quoted) { return $null }
    $fields.Add($field.ToString())
    return $fields.ToArray()
}

$tracked = Get-TrackedFiles
$binary = @(".png", ".ico", ".icns", ".rgba", ".jpg", ".gif", ".woff", ".woff2")

# 1. The ledgers.
$header = @("at", "step", "name", "exit_code", "seconds", "job_written_mib", "volume_written_mib", "processes")
$ledgers = $tracked | Where-Object { $_ -match '^docs/reports/data/phase-[^/]+/written\.csv$' }
foreach ($ledger in $ledgers) {
    # Read with either line ending: whether the file holds a carriage return is reading 3's.
    $lines = [System.IO.File]::ReadAllText($ledger) -split "\r?\n"
    if ($lines[-1] -eq "") { $lines = $lines[0..($lines.Length - 2)] }
    $problems = 0
    $first = Split-CsvLine $lines[0]
    if ($null -eq $first -or (($first -join ",") -ne ($header -join ","))) {
        Say-Fail ("{0}:1: the header is not the eight names of D54" -f $ledger)
        $problems += 1
    }
    $sumMib = 0.0
    $rows = 0
    for ($n = 1; $n -lt $lines.Length; $n++) {
        $fields = Split-CsvLine $lines[$n]
        $rows += 1
        if ($null -eq $fields) {
            Say-Fail ("{0}:{1}: a quote that does not close" -f $ledger, ($n + 1))
            $problems += 1
            continue
        }
        if ($fields.Length -ne 8) {
            Say-Fail ("{0}:{1}: {2} fields where there are to be 8" -f $ledger, ($n + 1), $fields.Length)
            $problems += 1
            continue
        }
        if ($fields[0] -notmatch '^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}$') {
            Say-Fail ("{0}:{1}: the moment is not written as yyyy-MM-ddTHH:mm:ss" -f $ledger, ($n + 1))
            $problems += 1
        }
        # The exit code, the seconds and what the job wrote are numbers in every row; what the
        # volume took and the count of processes may be empty where a run was cut short or a row
        # was estimated from what the run left (Phase 5A, step 13; Phase 6, subphase 6D).
        foreach ($k in 3, 4, 5, 6, 7) {
            $optional = ($k -ge 6) -and ($fields[$k] -eq "")
            if (-not $optional -and $fields[$k] -notmatch '^-?\d+(\.\d+)?$') {
                Say-Fail ("{0}:{1}: field {2} ({3}) is not a number: '{4}'" -f $ledger, ($n + 1), ($k + 1), $header[$k], $fields[$k])
                $problems += 1
            }
        }
        if ($fields[5] -match '^-?\d+(\.\d+)?$') { $sumMib += [double]$fields[5] }
    }
    if ($problems -eq 0) {
        Say-Ok ("{0}: {1} rows of eight fields; {2} GiB written by the runs" -f $ledger, $rows, [Math]::Round($sumMib / 1024, 3))
    }
}
if ($ledgers.Count -eq 0) { Say-Fail "no ledger found below docs/reports/data" }

# 2. The tables of the documents.
$documents = $tracked | Where-Object { $_ -match '\.md$' }
$tableProblems = 0
foreach ($document in $documents) {
    $lines = [System.IO.File]::ReadAllText($document) -split "`n"
    $fenced = $false
    for ($n = 0; $n -lt $lines.Length; $n++) {
        $line = $lines[$n]
        if ($line -match '^\s*(```|~~~)') { $fenced = -not $fenced; continue }
        if ($fenced) { continue }
        if ($line.StartsWith("|") -and -not $line.TrimEnd().EndsWith("|")) {
            Say-Fail ("{0}:{1}: a row of a table that does not end with its bar" -f $document, ($n + 1))
            $tableProblems += 1
        }
    }
}
if ($tableProblems -eq 0) { Say-Ok ("the tables of {0} documents end their rows with a bar" -f $documents.Count) }

# 3. The line endings.
# The documents, the ledgers, the scripts and the workflows. The other files below
# docs/reports/data are the outputs of scripts and of programs, copied as they were written, and
# keep the line endings and the last byte they were written with.
$textFiles = $tracked | Where-Object {
    $_ -match '\.md$' -or $_ -match '^docs/reports/data/phase-[^/]+/written\.csv$' -or $_ -match '^scripts/' -or $_ -match '^\.github/'
}
# What a push of documents can touch, with the scripts and the workflows: where the folder of
# any account is looked for (reading 5).
$ofTheDocumentsSet = $tracked | Where-Object {
    ($_ -match '^docs/' -or $_ -eq 'README.md' -or $_ -match '\.csv$' -or $_ -match '^scripts/' -or $_ -match '^\.github/') -and
    ($binary -notcontains [System.IO.Path]::GetExtension($_).ToLowerInvariant())
}
$endingProblems = 0
$utf8 = New-Object System.Text.UTF8Encoding($false, $true)
# The line endings as git keeps them: what a checkout gives a runner. The working copy of the
# development machine may hold what a program of Windows wrote since, which git normalises on
# the way in (.gitattributes: `text=auto eol=lf`) and which is nobody's finding.
$endings = @{}
$listed = & git ls-files --eol -z -- $textFiles
if ($LASTEXITCODE -ne 0) { throw "git ls-files --eol failed" }
foreach ($entry in ($listed -split "`0")) {
    if ($entry -match '^i/(\S+)\s+w/\S+\s+attr/\S*\s+(.+)$') { $endings[$Matches[2]] = $Matches[1] }
}
foreach ($file in $textFiles) {
    $bytes = Read-Bytes $file
    if ($bytes.Length -eq 0) { continue }
    if ($bytes.Length -ge 3 -and $bytes[0] -eq 0xEF -and $bytes[1] -eq 0xBB -and $bytes[2] -eq 0xBF) {
        Say-Fail ("{0}: begins with a byte-order mark" -f $file); $endingProblems += 1
    }
    $kept = $endings[$file]
    if ($kept -eq "crlf" -or $kept -eq "mixed") {
        Say-Fail ("{0}: holds a carriage return as git keeps it; the repository's files end their lines with LF" -f $file); $endingProblems += 1
    }
    if ($bytes[-1] -ne 10) {
        Say-Fail ("{0}: does not end with a newline" -f $file); $endingProblems += 1
    }
    try { $null = $utf8.GetString($bytes) } catch {
        Say-Fail ("{0}: is not UTF-8" -f $file); $endingProblems += 1
    }
}
if ($endingProblems -eq 0) { Say-Ok ("{0} documents, ledgers, scripts and workflows: UTF-8 without a mark, LF as git keeps them, a final newline" -f $textFiles.Count) }

# 4. The scripts are ASCII.
$scripts = $tracked | Where-Object { $_ -match '\.(ps1|psm1|psd1)$' }
$asciiProblems = 0
foreach ($file in $scripts) {
    $bytes = Read-Bytes $file
    for ($b = 0; $b -lt $bytes.Length; $b++) {
        if ($bytes[$b] -gt 127) {
            $lineNumber = 1 + (@($bytes[0..$b] | Where-Object { $_ -eq 10 })).Count
            Say-Fail ("{0}:{1}: a character beyond ASCII" -f $file, $lineNumber)
            $asciiProblems += 1
            break
        }
    }
}
if ($asciiProblems -eq 0) { Say-Ok ("{0} PowerShell scripts hold ASCII alone" -f $scripts.Count) }

# 5. No file names the folder of a user: the folder of the user who runs this check in every
#    tracked file of text, as xtask reads it; the folder of any account in the documents, the
#    ledgers, the scripts and the workflows.
$folders = @()
foreach ($variable in "USERPROFILE", "HOME") {
    $value = [Environment]::GetEnvironmentVariable($variable)
    if ([string]::IsNullOrEmpty($value)) { continue }
    $value = $value.TrimEnd('\', '/')
    $parts = @($value -split '[\\/]' | Where-Object { $_ -ne "" -and -not $_.EndsWith(":") })
    if ($parts.Count -ge 1 -and $value.Length -ge 4 -and $folders -notcontains $value) { $folders += $value }
}
$forms = New-Object System.Collections.Generic.List[string]
foreach ($folder in $folders) {
    $forms.Add($folder)
    if ($folder.Contains('\')) {
        $forms.Add($folder.Replace('\', '\\'))
        $forms.Add($folder.Replace('\', '\\\\'))
        $forms.Add($folder.Replace('\', '/'))
    }
}
$account = '(?<![A-Za-z0-9_.-])(?:[A-Za-z]:[\\/]{1,4}Users[\\/]{1,4}|/home/|/Users/)(?!<)[A-Za-z0-9_.-]+'
$folderProblems = 0
$looked = 0
foreach ($file in $tracked) {
    if ($binary -contains [System.IO.Path]::GetExtension($file).ToLowerInvariant()) { continue }
    # The folder of any account is looked for in what a push of documents can touch, and in the
    # scripts and the workflows; the sources keep their made-up accounts of the tests, which
    # xtask's own check reads with the one folder of the user who runs it.
    $ofTheDocuments = $ofTheDocumentsSet -contains $file
    $bytes = Read-Bytes $file
    try { $content = $utf8.GetString($bytes) } catch { continue }
    $looked += 1
    $lines = $content -split "`n"
    for ($n = 0; $n -lt $lines.Length; $n++) {
        $line = $lines[$n]
        $named = $false
        foreach ($form in $forms) {
            $comparison = if ($form.Contains('\') -or ($form.Length -ge 2 -and $form[1] -eq ':')) { "OrdinalIgnoreCase" } else { "Ordinal" }
            $at = $line.IndexOf($form, [StringComparison]$comparison)
            while ($at -ge 0) {
                $end = $at + $form.Length
                $goesOn = $end -lt $line.Length -and $line[$end] -match '[A-Za-z0-9_-]'
                $longer = $form.StartsWith('/') -and $at -gt 0 -and $line[$at - 1] -match '[A-Za-z0-9_.-]'
                if (-not $goesOn -and -not $longer) { $named = $true }
                $at = $line.IndexOf($form, $end, [StringComparison]$comparison)
            }
        }
        if ($named) {
            Say-Fail ("{0}:{1}: the folder of the user who runs this check is written out here; write <USERPROFILE> in its place" -f $file, ($n + 1))
            $folderProblems += 1
        } elseif ($ofTheDocuments -and ($line -match $account)) {
            Say-Fail ("{0}:{1}: the folder of an account is written out here ({2}); write <USERPROFILE> in its place" -f $file, ($n + 1), $Matches[0])
            $folderProblems += 1
        }
    }
}
if ($folderProblems -eq 0) { Say-Ok ("{0} files of text name no folder of a user" -f $looked) }

Write-Host ""
if ($script:Failures -gt 0) {
    Write-Host ("documents: FAILED ({0})" -f $script:Failures)
    exit 1
}
Write-Host "documents: passed"
exit 0
