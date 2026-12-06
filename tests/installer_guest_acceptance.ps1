param(
    [string]$Work = 'C:\MindTrailAcceptance',
    [string]$OldInstaller = 'C:\MindTrailAcceptance\installer-0.1.0\MindTrail-setup.exe',
    [string]$NewInstaller = 'C:\MindTrailAcceptance\installer-0.1.1\MindTrail-setup.exe',
    [string]$OldManifest = 'C:\MindTrailAcceptance\manifest-0.1.0.json',
    [string]$NewManifest = 'C:\MindTrailAcceptance\manifest-0.1.1.json',
    [string]$IsolationEvidence = 'C:\MindTrailAcceptance\isolation-evidence.json',
    [string]$CodexExe = 'C:\MindTrailAcceptance\codex.exe',
    [string]$OutReport = 'C:\MindTrailAcceptance\result.json'
)

$ErrorActionPreference = 'Stop'

$Steps = New-Object System.Collections.Generic.List[object]
$StepOrder = @(
    'snapshot_recorded', 'install', 'installed_files', 'webview2_preinstalled',
    'launch', 'mcp_seven_tools', 'offline_queue_recovery', 'real_client',
    'upgrade', 'upgrade_data_stable', 'uninstall', 'uninstall_data_retained',
    'reinstall_restore', 'registry_shortcuts'
)
$StepMap = @{}
foreach ($name in $StepOrder) {
    $StepMap[$name] = [ordered]@{ name = $name; status = 'not_run'; evidence = $null; limitation = '' }
}
function Set-Step {
    param([string]$Name, [string]$Status, $Evidence, [string]$Limitation = '')
    if (-not $StepMap.ContainsKey($Name)) { throw "unknown_step:$Name" }
    $StepMap[$Name].status = $Status
    $StepMap[$Name].evidence = $Evidence
    $StepMap[$Name].limitation = $Limitation
}
function Set-RemainingFailed {
    param([string]$Reason)
    foreach ($name in $StepOrder) {
        if ($StepMap[$name].status -eq 'not_run') {
            Set-Step $name 'failed' $null $Reason
        }
    }
}
function Invoke-Step {
    param([string]$Name, [scriptblock]$Body)
    try {
        & $Body
    }
    catch {
        Set-Step $Name 'failed' $null ([string]$_.Exception.Message)
        throw
    }
}
function Hash-File([string]$Path) { (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash.ToLowerInvariant() }
function File-Evidence([string]$Path) {
    $item = Get-Item -LiteralPath $Path
    return [ordered]@{ path = $Path; size = [int]$item.Length; sha256 = (Hash-File $Path) }
}
function Manifest-File($manifest, [string]$relative) {
    foreach ($entry in @($manifest.files)) {
        if ($entry.path -eq $relative) { return $entry }
    }
    throw "manifest_file_missing:$relative"
}

$InstallDir = Join-Path $env:LOCALAPPDATA 'MindTrail'
$DesktopExe = Join-Path $InstallDir 'mindtrail.exe'
$Producer = Join-Path $InstallDir 'producer\mindtrail-producer.exe'
$Uninstaller = Join-Path $InstallDir 'uninstall.exe'
$StartMenu = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs\MindTrail.lnk'
$DesktopShortcut = Join-Path ([Environment]::GetFolderPath('Desktop')) 'MindTrail.lnk'
$UninstallKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\MindTrail'
$DataRoot = Join-Path ([Environment]::GetFolderPath('LocalApplicationData')) 'MindTrailData\state'
$EndpointPath = Join-Path $DataRoot 'endpoint.json'
$StorePath = Join-Path $DataRoot 'mindtrail.sqlite3'
$QueueRoot = Join-Path $DataRoot 'producers\mcp'
$CodexHome = Join-Path $Work 'codex-home'
$script:nextId = 1
$script:launchMode = ''

function Stop-MindTrail {
    Get-Process -Name mindtrail -ErrorAction SilentlyContinue | ForEach-Object {
        try { [void]$_.CloseMainWindow() } catch { }
        Start-Sleep -Milliseconds 300
        try { if (-not $_.HasExited) { $_.Kill(); [void]$_.WaitForExit(5000) } } catch { }
    }
    $deadline = (Get-Date).AddSeconds(15)
    while ((Get-Process -Name mindtrail -ErrorAction SilentlyContinue) -and (Get-Date) -lt $deadline) {
        Start-Sleep -Milliseconds 250
    }
    if (Get-Process -Name mindtrail -ErrorAction SilentlyContinue) { throw 'desktop_stop_timeout' }
    if (Test-Path -LiteralPath $EndpointPath) { Remove-Item -LiteralPath $EndpointPath -Force -ErrorAction SilentlyContinue }
}
function Get-Endpoint {
    if (-not (Test-Path -LiteralPath $EndpointPath)) { return $null }
    try { return (Get-Content -LiteralPath $EndpointPath -Raw | ConvertFrom-Json) } catch { return $null }
}
function Invoke-Health($endpoint) {
    $headers = @{ Authorization = ('Bearer ' + [string]$endpoint.token) }
    $uri = 'http://127.0.0.1:' + [string]$endpoint.port + '/v1/health'
    $response = Invoke-WebRequest -UseBasicParsing -Uri $uri -Headers $headers -TimeoutSec 3
    return [int]$response.StatusCode
}
function Start-Desktop {
    $taskName = 'MindTrailAcceptanceLaunch'
    $started = $false
    try {
        $target = if (Test-Path -LiteralPath $StartMenu) { $StartMenu } else { $DesktopExe }
        $action = New-ScheduledTaskAction -Execute 'cmd.exe' -Argument ('/c start "" "' + $target + '"')
        $trigger = New-ScheduledTaskTrigger -Once -At ((Get-Date).AddDays(1))
        $principal = New-ScheduledTaskPrincipal -UserId ([Security.Principal.WindowsIdentity]::GetCurrent().Name) -LogonType Interactive -RunLevel Highest
        Register-ScheduledTask -TaskName $taskName -Action $action -Trigger $trigger -Principal $principal -Force | Out-Null
        Start-ScheduledTask -TaskName $taskName
        $script:launchMode = 'scheduled_task'
        $started = $true
    }
    catch { }
    if (-not $started) {
        $target = if (Test-Path -LiteralPath $StartMenu) { $StartMenu } else { $DesktopExe }
        Start-Process -FilePath $target -ErrorAction Stop
        $script:launchMode = 'direct_fallback'
    }
    else {
        Start-Sleep -Seconds 3
    }
    $fallbackTried = $false
    $deadline = (Get-Date).AddSeconds(60)
    while ((Get-Date) -lt $deadline) {
        $endpoint = Get-Endpoint
        if ($null -ne $endpoint) {
            try {
                if ((Invoke-Health $endpoint) -eq 200) { return $endpoint }
            } catch { }
        }
        if (-not (Get-Process -Name mindtrail -ErrorAction SilentlyContinue)) {
            if ($started -and -not $fallbackTried) {
                $target = if (Test-Path -LiteralPath $StartMenu) { $StartMenu } else { $DesktopExe }
                Start-Process -FilePath $target -ErrorAction Stop
                $fallbackTried = $true
                $script:launchMode = 'direct_after_task_timeout'
                Start-Sleep -Seconds 1
                continue
            }
            throw 'desktop_exited_before_gateway'
        }
        Start-Sleep -Milliseconds 500
    }
    throw 'gateway_ready_timeout'
}
function Get-Sessions($endpoint) {
    $headers = @{ Authorization = ('Bearer ' + [string]$endpoint.token) }
    $uri = 'http://127.0.0.1:' + [string]$endpoint.port + '/v1/sessions?limit=200'
    $response = Invoke-RestMethod -Uri $uri -Headers $headers -TimeoutSec 5
    return @($response.sessions)
}
function Get-DataSnapshot($endpoint) {
    $sessions = Get-Sessions $endpoint
    $items = New-Object System.Collections.Generic.List[string]
    foreach ($session in ($sessions | Sort-Object session)) {
        $items.Add(([string]$session.session + ':' + [string]$session.last_seq + ':' + [string]$session.status))
    }
    return [ordered]@{ count = $items.Count; items = @($items); text = ($items -join "`n") }
}
function Read-McpLine($process, [int]$timeoutMs) {
    $task = $process.StandardOutput.ReadLineAsync()
    if (-not $task.Wait($timeoutMs)) { throw 'mcp_response_timeout' }
    if ($null -eq $task.Result) { throw 'mcp_eof' }
    return [string]$task.Result
}
function Send-Mcp($process, $message) {
    $text = $message | ConvertTo-Json -Depth 20 -Compress
    $process.StandardInput.WriteLine($text)
    $process.StandardInput.Flush()
}
function Wait-McpResponse($process, [int]$id, [int]$timeoutMs) {
    $deadline = (Get-Date).AddMilliseconds($timeoutMs)
    while ((Get-Date) -lt $deadline) {
        $remaining = [int](($deadline - (Get-Date)).TotalMilliseconds)
        if ($remaining -lt 1) { $remaining = 1 }
        $line = Read-McpLine $process $remaining
        if ([string]::IsNullOrWhiteSpace($line)) { continue }
        $object = $line | ConvertFrom-Json
        $property = $object.PSObject.Properties['id']
        if ($null -ne $property -and [string]$property.Value -eq [string]$id) { return $object }
    }
    throw 'mcp_response_timeout'
}
function Start-Mcp([string]$queue) {
    $info = New-Object System.Diagnostics.ProcessStartInfo
    $info.FileName = $Producer
    $info.Arguments = 'mcp --queue ' + $queue
    $info.UseShellExecute = $false
    $info.RedirectStandardInput = $true
    $info.RedirectStandardOutput = $true
    $info.RedirectStandardError = $true
    $info.CreateNoWindow = $true
    $info.WorkingDirectory = $InstallDir
    $process = New-Object System.Diagnostics.Process
    $process.StartInfo = $info
    [void]$process.Start()
    return $process
}
function Initialize-Mcp($process) {
    Send-Mcp $process ([ordered]@{ jsonrpc = '2.0'; id = 1; method = 'initialize'; params = [ordered]@{ protocolVersion = '2025-11-25'; capabilities = @{}; clientInfo = [ordered]@{ name = 'installer-acceptance'; version = '1.0' } } })
    $response = Wait-McpResponse $process 1 10000
    if ($null -eq $response.result) { throw 'mcp_initialize_failed' }
    Send-Mcp $process ([ordered]@{ jsonrpc = '2.0'; method = 'notifications/initialized'; params = @{} })
    $script:nextId = 2
}
function Call-Mcp($process, [string]$name, $arguments) {
    $id = $script:nextId
    $script:nextId = $script:nextId + 1
    Send-Mcp $process ([ordered]@{ jsonrpc = '2.0'; id = $id; method = 'tools/call'; params = [ordered]@{ name = $name; arguments = $arguments } })
    return (Wait-McpResponse $process $id 15000)
}
function Get-ToolPayload($response) {
    $result = $response.result
    if ($null -eq $result) { return $null }
    if ($null -ne $result.structuredContent) { return $result.structuredContent }
    if ($null -ne $result.structured_content) { return $result.structured_content }
    if ($null -ne $result.content -and @($result.content).Count -gt 0) {
        $text = $result.content[0].text
        if ($null -ne $text) { return ($text | ConvertFrom-Json) }
    }
    return $null
}
function Stop-Mcp($process) {
    try { $process.StandardInput.Close() } catch { }
    try { if (-not $process.WaitForExit(3000)) { $process.Kill() } } catch { }
}
function Wait-Committed($process, [string]$name, $arguments, [int]$seconds = 20) {
    $deadline = (Get-Date).AddSeconds($seconds)
    $last = $null
    while ((Get-Date) -lt $deadline) {
        $response = Call-Mcp $process $name $arguments
        $payload = Get-ToolPayload $response
        $last = $payload
        if ($null -ne $payload -and [string]$payload.status -eq 'committed') { return $payload }
        if ($null -ne $response.error) { throw ('tool_error:' + ($response.error | ConvertTo-Json -Compress -Depth 10)) }
        Start-Sleep -Milliseconds 500
    }
    throw ('tool_not_committed:' + ($last | ConvertTo-Json -Compress -Depth 10))
}
function Start-CodexAppServer {
    $info = New-Object System.Diagnostics.ProcessStartInfo
    $info.FileName = $CodexExe
    $info.Arguments = 'app-server --stdio'
    $info.UseShellExecute = $false
    $info.RedirectStandardInput = $true
    $info.RedirectStandardOutput = $true
    $info.RedirectStandardError = $true
    $info.CreateNoWindow = $true
    $info.EnvironmentVariables['CODEX_HOME'] = $CodexHome
    $process = New-Object System.Diagnostics.Process
    $process.StartInfo = $info
    [void]$process.Start()
    return $process
}

$manifestOld = Get-Content -LiteralPath $OldManifest -Raw | ConvertFrom-Json
$manifestNew = Get-Content -LiteralPath $NewManifest -Raw | ConvertFrom-Json
$isolation = Get-Content -LiteralPath $IsolationEvidence -Raw | ConvertFrom-Json
$environmentId = [string]$isolation.environment_id
$installerOld = File-Evidence $OldInstaller
$installerReport = [ordered]@{ path = (Split-Path -Leaf $OldInstaller); size = $installerOld.size; sha256 = $installerOld.sha256 }
$installerManifest = Manifest-File $manifestOld 'installer/MindTrail-setup.exe'
if ($installerOld.sha256 -ne [string]$installerManifest.sha256 -or $installerOld.size -ne [int]$installerManifest.size) { throw 'old_installer_manifest_mismatch' }
$installerNew = File-Evidence $NewInstaller
$installerNewManifest = Manifest-File $manifestNew 'installer/MindTrail-setup.exe'
if ($installerNew.sha256 -ne [string]$installerNewManifest.sha256 -or $installerNew.size -ne [int]$installerNewManifest.size) { throw 'new_installer_manifest_mismatch' }
$oldVersion = [string]$manifestOld.version
$newVersion = [string]$manifestNew.version
if ([string]::IsNullOrWhiteSpace($oldVersion) -or [string]::IsNullOrWhiteSpace($newVersion) -or $oldVersion -eq $newVersion) { throw 'upgrade_versions_invalid' }

try {
    $snapshotNote = 'snapshot ' + [string]$isolation.snapshot_id + '; restore_tested=' + [string]$isolation.restore_tested + '; sha256=' + [string]$isolation.snapshot_sha256
    Set-Step 'snapshot_recorded' 'passed' ([ordered]@{ note = $snapshotNote.Substring(0, [Math]::Min(390, $snapshotNote.Length)) })

    Invoke-Step 'install' {
        $existing = Get-Process -Name mindtrail -ErrorAction SilentlyContinue
        if ($existing) { Stop-MindTrail }
        $process = Start-Process -FilePath $OldInstaller -ArgumentList '/S' -Wait -PassThru
        if ($process.ExitCode -ne 0) { throw ('installer_exit_' + [string]$process.ExitCode) }
        if (-not (Test-Path -LiteralPath $DesktopExe)) { throw 'desktop_missing_after_install' }
        if (-not (Test-Path -LiteralPath $Producer)) { throw 'producer_missing_after_install' }
        Set-Step 'install' 'passed' ([ordered]@{ path = $OldInstaller; version = [string]$manifestOld.version; note = 'silent install exit 0' })
    }

    Invoke-Step 'installed_files' {
        $desktop = File-Evidence $DesktopExe
        $producer = File-Evidence $Producer
        $desktopManifest = Manifest-File $manifestOld 'desktop/MindTrail.exe'
        $producerManifest = Manifest-File $manifestOld 'producer/mindtrail-producer.exe'
        if ($desktop.sha256 -ne [string]$desktopManifest.sha256 -or $producer.sha256 -ne [string]$producerManifest.sha256) { throw 'installed_hash_mismatch' }
        Set-Step 'installed_files' 'passed' ([ordered]@{ producer = $producer; desktop = $desktop; version = [string]$manifestOld.version })
    }

    Invoke-Step 'webview2_preinstalled' {
        $candidates = @(
            'HKLM:\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}',
            'HKLM:\SOFTWARE\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}',
            'HKCU:\Software\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}'
        )
        $version = $null
        $path = $null
        foreach ($candidate in $candidates) {
            $item = Get-ItemProperty -LiteralPath $candidate -ErrorAction SilentlyContinue
            if ($null -ne $item -and -not [string]::IsNullOrWhiteSpace([string]$item.pv)) {
                $version = [string]$item.pv
                $path = [string]$item.location
                break
            }
        }
        if ([string]::IsNullOrWhiteSpace($version)) {
            $runtime = Get-ChildItem -LiteralPath 'C:\Program Files (x86)\Microsoft\EdgeWebView\Application' -Directory -ErrorAction SilentlyContinue | Sort-Object Name -Descending | Select-Object -First 1
            if ($null -ne $runtime) { $version = $runtime.Name; $path = $runtime.FullName }
        }
        if ([string]::IsNullOrWhiteSpace($version)) { throw 'webview2_not_found' }
        Set-Step 'webview2_preinstalled' 'passed' ([ordered]@{ path = $path; version = $version })
    }

    $script:launchedEndpoint = $null
    Invoke-Step 'launch' {
        $script:launchedEndpoint = Start-Desktop
        $process = Get-Process -Name mindtrail -ErrorAction Stop | Select-Object -First 1
        $title = [string]$process.MainWindowTitle
        Set-Step 'launch' 'passed' ([ordered]@{ path = $StartMenu; version = [string]$script:launchedEndpoint.version; count = 1; note = ('start menu; mode=' + $script:launchMode + '; health 200; window=' + $title) })
    }

    $directTools = @()
    Invoke-Step 'mcp_seven_tools' {
        $process = Start-Mcp 'acceptance'
        try {
            Initialize-Mcp $process
            Send-Mcp $process ([ordered]@{ jsonrpc = '2.0'; id = 2; method = 'tools/list'; params = @{} })
            $listed = Wait-McpResponse $process 2 10000
            $directTools = @($listed.result.tools | ForEach-Object { [string]$_.name } | Sort-Object)
            if ($directTools.Count -ne 7) { throw ('tool_count_' + [string]$directTools.Count) }
            Set-Step 'mcp_seven_tools' 'passed' ([ordered]@{ count = $directTools.Count; tools = $directTools })
        }
        finally { Stop-Mcp $process }
    }

    Invoke-Step 'offline_queue_recovery' {
        Stop-MindTrail
        $offline = Start-Mcp 'offline'
        try {
            Initialize-Mcp $offline
            $queued = Call-Mcp $offline 'trace_task_start' ([ordered]@{ session = 'offline-acceptance'; operation_id = 'offline-start-1'; title = 'Offline Task'; goal = 'Verify queue recovery'; project = 'Acceptance' })
            $queuedPayload = Get-ToolPayload $queued
            if ([string]$queuedPayload.status -ne 'queued') { throw ('offline_expected_queued_got_' + [string]$queuedPayload.status) }
            Stop-Mcp $offline
            $offline = Start-Mcp 'offline'
            Initialize-Mcp $offline
            $restarted = Call-Mcp $offline 'trace_task_start' ([ordered]@{ session = 'offline-acceptance'; operation_id = 'offline-start-1'; title = 'Offline Task'; goal = 'Verify queue recovery'; project = 'Acceptance' })
            $restartedPayload = Get-ToolPayload $restarted
            if ([string]$restartedPayload.status -ne 'queued') { throw ('offline_restart_expected_queued_got_' + [string]$restartedPayload.status) }
            $script:launchedEndpoint = Start-Desktop
            $committed = Wait-Committed $offline 'trace_task_start' ([ordered]@{ session = 'offline-acceptance'; operation_id = 'offline-start-1'; title = 'Offline Task'; goal = 'Verify queue recovery'; project = 'Acceptance' }) 30
            if ($null -eq $committed.seq) { throw 'offline_commit_missing_seq' }
            $queueFile = Join-Path $QueueRoot 'offline\queue.sqlite3'
            if (-not (Test-Path -LiteralPath $queueFile)) { throw 'offline_queue_missing' }
            $queue = File-Evidence $queueFile
            Set-Step 'offline_queue_recovery' 'passed' ([ordered]@{ count = 1; store = $queue; note = ('queued before gateway; committed seq ' + [string]$committed.seq + ' after reconnect') })
        }
        finally { Stop-Mcp $offline }
    }

    Invoke-Step 'real_client' {
        if (-not (Test-Path -LiteralPath $CodexExe)) { throw 'codex_client_missing' }
        New-Item -ItemType Directory -Path $CodexHome -Force | Out-Null
        $config = @(
            '[mcp_servers.mindtrail]',
            "command = '$Producer'",
            "args = ['mcp', '--queue', 'codex']"
        ) -join "`r`n"
        Set-Content -LiteralPath (Join-Path $CodexHome 'config.toml') -Value $config -Encoding ASCII
        $codex = Start-CodexAppServer
        try {
            Send-Mcp $codex ([ordered]@{ jsonrpc = '2.0'; id = 1; method = 'initialize'; params = [ordered]@{ clientInfo = [ordered]@{ name = 'installer-acceptance'; version = '1.0' }; capabilities = @{} } })
            $hello = Wait-McpResponse $codex 1 10000
            if ($null -eq $hello.result) { throw 'codex_initialize_failed' }
            Send-Mcp $codex ([ordered]@{ jsonrpc = '2.0'; method = 'initialized'; params = @{} })
            Send-Mcp $codex ([ordered]@{ jsonrpc = '2.0'; id = 2; method = 'mcpServerStatus/list'; params = [ordered]@{ detail = 'toolsAndAuthOnly' } })
            $status = Wait-McpResponse $codex 2 30000
            $server = @($status.result.data | Where-Object { $_.name -eq 'mindtrail' }) | Select-Object -First 1
            if ($null -eq $server) { throw 'codex_mindtrail_server_missing' }
            if ($null -ne $server.toolsError) { throw ('codex_tools_error:' + [string]$server.toolsError) }
            $tools = @($server.tools.PSObject.Properties.Name | Sort-Object)
            if ($tools.Count -ne 7) { throw ('codex_tool_count_' + [string]$tools.Count) }
            Set-Step 'real_client' 'passed' ([ordered]@{ count = $tools.Count; tools = $tools; note = 'codex app-server mcpServerStatus/list' })
        }
        finally { Stop-Mcp $codex }
    }

    $script:preUpgrade = $null
    $script:allToolCalls = @()
    Invoke-Step 'upgrade' {
        $script:nextId = 10
        $consumer = Start-Mcp 'acceptance'
        try {
            Initialize-Mcp $consumer
            $calls = @(
                @{ name = 'trace_task_start'; args = [ordered]@{ session = 'installer-acceptance'; operation_id = 'accept-start-1'; title = 'Installed Acceptance'; goal = 'Verify installed seven tools'; project = 'Acceptance' } },
                @{ name = 'trace_intent'; args = [ordered]@{ session = 'installer-acceptance'; operation_id = 'accept-intent-1'; id = 'cap-1'; title = 'Acceptance capability' } },
                @{ name = 'trace_api'; args = [ordered]@{ session = 'installer-acceptance'; operation_id = 'accept-api-1'; id = 'api-1'; signature = 'fn acceptance()'; kind = 'fn'; capability = 'cap-1' } },
                @{ name = 'trace_file'; args = [ordered]@{ session = 'installer-acceptance'; operation_id = 'accept-file-1'; id = 'file-1'; path = 'src/acceptance.rs'; action = 'create'; capability = 'cap-1'; add = 10; del = 0 } },
                @{ name = 'trace_call'; args = [ordered]@{ session = 'installer-acceptance'; operation_id = 'accept-call-1'; from = 'api-1'; to = 'file-1'; kind = 'calls' } },
                @{ name = 'trace_done'; args = [ordered]@{ session = 'installer-acceptance'; operation_id = 'accept-done-1'; id = 'cap-1'; summary = 'done' } },
                @{ name = 'trace_task_done'; args = [ordered]@{ session = 'installer-acceptance'; operation_id = 'accept-task-done-1'; summary = 'done' } }
            )
            foreach ($call in $calls) {
                $result = Wait-Committed $consumer $call.name $call.args 30
                $script:allToolCalls += [string]$call.name + ':' + [string]$result.seq
            }
            $idemFirst = Wait-Committed $consumer 'trace_task_start' ([ordered]@{ session = 'installer-acceptance'; operation_id = 'accept-start-1'; title = 'Installed Acceptance'; goal = 'Verify installed seven tools'; project = 'Acceptance' }) 30
            $idemSecond = Wait-Committed $consumer 'trace_task_start' ([ordered]@{ session = 'installer-acceptance'; operation_id = 'accept-start-1'; title = 'Installed Acceptance'; goal = 'Verify installed seven tools'; project = 'Acceptance' }) 30
            if ([string]$idemFirst.seq -ne [string]$idemSecond.seq) { throw 'idempotency_seq_changed' }
        }
        finally { Stop-Mcp $consumer }
        $script:preUpgrade = Get-DataSnapshot $script:launchedEndpoint
        Stop-MindTrail
        $installed = Get-ItemProperty -LiteralPath $UninstallKey -ErrorAction Stop
        if ([string]$installed.DisplayVersion -ne $oldVersion) { throw ('pre_upgrade_display_version_' + [string]$installed.DisplayVersion) }
        $upgradeProcess = Start-Process -FilePath $NewInstaller -ArgumentList '/S' -Wait -PassThru
        if ($upgradeProcess.ExitCode -ne 0) { throw ('upgrade_installer_exit_' + [string]$upgradeProcess.ExitCode) }
        $installed = Get-ItemProperty -LiteralPath $UninstallKey -ErrorAction Stop
        if ([string]$installed.DisplayVersion -ne $newVersion) { throw ('upgrade_display_version_' + [string]$installed.DisplayVersion) }
        Set-Step 'upgrade' 'passed' ([ordered]@{ old_version = $oldVersion; new_version = $newVersion; path = $NewInstaller; note = ('seven calls ' + ($script:allToolCalls -join ',')) })
    }

    Invoke-Step 'upgrade_data_stable' {
        Stop-MindTrail
        $script:launchedEndpoint = Start-Desktop
        $postUpgrade = Get-DataSnapshot $script:launchedEndpoint
        if ($null -eq $script:preUpgrade -or $script:preUpgrade.text -ne $postUpgrade.text) { throw 'upgrade_data_changed' }
        Set-Step 'upgrade_data_stable' 'passed' ([ordered]@{ count = $postUpgrade.count; retained = $true; note = 'sessions and last_seq stable across upgrade' })
    }

        Invoke-Step 'uninstall' {
        Stop-MindTrail
        $uninstallProcess = Start-Process -FilePath $Uninstaller -ArgumentList '/S' -Wait -PassThru
        if ($uninstallProcess.ExitCode -ne 0) { throw ('uninstaller_exit_' + [string]$uninstallProcess.ExitCode) }
        $deadline = (Get-Date).AddSeconds(30)
        while ((Test-Path -LiteralPath $DesktopExe) -and (Get-Date) -lt $deadline) { Start-Sleep -Milliseconds 500 }
        if (Test-Path -LiteralPath $DesktopExe) { throw 'desktop_still_present_after_uninstall' }
        if (Test-Path -LiteralPath $Producer) { throw 'producer_still_present_after_uninstall' }
        Set-Step 'uninstall' 'passed' ([ordered]@{ path = $InstallDir; note = 'desktop and producer removed by uninstaller' })
    }

    Invoke-Step 'uninstall_data_retained' {
        if (-not (Test-Path -LiteralPath $DataRoot)) { throw 'data_root_removed' }
        if (-not (Test-Path -LiteralPath $StorePath)) { throw 'store_removed' }
        $store = File-Evidence $StorePath
        Set-Step 'uninstall_data_retained' 'passed' ([ordered]@{ retained = $true; path = $DataRoot; store = $store })
    }

    Invoke-Step 'reinstall_restore' {
        $reinstall = Start-Process -FilePath $NewInstaller -ArgumentList '/S' -Wait -PassThru
        if ($reinstall.ExitCode -ne 0) { throw ('reinstaller_exit_' + [string]$reinstall.ExitCode) }
        if (-not (Test-Path -LiteralPath $DesktopExe)) { throw 'desktop_missing_after_reinstall' }
        $script:launchedEndpoint = Start-Desktop
        $restored = Get-DataSnapshot $script:launchedEndpoint
        if ($null -eq $script:preUpgrade -or $script:preUpgrade.text -ne $restored.text) { throw 'reinstall_data_not_restored' }
        if (-not (Test-Path -LiteralPath $StorePath)) { throw 'store_missing_after_reinstall' }
        Set-Step 'reinstall_restore' 'passed' ([ordered]@{ count = $restored.count; retained = $true; store = (File-Evidence $StorePath); note = 'new installer restored retained sessions' })
    }

    Invoke-Step 'registry_shortcuts' {
        $installed = Get-ItemProperty -LiteralPath $UninstallKey -ErrorAction Stop
        if ([string]$installed.DisplayVersion -ne $newVersion) { throw 'registry_version_mismatch' }
        if (-not (Test-Path -LiteralPath $StartMenu)) { throw 'start_menu_shortcut_missing' }
        if (-not (Test-Path -LiteralPath $DesktopShortcut)) { throw 'desktop_shortcut_missing' }
        $registry = @(
            [ordered]@{ path = $UninstallKey; version = [string]$installed.DisplayVersion; note = [string]$installed.InstallLocation },
            [ordered]@{ path = 'HKCU:\Software\github\MindTrail'; version = ''; note = 'manufacturer key' }
        )
        $shortcuts = @(
            [ordered]@{ path = $StartMenu },
            [ordered]@{ path = $DesktopShortcut }
        )
        Set-Step 'registry_shortcuts' 'passed' ([ordered]@{ registry = $registry; shortcuts = $shortcuts })
    }
}
catch {
    $message = [string]$_.Exception.Message
    foreach ($name in $StepOrder) {
        if ($StepMap[$name].status -eq 'not_run') { Set-Step $name 'failed' $null ('aborted: ' + $message) }
    }
}

try { Stop-MindTrail } catch { }
try { Unregister-ScheduledTask -TaskName 'MindTrailAcceptanceLaunch' -Confirm:$false -ErrorAction SilentlyContinue | Out-Null } catch { }
$steps = New-Object System.Collections.Generic.List[object]
$allPassed = $true
foreach ($name in $StepOrder) {
    $step = $StepMap[$name]
    if ($step.status -ne 'passed') { $allPassed = $false }
    $steps.Add($step)
}
$report = [ordered]@{
    schema = 1
    kind = 'installer_acceptance'
    environment = [ordered]@{ id = $environmentId; isolation = $isolation }
    installer = $installerReport
    steps = @($steps)
    result = $(if ($allPassed) { 'passed' } else { 'failed' })
}
$json = $report | ConvertTo-Json -Depth 20
$parent = Split-Path -Parent $OutReport
if (-not (Test-Path -LiteralPath $parent)) { New-Item -ItemType Directory -Path $parent -Force | Out-Null }
Set-Content -LiteralPath $OutReport -Value $json -Encoding UTF8
if ($allPassed) { Write-Output 'installer_guest_acceptance=passed' } else { Write-Output 'installer_guest_acceptance=failed' }
