[CmdletBinding()]
param(
    [string] $Executable
)
$ErrorActionPreference = 'Stop'
$project = Split-Path -Parent $PSScriptRoot
if (!$Executable) {
    $Executable = Join-Path $project 'src-tauri\target\release\lumabrowse.exe'
}
$exe = (Resolve-Path -LiteralPath $Executable).Path
$exeDir = Split-Path -Parent $exe
$lumactl = Join-Path $exeDir 'lumactl.exe'
if (!(Test-Path -LiteralPath $lumactl -PathType Leaf)) {
    throw "Missing lumactl.exe next to $exe"
}

$tempData = Join-Path ([IO.Path]::GetTempPath()) ("LumaBrowse-v2-smoke-" + [Guid]::NewGuid().ToString('N').Substring(0, 8))
New-Item -Path $tempData -ItemType Directory -Force | Out-Null

# Start foreground activation watcher (0 activations allowed!)
$watchScript = Join-Path $project 'tests\Watch-Foreground.ps1'
$psi = New-Object System.Diagnostics.ProcessStartInfo
$psi.FileName = 'powershell.exe'
$psi.Arguments = "-NoProfile -ExecutionPolicy Bypass -File `"$watchScript`""
$psi.UseShellExecute = $false
$psi.RedirectStandardOutput = $true
$psi.RedirectStandardInput = $true
$psi.RedirectStandardError = $true
$psi.CreateNoWindow = $true
$watcher = [System.Diagnostics.Process]::Start($psi)
$readyLine = $watcher.StandardOutput.ReadLine()
if ($readyLine -ne 'ready') {
    throw "Foreground watcher failed to initialize: $readyLine"
}

$app = $null
try {
    $appPsi = New-Object System.Diagnostics.ProcessStartInfo
    $appPsi.FileName = $exe
    $appPsi.WorkingDirectory = $exeDir
    $appPsi.UseShellExecute = $false
    $appPsi.EnvironmentVariables['LUMA_TEST_BACKGROUND'] = '1'
    $appPsi.EnvironmentVariables['LUMA_DATA_DIR'] = $tempData
    $app = [System.Diagnostics.Process]::Start($appPsi)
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

    # Verify lumactl refuses read while API is default off
    $prevPref = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    $ctlOut = & $lumactl --data-dir $tempData status 2>&1
    $ctlCode = $LASTEXITCODE
    $ErrorActionPreference = $prevPref
    if ($ctlCode -eq 0) {
        throw "Expected lumactl status to fail when API is default off, got: $ctlOut"
    }
    Write-Host "PASS lumactl enforces API default-off security gate ($ctlOut)"
} finally {
    if ($app -and !$app.HasExited) {
        $app.Kill()
        $app.WaitForExit(5000) | Out-Null
    }
    $watcher.StandardInput.WriteLine('stop')
    $watcher.StandardInput.Close()
    $events = $watcher.StandardOutput.ReadToEnd()
    $watcher.WaitForExit(5000) | Out-Null
    $activations = 0
    if ($app) {
        foreach ($line in ($events -split "`r?`n")) {
            $parts = $line.Trim() -split '\s+'
            if ($parts.Length -ge 2 -and ($parts[0] -eq "$($app.Id)" -or $parts[1] -eq "$($app.Id)")) {
                $activations++
            }
        }
    }
    Remove-Item -LiteralPath $tempData -Recurse -Force -ErrorAction SilentlyContinue
    Write-Host "Observed foreground activations: $activations"
    if ($activations -ne 0) {
        throw "Foreground activation violation detected ($activations activations)!"
    }
}
Write-Host 'PASS silent background smoke test (0 crashes, 0 foreground activations)'
exit 0
