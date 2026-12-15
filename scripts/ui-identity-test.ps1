# No application or clipboard needed. Reproduce a stale UIA tree under StrictMode.
. (Join-Path $PSScriptRoot 'common.ps1')
Set-StrictMode -Version Latest
$valid = [pscustomobject]@{ Current = [pscustomobject]@{
    Name = 'Add'; ControlType = [System.Windows.Automation.ControlType]::Button
} }
$expired = [pscustomobject]@{}
$expired | Add-Member ScriptProperty Current { throw [System.Windows.Automation.ElementNotAvailableException]::new() }
$bad = @(
    $null,
    [pscustomobject]@{ Current = $null },
    [pscustomobject]@{ Current = [pscustomobject]@{ Name = 'Add' } },
    [pscustomobject]@{ Current = [pscustomobject]@{ Name = 'Add'; ControlType = $null } },
    [pscustomobject]@{ Current = [pscustomobject]@{ Name = 'Add'; ControlType = [object]::new() } },
    $expired
)
foreach ($item in $bad) {
    if ($null -ne (Get-PageIdentity -Element $item)) { throw 'Invalid element was accepted.' }
}
function Get-PageElements {
    param($Window)
    return @($bad) + @($valid)
}
if ((Find-PageElement -Window 'fixture' -Name 'Add' -Kind 'Button') -ne $valid) {
    throw 'Stale control hid the real button.'
}
if ($null -ne (Find-PageElement -Window 'fixture' -Name 'Add' -Kind 'Edit')) {
    throw 'Control of the wrong type accepted.'
}
if ((Find-PageButtonLike -Window 'fixture' -Pattern '^Ad') -ne $valid) {
    throw 'Pattern lookup failed.'
}
Write-Host 'UI identity: stale, null, unexpected and valid controls passed.'
