[CmdletBinding()]
param(
    [Alias('OutDir')][string] $OutputDirectory,
    [switch] $SkipTests,
    [switch] $Zip
)
$ErrorActionPreference = 'Stop'
$project = Split-Path -Parent $PSScriptRoot
$tauriDir = Join-Path $project 'src-tauri'

# Ensure standard Rust toolchain + optional MinGW binutils are on PATH without touching external target directories
$candidatePaths = @(
    "$env:USERPROFILE\.cargo\bin"
)
if ($env:LUMA_MINGW_BIN) {
    $candidatePaths += $env:LUMA_MINGW_BIN
}
$candidatePaths += @(
    'C:\msys64\mingw64\bin',
    'C:\mingw64\bin'
)
$extraPaths = $candidatePaths | Where-Object { $_ -and (Test-Path $_) }
if ($extraPaths.Count -gt 0) {
    $env:PATH = ($extraPaths -join ';') + ';' + $env:PATH
}
Remove-Item Env:CARGO_TARGET_DIR -ErrorAction SilentlyContinue

Push-Location -LiteralPath $project
try {
    Write-Host '==> Building React + TypeScript frontend...'
    npm run build
    if ($LASTEXITCODE -ne 0) { throw 'Frontend build failed' }

    Push-Location -LiteralPath $tauriDir
    try {
        Write-Host '==> Running cargo fmt --check...'
        cargo fmt --all -- --check
        if ($LASTEXITCODE -ne 0) { throw 'cargo fmt check failed' }

        Write-Host '==> Running cargo clippy --release --all-targets -- -D warnings...'
        cargo clippy --release --all-targets -- -D warnings
        if ($LASTEXITCODE -ne 0) { throw 'cargo clippy failed' }

        if (!$SkipTests) {
            Write-Host '==> Running cargo test --release...'
            cargo test --release
            if ($LASTEXITCODE -ne 0) { throw 'cargo test failed' }
        }

        Write-Host '==> Building release binaries (lumabrowse + lumactl)...'
        cargo build --release --bins --features custom-protocol
        if ($LASTEXITCODE -ne 0) { throw 'cargo build --release failed' }

        $raw = (cargo metadata --format-version 1 --filter-platform x86_64-pc-windows-gnu) -join "`n"
        if ($LASTEXITCODE -ne 0) { throw 'cargo metadata failed' }
        if ($PSVersionTable.PSVersion.Major -ge 6) {
            $meta = $raw | ConvertFrom-Json -Depth 100
        } else {
            Add-Type -AssemblyName System.Web.Extensions
            $ser = New-Object System.Web.Script.Serialization.JavaScriptSerializer
            $ser.MaxJsonLength = [int]::MaxValue
            $meta = $ser.DeserializeObject($raw)
        }
        $main = $meta.packages | Where-Object { $_.name -eq 'lumabrowse' } | Select-Object -First 1
        $version = $main.version
        $releaseDir = Join-Path $meta.target_directory 'release'

        if (!$OutputDirectory) {
            $OutputDirectory = Join-Path (Split-Path -Parent $project) "LumaBrowse-v$version-Windows-x64"
        }
        $destination = [IO.Path]::GetFullPath($OutputDirectory)
        if (Test-Path -LiteralPath $destination) {
            Remove-Item -LiteralPath $destination -Recurse -Force
        }
        New-Item -Path $destination -ItemType Directory -Force | Out-Null

        Copy-Item -LiteralPath (Join-Path $releaseDir 'lumabrowse.exe') -Destination (Join-Path $destination 'LumaBrowse.exe')
        Copy-Item -LiteralPath (Join-Path $releaseDir 'lumactl.exe') -Destination (Join-Path $destination 'lumactl.exe')
        Copy-Item -LiteralPath (Join-Path $project 'LICENSE') -Destination (Join-Path $destination 'LICENSE.txt')

        $legal = Join-Path $destination 'licenses'
        New-Item -Path $legal -ItemType Directory -Force | Out-Null
        if (Test-Path -LiteralPath (Join-Path $project 'licenses')) {
            Copy-Item -Path (Join-Path $project 'licenses\*') -Destination $legal -Force
        }

        # Copy matching WebView2Loader.dll for x86_64-pc-windows-gnu builds
        $wvPkg = $meta.packages | Where-Object { $_.name -eq 'webview2-com-sys' } | Select-Object -First 1
        if ($wvPkg) {
            $loader = Join-Path (Split-Path -Parent $wvPkg.manifest_path) 'x64\WebView2Loader.dll'
            if (Test-Path -LiteralPath $loader -PathType Leaf) {
                Copy-Item -LiteralPath $loader -Destination (Join-Path $destination 'WebView2Loader.dll')
            } else {
                throw "WebView2Loader.dll not found at $loader"
            }
        }

        $prefixLen = $destination.TrimEnd('\').Length + 1
        $hashes = Get-ChildItem -LiteralPath $destination -Recurse -File | Sort-Object FullName | ForEach-Object {
            $rel = $_.FullName.Substring($prefixLen).Replace('\', '/')
            '{0}  {1}' -f (Get-FileHash -Algorithm SHA256 -LiteralPath $_.FullName).Hash.ToLowerInvariant(), $rel
        }
        [IO.File]::WriteAllLines((Join-Path $destination 'SHA256SUMS.txt'), $hashes, (New-Object System.Text.UTF8Encoding($false)))

        if ($Zip) {
            $zipPath = "$destination.zip"
            if (Test-Path -LiteralPath $zipPath) { Remove-Item -LiteralPath $zipPath -Force }
            Compress-Archive -Path $destination -DestinationPath $zipPath -CompressionLevel Optimal
            $zipHash = (Get-FileHash -Algorithm SHA256 -LiteralPath $zipPath).Hash
            Write-Host "ZIP Created: $zipPath (SHA-256: $zipHash)"
        }

        $vi = (Get-Item -LiteralPath (Join-Path $destination 'LumaBrowse.exe')).VersionInfo
        Write-Host "Packaged LumaBrowse v$version -> $destination (PE FileVersion=$($vi.FileVersion) ProductVersion=$($vi.ProductVersion))"
    } finally {
        Pop-Location
    }
} finally {
    Pop-Location
}
