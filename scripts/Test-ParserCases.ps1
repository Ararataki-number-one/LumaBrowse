# Check the exact optimized test output, excluding compilation time.
# Counts come from assertions in the five production parser harnesses.
[CmdletBinding()]
param()
$ErrorActionPreference = 'Stop'
$project = Split-Path -Parent $PSScriptRoot
. (Join-Path $PSScriptRoot 'Set-ReleaseEnvironment.ps1')
Remove-Item Env:CARGO_TARGET_DIR -ErrorAction SilentlyContinue
Push-Location -LiteralPath (Join-Path $project 'src-tauri')
try {
    $output = @(cargo test --release --locked --lib --quiet fuzz_parsers -- --nocapture --test-threads=1)
    if ($LASTEXITCODE) { throw "Parser regressions failed with exit code $LASTEXITCODE" }
    $joined = $output -join [Environment]::NewLine
    $total = 0
    $groups = @()
    foreach ($group in @('control', 'proxy', 'lpenv', 'updater', 'imports')) {
        $hits = [regex]::Matches($joined, "LUMA_FUZZ $group (\d+)\b")
        if ($hits.Count -ne 1) { throw "Missing or repeated fixture report for $group" }
        $count = [int]$hits[0].Groups[1].Value
        if ($count -lt 500) { throw "Not enough $group cases" }
        $groups += "$group=$count"
        $total += $count
    }
    $result = [regex]::Match($joined,'test result: ok\. 5 passed; 0 failed; 0 ignored;[^\r\n]*finished in ([0-9]+(?:\.[0-9]+)?)s')
    if (!$result.Success -or $total -lt 2500) { throw 'Incomplete deterministic regression suite' }
    $elapsed = [double]::Parse($result.Groups[1].Value, [Globalization.CultureInfo]::InvariantCulture)
    if ($elapsed -ge 5.0) { throw "Parser regression time exceeded ($elapsed seconds)" }
    Write-Host "PASS deterministic parser regressions $total cases, $($result.Groups[1].Value)s, $($groups -join ' ')"
} finally {
    Pop-Location
}
