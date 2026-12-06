[CmdletBinding()]
param(
    [Parameter(Mandatory=$true)][string]$RunId,
    [string]$PythonPath='python',
    [switch]$VerifyOnly
)
$ErrorActionPreference='Stop'
try {
    $root=Split-Path -Parent $PSScriptRoot
    if ($RunId -cnotmatch '^[a-f0-9]{32}$') { throw 'invalid_run' }
    $harness=Join-Path $root 'tests/release_desktop_candidate.py'
    $approved=[regex]::Match((Get-Content -LiteralPath $harness -Raw -Encoding UTF8),"(?m)^APPROVED_RUN='([a-f0-9]{32})'$")
    if (-not $approved.Success -or $approved.Groups[1].Value -cne $RunId) { throw 'invalid_run' }
    $run=Join-Path $root ('.tools/productization-release/run-'+$RunId)
    $runItem=Get-Item -LiteralPath $run -Force
    if (-not $runItem.PSIsContainer -or ($runItem.Attributes -band [IO.FileAttributes]::ReparsePoint)) { throw 'invalid_run' }
    if (Test-Path -LiteralPath (Join-Path $run '.release-quarantine')) { throw 'quarantined_run' }
    $toolRecord=Get-Content -LiteralPath (Join-Path $run 'producer-toolchain-inspection-v2.json') -Raw -Encoding UTF8 | ConvertFrom-Json
    $pwshPath=[string]$toolRecord.tools.'pwsh.exe'.path
    if ($pwshPath -cnotmatch '^[A-Za-z]:\\' -or -not (Test-Path -LiteralPath $pwshPath -PathType Leaf)) { throw 'pwsh_missing' }
    $release=Join-Path $run 'release'
    if (-not $VerifyOnly) {
        & $PythonPath $harness $RunId
        if ($LASTEXITCODE -ne 0) { throw 'build_failed' }
    }
    & $pwshPath -NoProfile -File (Join-Path $PSScriptRoot 'verify-release.ps1') -ReleaseDirectory $release
    if ($LASTEXITCODE -ne 0) { throw 'verify_failed' }
    Write-Output ('release_ready ' + $release)
    exit 0
} catch {
    Write-Output ('release_build_failed ' + $_.Exception.Message)
    exit 1
}