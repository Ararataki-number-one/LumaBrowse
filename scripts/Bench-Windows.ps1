[CmdletBinding()]
param(
    [string] $ExePath,
    [string] $OutJson,
    [ValidatePattern('^\d+\.\d+\.\d+$')][string] $ExpectedVersion
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$artifacts = Join-Path $root 'artifacts'
$version = (Get-Content -LiteralPath (Join-Path $root 'package.json') -Encoding UTF8 -Raw | ConvertFrom-Json).version
if ($ExpectedVersion) { $version = $ExpectedVersion }
if (!$ExePath) { $ExePath = Join-Path $artifacts "release-v$version\LumaBrowse-v$version-Windows-x64\LumaBrowse.exe" }
if (!$OutJson) { $OutJson = Join-Path $artifacts "bench-v$version.json" }
$source = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($ExePath)
if (!$source.StartsWith("$artifacts\", [StringComparison]::OrdinalIgnoreCase) -or
    (Split-Path -Leaf $source) -ine 'LumaBrowse.exe') { throw 'Use an extracted desktop candidate under artifacts.' }
$exe = (Resolve-Path -LiteralPath $ExePath).Path
$output = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutJson)
if ((Split-Path -Parent $output) -ne $artifacts -or [IO.Path]::GetExtension($output) -ne '.json') {
    throw 'Choose an output JSON file in the artifacts directory.'
}
foreach ($p in $artifacts, (Split-Path -Parent $exe), $exe, $output) {
    if ((Test-Path -LiteralPath $p) -and ((Get-Item -LiteralPath $p).Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw 'The benchmark requires local, non-linked inputs and outputs.'
    }
}
$leaf = 'bench-' + [Guid]::NewGuid().ToString('N').Substring(0, 10)
$work = Join-Path $artifacts $leaf
New-Item -ItemType Directory -Path $work | Out-Null
$original = @{}
try {
    $bin = Join-Path $work 'bin'
    New-Item -ItemType Directory -Path $bin | Out-Null
    foreach ($file in 'LumaBrowse.exe', 'lumactl.exe', 'WebView2Loader.dll') {
        $src = Join-Path (Split-Path -Parent $exe) $file
        $dest = Join-Path $bin $file
        Copy-Item -LiteralPath $src -Destination $dest
        if ((Get-FileHash -LiteralPath $dest).Hash -ne (Get-FileHash -LiteralPath $src).Hash) {
            throw "Isolated binary mismatch: $file"
        }
    }
    $isolatedExe = Join-Path $bin 'LumaBrowse.exe'
    # Inherit only process-local settings. The manager, WebView2, fixture and
    # foreground hook all write their temporary files under this disposable root.
    $settings = @{
        TEMP = $work
        TMP = $work
        LUMA_QA_ROOT = $work
        LUMA_DATA_DIR = (Join-Path $work 'data')
        LUMA_KERNELS_DIR = (Join-Path $work 'kernels')
        LUMA_TEST_PWSH = (Get-Process -Id $PID).Path
        LUMA_TEST_AUTO_FREEZE = $null
        WEBVIEW2_USER_DATA_FOLDER = $null
        WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = $null
        LUMA_TEST_CDP_PORT = $null
        LUMA_BACKGROUND_TEST = '1'
        LUMA_TEST_BACKGROUND = '1'
    }
    foreach ($key in $settings.Keys) {
        $original[$key] = [Environment]::GetEnvironmentVariable($key, 'Process')
        [Environment]::SetEnvironmentVariable($key, $settings[$key], 'Process')
    }
    & node (Join-Path $PSScriptRoot 'bench-windows.mjs') $isolatedExe $output $version
    if ($LASTEXITCODE -ne 0) { throw "Benchmark failed (node exit $LASTEXITCODE)" }
    $report = Get-Content -LiteralPath $output -Encoding UTF8 -Raw | ConvertFrom-Json
    if ($report.foregroundActivations -ne 0) { throw 'Foreground activation check failed' }
    if ($report.version -ne $version -or $report.exeSha256 -ne (Get-FileHash -LiteralPath $exe).Hash) {
        throw 'Benchmark binary does not match the release'
    }
    $cpu = $report.idleManagerWithRunningBrowserCpuPct
    if ($null -eq $cpu -or $cpu -lt 0 -or $cpu -ge 5.0 -or $report.idleManager.elapsedMs -lt 4000) {
        throw "Idle Manager CPU must be below 5.0% of a logical core (observed $cpu%)"
    }
    Write-Host "PASS idleManagerWithRunningBrowserCpuPct = $cpu < 5.0"
} finally {
    foreach ($key in $original.Keys) {
        [Environment]::SetEnvironmentVariable($key, $original[$key], 'Process')
    }
    $target = (Resolve-Path -LiteralPath $work).Path
    if ((Split-Path -Parent $target) -ne $artifacts -or (Split-Path -Leaf $target) -ne $leaf -or
        ((Get-Item -LiteralPath $target).Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw 'Unexpected benchmark cleanup path'
    }
    for ($attempt = 0; $attempt -lt 12; $attempt++) {
        try {
            Remove-Item -LiteralPath $target -Recurse -Force -ErrorAction Stop
            break
        } catch {
            if ($attempt -eq 11) { throw }
            Start-Sleep -Milliseconds 300
        }
    }
}
