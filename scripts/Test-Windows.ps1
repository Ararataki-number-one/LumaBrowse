[CmdletBinding()]
param(
    [string] $Executable
)
$ErrorActionPreference = 'Stop'
$project = Split-Path -Parent $PSScriptRoot
if (!$Executable) {
    $Executable = Join-Path $project 'src-tauri\target\release\lumabrowse.exe'
}
if ($env:LOCALAPPDATA -and $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Executable) -eq
    (Join-Path $env:LOCALAPPDATA 'Programs\LumaBrowse\LumaBrowse.exe')) {
    throw 'Use a disposable test binary, never the installed application.'
}
$exe = (Resolve-Path -LiteralPath $Executable).Path
$exeDir = Split-Path -Parent $exe
$lumactl = Join-Path $exeDir 'lumactl.exe'
if (!(Test-Path -LiteralPath $lumactl -PathType Leaf)) {
    throw "Missing lumactl.exe next to $exe"
}

function New-SmokeProcessInfo([string] $Path) {
    $info = New-Object System.Diagnostics.ProcessStartInfo
    $info.FileName = $Path
    $info.WorkingDirectory = $exeDir
    $info.UseShellExecute = $false
    $info.CreateNoWindow = $true
    foreach ($key in 'TEMP', 'TMP', 'LUMA_DATA_DIR', 'LUMA_KERNELS_DIR', 'LUMA_QA_ROOT') {
        $info.EnvironmentVariables[$key] = $tempData
    }
    $info.EnvironmentVariables['LUMA_TEST_BACKGROUND'] = '1'
    foreach ($key in 'WEBVIEW2_USER_DATA_FOLDER', 'WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS', 'LUMA_TEST_CDP_PORT') {
        $info.EnvironmentVariables.Remove($key)
    }
    return $info
}

function Stop-SmokeChild([System.Diagnostics.Process] $Child) {
    if (!$Child) { return }
    if (!$Child.HasExited) {
        $Child.Kill()
        if (!$Child.WaitForExit(5000)) { throw "Test child $($Child.Id) did not exit" }
    }
    $Child.Dispose()
}

$tempRoot = (Resolve-Path -LiteralPath ([IO.Path]::GetTempPath())).ProviderPath
$leaf = 'LumaBrowse-v2-smoke-' + [Guid]::NewGuid().ToString('N')
$tempData = (New-Item -Path (Join-Path $tempRoot $leaf) -ItemType Directory).FullName
$app = $ctl = $watcher = $null
try {
    $watchScript = Join-Path $project 'tests\Watch-Foreground.ps1'
    $psi = New-SmokeProcessInfo 'powershell.exe'
    $psi.Arguments = '-NoProfile -ExecutionPolicy Bypass -File "' + $watchScript + '"'
    $psi.RedirectStandardOutput = $psi.RedirectStandardInput = $psi.RedirectStandardError = $true
    $watcher = [System.Diagnostics.Process]::Start($psi)
    $watchErrors = $watcher.StandardError.ReadToEndAsync()
    $ready = $watcher.StandardOutput.ReadLineAsync()
    if (!$ready.Wait(10000) -or $ready.Result -cne 'ready' -or $watcher.HasExited) {
        throw 'Foreground watcher failed to initialize'
    }
    $events = $watcher.StandardOutput.ReadToEndAsync()
    $app = [System.Diagnostics.Process]::Start((New-SmokeProcessInfo $exe))
    Write-Host "Started silent LumaBrowse v2 pid=$($app.Id) dataDir=$tempData"

    # Wait up to 10s for redb + public_snapshot.json initialization and confirm 0 crash
    $deadline = (Get-Date).AddSeconds(10)
    $dbPath = Join-Path $tempData 'lumabrowse.redb'
    $snapPath = Join-Path $tempData 'public_snapshot.json'
    while ((Get-Date) -lt $deadline) {
        if ($app.HasExited) {
            throw "LumaBrowse exited prematurely with code $($app.ExitCode)"
        }
        if ((Test-Path -LiteralPath $dbPath) -and (Test-Path -LiteralPath $snapPath)) {
            break
        }
        Start-Sleep -Milliseconds 150
    }
    if (!(Test-Path -LiteralPath $dbPath) -or !(Test-Path -LiteralPath $snapPath)) {
        throw "Timed out waiting for lumabrowse.redb and public_snapshot.json"
    }
    Start-Sleep -Milliseconds 1200
    if ($app.HasExited) {
        throw "LumaBrowse crashed shortly after startup with code $($app.ExitCode)"
    }
    Write-Host "PASS redb + public_snapshot.json created cleanly without crash"

    # A crash, missing snapshot or parse error must not count as an API refusal.
    $snapshot = Get-Content -Raw -Encoding UTF8 -LiteralPath $snapPath | ConvertFrom-Json
    if ($snapshot.apiEnabled -isnot [bool] -or $snapshot.apiEnabled) { throw 'API is not disabled in snapshot' }
    $cli = New-SmokeProcessInfo $lumactl
    $cli.Arguments = '--data-dir "' + $tempData + '" status'
    $cli.RedirectStandardError = $cli.RedirectStandardOutput = $true
    $cli.StandardErrorEncoding = [Text.Encoding]::UTF8
    $ctl = [System.Diagnostics.Process]::Start($cli)
    $ctlErr = $ctl.StandardError.ReadToEndAsync()
    $ctlOut = $ctl.StandardOutput.ReadToEndAsync()
    if (!$ctl.WaitForExit(10000) -or !$ctlErr.Wait(2000) -or !$ctlOut.Wait(2000)) {
        throw 'Timed out waiting for lumactl status'
    }
    if ($ctl.ExitCode -ne 1 -or $ctlOut.Result.Trim() -or $ctlErr.Result -notmatch 'API & AI MCP') {
        throw "Unexpected lumactl status result (exit $($ctl.ExitCode))"
    }
    Write-Host 'PASS lumactl enforces API default-off security gate'
    if ($app.HasExited) { throw 'Manager exited during lumactl test' }
    $tracked = @($app.Id, $ctl.Id)
    Stop-SmokeChild $app
    $app = $null
    if ($watcher.HasExited) { throw 'Foreground watcher exited before stop' }
    $watcher.StandardInput.WriteLine('stop')
    $watcher.StandardInput.Close()
    if (!$watcher.WaitForExit(5000) -or !$events.Wait(2000) -or !$watchErrors.Wait(2000)) {
        throw 'Timed out waiting for foreground watcher shutdown'
    }
    if ($watcher.ExitCode -ne 0) { throw "Foreground watcher failed: $($watchErrors.Result)" }
    $lines = $events.Result.TrimEnd() -split '\r?\n'
    if ($lines[-1] -cne 'stopped') { throw 'Incomplete foreground event stream' }
    $activations = 0
    for ($i = 0; $i -lt $lines.Length - 1; $i++) {
        if ($lines[$i] -notmatch '^(\d+) (\d+)$') { throw 'Malformed foreground event' }
        if ($tracked -contains [int]$Matches[1] -or $tracked -contains [int]$Matches[2]) { $activations++ }
    }
    Write-Host "Observed foreground activations: $activations"
    if ($activations -ne 0) {
        throw "Foreground activation violation detected ($activations activations)!"
    }
} finally {
    Stop-SmokeChild $ctl
    Stop-SmokeChild $app
    Stop-SmokeChild $watcher
    $target = Get-Item -LiteralPath $tempData -Force
    if ($target.Parent.FullName.TrimEnd('\') -ne $tempRoot.TrimEnd('\') -or $target.Name -ne $leaf -or
        ($target.Attributes -band [IO.FileAttributes]::ReparsePoint)) { throw 'Unsafe smoke cleanup path' }
    for ($attempt = 0; $attempt -lt 12; $attempt++) {
        try {
            Remove-Item -LiteralPath $target.FullName -Recurse -Force -ErrorAction Stop
            break
        } catch {
            if ($attempt -eq 11) { throw }
            Start-Sleep -Milliseconds 250
        }
    }
}
Write-Host 'PASS silent background smoke test (0 crashes, 0 foreground activations)'
exit 0
