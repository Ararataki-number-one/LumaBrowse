[CmdletBinding()]
param(
    [string] $ExePath = (Join-Path $PSScriptRoot '..\artifacts\release-v4.4.0\LumaBrowse-v4.4.0-Windows-x64\LumaBrowse.exe'),
    [string] $OutJson = (Join-Path $PSScriptRoot '..\artifacts\bench-v4.4.0.json')
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$artifacts = Join-Path $root 'artifacts'
$exe = (Resolve-Path -LiteralPath $ExePath).Path
$output = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutJson)
if (!$output.StartsWith("$root\", [StringComparison]::OrdinalIgnoreCase) -or
    [IO.Path]::GetExtension($output) -ne '.json') {
    throw 'Choose an output JSON file inside the desktop repository.'
}
$leaf = 'v440-bench-' + [Guid]::NewGuid().ToString('N').Substring(0, 10)
$work = Join-Path $artifacts $leaf
New-Item -ItemType Directory -Path $work | Out-Null
$original = @{}
try {
    # Inherit only process-local settings. The manager, WebView2, fixture and
    # foreground hook all write their temporary files under this disposable root.
    $settings = @{
        TEMP = $work
        TMP = $work
        LUMA_QA_ROOT = $work
        LUMA_DATA_DIR = (Join-Path $work 'data')
        LUMA_BACKGROUND_TEST = '1'
        LUMA_TEST_BACKGROUND = '1'
    }
    foreach ($key in $settings.Keys) {
        $original[$key] = [Environment]::GetEnvironmentVariable($key, 'Process')
        [Environment]::SetEnvironmentVariable($key, $settings[$key], 'Process')
    }
    & node (Join-Path $PSScriptRoot 'bench-windows.mjs') $exe $output
    if ($LASTEXITCODE -ne 0) { throw "Benchmark failed (node exit $LASTEXITCODE)" }
    $report = Get-Content -LiteralPath $output -Encoding UTF8 -Raw | ConvertFrom-Json
    if ($report.foregroundActivations -ne 0) { throw 'Foreground activation check failed' }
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
