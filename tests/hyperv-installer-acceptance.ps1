[CmdletBinding()]
param(
    [string]$VmName = 'MindTrail-Isolation',
    [string]$SnapshotName = 'CleanInstall',
    [Parameter(Mandatory=$true)][string]$Installer,
    [Parameter(Mandatory=$true)][string]$Manifest,
    [Parameter(Mandatory=$true)][string]$IsolationEvidence,
    [Parameter(Mandatory=$true)][string]$ReportDir,
    [Parameter(Mandatory=$true)][string]$EnvironmentId,
    [Parameter(Mandatory=$true)][string]$NewInstaller,
    [Parameter(Mandatory=$true)][string]$NewManifest,
    [string]$CodexExe = 'C:\Users\aefar\.codex\.sandbox-bin\codex.exe',
    [string]$GuestScript = (Join-Path $PSScriptRoot 'installer_guest_acceptance.ps1'),
    [string]$GuestRoot = 'C:\MindTrailAcceptance',
    [int]$TimeoutMinutes = 45
)

$ErrorActionPreference = 'Stop'
$Log = New-Object System.Collections.Generic.List[string]
function Write-Log([string]$Message) {
    $line = '[' + (Get-Date).ToString('o') + '] ' + $Message
    $Log.Add($line)
    Write-Output $line
}
function Assert-Admin {
    $identity = [Security.Principal.WindowsIdentity]::GetCurrent()
    $principal = New-Object Security.Principal.WindowsPrincipal($identity)
    if (-not $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) { throw 'hyperv_driver_requires_admin' }
}
function Get-CredentialBlank {
    $secure = ConvertTo-SecureString '' -AsPlainText -Force
    return New-Object System.Management.Automation.PSCredential('Administrator', $secure)
}
function Wait-VMReady {
    param($Credential, [int]$Seconds = 600)
    $deadline = (Get-Date).AddSeconds($Seconds)
    while ((Get-Date) -lt $deadline) {
        try {
            $name = Invoke-Command -VMName $VmName -Credential $Credential -ScriptBlock { $env:COMPUTERNAME } -ErrorAction Stop
            if ($name) { return $name }
        }
        catch { }
        Start-Sleep -Seconds 2
    }
    throw 'vm_powershell_direct_timeout'
}
function Copy-ToGuest([string]$Source, [string]$Destination) {
    $parent = Split-Path -Parent $Destination
    Invoke-Guest { param($dir) if (-not (Test-Path -LiteralPath $dir)) { New-Item -ItemType Directory -Path $dir -Force | Out-Null } } @($parent) | Out-Null
    $session = New-PSSession -VMName $VmName -Credential $credential -ErrorAction Stop
    try { Copy-Item -LiteralPath $Source -Destination $Destination -ToSession $session -Force -ErrorAction Stop } finally { Remove-PSSession $session }
}
function Copy-FromGuest([string]$Source, [string]$Destination) {
    $session = New-PSSession -VMName $VmName -Credential $credential -ErrorAction Stop
    try { Copy-Item -LiteralPath $Source -Destination $Destination -FromSession $session -Force -ErrorAction Stop } finally { Remove-PSSession $session }
}
function Invoke-Guest([scriptblock]$Script, [object[]]$Arguments = @()) {
    Invoke-Command -VMName $VmName -Credential $credential -ScriptBlock $Script -ArgumentList $Arguments -ErrorAction Stop
}

Assert-Admin
if (-not (Test-Path -LiteralPath $Installer)) { throw 'installer_missing' }
if (-not (Test-Path -LiteralPath $Manifest)) { throw 'manifest_missing' }
if (-not (Test-Path -LiteralPath $IsolationEvidence)) { throw 'isolation_evidence_missing' }
if (-not (Test-Path -LiteralPath $NewInstaller)) { throw 'new_installer_missing' }
if (-not (Test-Path -LiteralPath $NewManifest)) { throw 'new_manifest_missing' }
if (-not (Test-Path -LiteralPath $CodexExe)) { throw 'codex_missing' }
if (-not (Test-Path -LiteralPath $GuestScript)) { throw 'guest_script_missing' }
if (Test-Path -LiteralPath $ReportDir) { throw 'report_dir_exists' }
$vm = Get-VM -Name $VmName -ErrorAction Stop
$checkpoint = Get-VMCheckpoint -VMName $VmName -Name $SnapshotName -ErrorAction Stop
if ($checkpoint.VMName -ne $VmName) { throw 'checkpoint_mismatch' }
$isolation = Get-Content -LiteralPath $IsolationEvidence -Raw | ConvertFrom-Json
if ([string]$isolation.environment_id -ne $EnvironmentId) { throw 'isolation_environment_mismatch' }
if (-not $isolation.restore_tested -or -not $isolation.network_blocked -or -not $isolation.preinstalled_webview2 -or -not $isolation.windows_11_x64) { throw 'isolation_not_proven' }

New-Item -ItemType Directory -Path $ReportDir | Out-Null
$credential = Get-CredentialBlank
Write-Log ('restore checkpoint ' + $SnapshotName)
if ($vm.State -ne 'Off') { Stop-VM -Name $VmName -Force -ErrorAction Stop }
Restore-VMCheckpoint -VMName $VmName -Name $SnapshotName -Confirm:$false -ErrorAction Stop
Start-VM -Name $VmName -ErrorAction Stop
$guestName = Wait-VMReady $credential 600
Write-Log ('guest ready ' + $guestName)

Invoke-Guest { param($root) if (Test-Path -LiteralPath $root) { Remove-Item -LiteralPath $root -Recurse -Force } New-Item -ItemType Directory -Path $root -Force | Out-Null } @($GuestRoot) | Out-Null

$oldTarget = Join-Path $GuestRoot 'installer-0.1.0\MindTrail-setup.exe'
$newTarget = Join-Path $GuestRoot 'installer-0.1.1\MindTrail-setup.exe'
$manifestTarget = Join-Path $GuestRoot 'manifest-0.1.0.json'
$newManifestTarget = Join-Path $GuestRoot 'manifest-0.1.1.json'
$isolationTarget = Join-Path $GuestRoot 'isolation-evidence.json'
$codexTarget = Join-Path $GuestRoot 'codex.exe'
$scriptTarget = Join-Path $GuestRoot 'installer_guest_acceptance.ps1'
$resultTarget = Join-Path $GuestRoot 'result.json'
Copy-ToGuest $Installer $oldTarget
Copy-ToGuest $NewInstaller $newTarget
Copy-ToGuest $Manifest $manifestTarget
Copy-ToGuest $NewManifest $newManifestTarget
Copy-ToGuest $IsolationEvidence $isolationTarget
Copy-ToGuest $CodexExe $codexTarget
Copy-ToGuest $GuestScript $scriptTarget
Invoke-Guest { param($root) Get-ChildItem -LiteralPath $root -File -Recurse | Unblock-File -ErrorAction SilentlyContinue } @($GuestRoot) | Out-Null
Write-Log 'files copied to guest'

$guestResult = Invoke-Guest {
    param($script, $work, $old, $new, $oldManifest, $newManifest, $isolation, $codex, $result)
    $output = & $script -Work $work -OldInstaller $old -NewInstaller $new -OldManifest $oldManifest -NewManifest $newManifest -IsolationEvidence $isolation -CodexExe $codex -OutReport $result 2>&1
    $output | ForEach-Object { [string]$_ }
} @($scriptTarget, $GuestRoot, $oldTarget, $newTarget, $manifestTarget, $newManifestTarget, $isolationTarget, $codexTarget, $resultTarget)
$guestResult | ForEach-Object { Write-Log ('guest: ' + $_) }

$hostResult = Join-Path $ReportDir 'result.json'
Copy-FromGuest $resultTarget $hostResult
Write-Log ('report copied ' + $hostResult)
$report = Get-Content -LiteralPath $hostResult -Raw | ConvertFrom-Json
Write-Log ('report result=' + [string]$report.result)
$Log | Set-Content -LiteralPath (Join-Path $ReportDir 'driver.log') -Encoding UTF8
if ([string]$report.result -ne 'passed') { exit 1 }
exit 0