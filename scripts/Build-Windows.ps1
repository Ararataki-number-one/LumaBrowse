[CmdletBinding()]
param(
    [Alias('OutDir')][string] $OutputDirectory,
    [switch] $SkipTests,
    [switch] $Zip,
    [switch] $Installer,
    [switch] $NoUpdateManifest
)
$ErrorActionPreference = 'Stop'
$project = Split-Path -Parent $PSScriptRoot
$tauriDir = Join-Path $project 'src-tauri'
# Apply rustc --remap-path-prefix before every Cargo invocation.
. (Join-Path $PSScriptRoot 'Set-ReleaseEnvironment.ps1')

function Assert-PortablePrivacy([byte[]] $Bytes, [string] $Name) {
    # Latin1 maps each input byte to one code point, including embedded NULs and unaligned UTF-16.
    $byteMap = [Text.Encoding]::GetEncoding(28591)
    $data = $byteMap.GetString($Bytes)
    foreach ($root in @($roots.Keys) + @($env:USERPROFILE, $env:LUMA_MINGW_BIN)) {
        if (!$root -or $root.Length -lt 4) { continue }
        foreach ($prefix in @($root, $root.Replace('\','/'), $root.Replace('\','\\'))) {
            foreach ($enc in @([Text.Encoding]::UTF8, [Text.Encoding]::Unicode, [Text.Encoding]::BigEndianUnicode)) {
                if ($data.IndexOf($byteMap.GetString($enc.GetBytes($prefix)), [StringComparison]::OrdinalIgnoreCase) -ge 0) {
                    throw "Private build path in $Name ($($enc.WebName)); refusing distribution"
                }
            }
        }
    }
}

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

    node tests/check-architecture.mjs
    if ($LASTEXITCODE) { throw 'Frontend architecture checks failed' }
    node tests/check-rust-architecture.mjs
    if ($LASTEXITCODE) { throw 'Rust architecture and safety checks failed' }
    node tests/check-ipc-contracts.mjs
    if ($LASTEXITCODE) { throw 'IPC command or DTO contract drift' }
    node tests/check-idle-rendering.mjs
    if ($LASTEXITCODE) { throw 'Idle rendering policy failed' }
    node tests/check-v52-ui-lifecycle.mjs
    if ($LASTEXITCODE) { throw 'UI lifecycle tests failed' }
    foreach ($check in @('actions', 'lifecycle', 'state')) {
        node "tests/check-v55-ui-$check.mjs"
        if ($LASTEXITCODE) { throw "UI regression checks failed for $check" }
    }
    node tests/perf-bundle-budget.mjs
    if ($LASTEXITCODE) { throw 'Bundle budget failed' }

    Push-Location -LiteralPath $tauriDir
    try {
        Write-Host '==> Running cargo fmt --check...'
        Remove-Item Env:CARGO_TARGET_DIR -ErrorAction SilentlyContinue
        cargo fmt --all -- --check
        if ($LASTEXITCODE -ne 0) { throw 'cargo fmt check failed' }

        Write-Host '==> Running cargo clippy --release --all-targets -- -D warnings...'
        Remove-Item Env:CARGO_TARGET_DIR -ErrorAction SilentlyContinue
        cargo clippy --release --all-targets -- -D warnings
        if ($LASTEXITCODE -ne 0) { throw 'cargo clippy failed' }

        if (!$SkipTests) {
            Write-Host '==> Running cargo test --release...'
            Remove-Item Env:CARGO_TARGET_DIR -ErrorAction SilentlyContinue
            cargo test --release
            if ($LASTEXITCODE -ne 0) { throw 'cargo test failed' }
            & (Join-Path $PSScriptRoot 'Test-ParserCases.ps1')
        }

        Write-Host '==> Building release binaries (lumabrowse + lumactl)...'
        Remove-Item Env:CARGO_TARGET_DIR -ErrorAction SilentlyContinue
        cargo build --release --bins --features custom-protocol
        if ($LASTEXITCODE -ne 0) { throw 'cargo build --release failed' }

        if ($Installer) {
            Remove-Item Env:CARGO_TARGET_DIR -ErrorAction SilentlyContinue
            cargo build --release --example live_luma_rpc_bridge
            if ($LASTEXITCODE) { throw 'RPC bridge build failed' }
        }

        Remove-Item Env:CARGO_TARGET_DIR -ErrorAction SilentlyContinue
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

        if ($Installer) {
            $bridge = Join-Path $releaseDir 'examples\live_luma_rpc_bridge.exe'
            Assert-PortablePrivacy ([IO.File]::ReadAllBytes($bridge)) 'live_luma_rpc_bridge.exe'
        }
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

        Get-ChildItem -LiteralPath $destination -File -Recurse | ForEach-Object {
            Assert-PortablePrivacy ([IO.File]::ReadAllBytes($_.FullName)) $_.Name
        }
        $prefixLen = $destination.TrimEnd('\').Length + 1
        $hashes = Get-ChildItem -LiteralPath $destination -Recurse -File | Sort-Object FullName | ForEach-Object {
            $rel = $_.FullName.Substring($prefixLen).Replace('\', '/')
            '{0}  {1}' -f (Get-FileHash -Algorithm SHA256 -LiteralPath $_.FullName).Hash.ToLowerInvariant(), $rel
        }
        [IO.File]::WriteAllLines((Join-Path $destination 'SHA256SUMS.txt'), $hashes, (New-Object System.Text.UTF8Encoding($false)))

        if ($Installer) {
            $compiler = @(
                $env:ISCC_EXE
                (Join-Path $env:LOCALAPPDATA 'Programs\Inno Setup 6\ISCC.exe')
                (Join-Path ${env:ProgramFiles(x86)} 'Inno Setup 6\ISCC.exe')
                (Get-Command ISCC.exe -ErrorAction SilentlyContinue).Source
            ) | Where-Object { $_ -and (Test-Path -LiteralPath $_ -PathType Leaf) } | Select-Object -First 1
            if (!$compiler) { throw 'Inno Setup 6 not found. Set ISCC_EXE to the compiler path.' }
            $output = Split-Path -Parent $destination
            $setupName = "LumaBrowse-v$version-Windows-x64-Setup.exe"
            $setupPath = Join-Path $output $setupName
            & $compiler /Q "/O$output" "/DAppVersion=$version" "/DPayloadDir=$destination" (Join-Path $project 'installer\LumaBrowse.iss')
            if ($LASTEXITCODE -ne 0) { throw 'Inno Setup compilation failed' }
            Assert-PortablePrivacy ([IO.File]::ReadAllBytes($setupPath)) $setupName
            $setupHash = (Get-FileHash -Algorithm SHA256 -LiteralPath $setupPath).Hash.ToLowerInvariant()
            $setupSize = (Get-Item -LiteralPath $setupPath).Length
            Write-Host "Setup privacy scan PASS (UTF-8, UTF-16LE, UTF-16BE), SHA-256 $setupHash, $setupSize bytes"
        }

        if ($Zip) {
            $zipPath = "$destination.zip"
            if (Test-Path -LiteralPath $zipPath) { Remove-Item -LiteralPath $zipPath -Force }
            # Write POSIX forward-slash ZIP entries explicitly so Windows PowerShell 5.1 (.NET 4.8)
            # never emits backslash paths that the strict ZipSlip updater rejects.
            Add-Type -AssemblyName System.IO.Compression, System.IO.Compression.FileSystem
            $level = [IO.Compression.CompressionLevel]::Optimal
            if ([Enum]::IsDefined([IO.Compression.CompressionLevel], 'SmallestSize')) {
                $level = [IO.Compression.CompressionLevel]::SmallestSize
            }
            $rootName = Split-Path -Leaf $destination
            $zipArchive = [IO.Compression.ZipFile]::Open($zipPath, [IO.Compression.ZipArchiveMode]::Create)
            try {
                Get-ChildItem -LiteralPath $destination -Recurse -File | Sort-Object FullName | ForEach-Object {
                    $rel = $_.FullName.Substring($prefixLen).Replace('\', '/')
                    $entryName = "$rootName/$rel"
                    [IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zipArchive, $_.FullName, $entryName, $level) | Out-Null
                }
            } finally {
                $zipArchive.Dispose()
            }
            Assert-PortablePrivacy ([IO.File]::ReadAllBytes($zipPath)) 'portable ZIP'
            $archive = [IO.Compression.ZipFile]::OpenRead($zipPath)
            try {
                foreach ($entry in $archive.Entries) {
                    if ($entry.FullName.Contains('\') -or $entry.FullName.StartsWith('/') -or $entry.FullName.Contains(':')) {
                        throw "Invalid non-POSIX ZIP entry path: $($entry.FullName)"
                    }
                    $stream = $entry.Open()
                    $memory = New-Object IO.MemoryStream
                    try {
                        $stream.CopyTo($memory)
                        Assert-PortablePrivacy ($memory.ToArray()) $entry.Name
                    } finally { $stream.Dispose(); $memory.Dispose() }
                }
            } finally { $archive.Dispose() }
            Write-Host 'Binary and ZIP privacy scan + POSIX entry check PASS (UTF-8, UTF-16LE, UTF-16BE)'
            $zipHash = (Get-FileHash -Algorithm SHA256 -LiteralPath $zipPath).Hash.ToLowerInvariant()
            $zipSize = (Get-Item -LiteralPath $zipPath).Length
            Write-Host "ZIP Created: $zipPath (SHA-256: $zipHash, Size: $zipSize bytes)"

            # Write/update updates/latest.json for portable in-app auto-updater
            if (!$NoUpdateManifest -or $Installer) {
            # A local candidate may be validated without advertising it to clients.
            $updatesDir = if ($NoUpdateManifest) {
                Join-Path $project "artifacts/release-v$version"
            } else { Join-Path $project 'updates' }
            if (!(Test-Path -LiteralPath $updatesDir)) {
                New-Item -Path $updatesDir -ItemType Directory -Force | Out-Null
            }
            $notesText = "LumaBrowse v$version Windows x64 Portable Release"
            $releaseDoc = Join-Path $project "docs\releases\v$version.md"
            if (Test-Path -LiteralPath $releaseDoc -PathType Leaf) {
                $docLines = Get-Content -LiteralPath $releaseDoc -Encoding UTF8 | Where-Object { $_ -and !$_.StartsWith('---') }
                $summaryLines = New-Object System.Collections.Generic.List[string]
                foreach ($line in $docLines) {
                    if ($line -match '^##\s*验证与视觉验收') { break }
                    $summaryLines.Add($line)
                    if ($summaryLines.Count -ge 18) { break }
                }
                if ($summaryLines.Count -gt 0) {
                    $joined = ($summaryLines -join "`n").Trim()
                    if ($joined.Length -gt 1200) {
                        $joined = $joined.Substring(0, 1200) + '...'
                    }
                    $notesText = $joined
                }
            }
            $manifestObj = [ordered]@{
                version     = $version
                tag         = "v$version"
                publishedAt = (Get-Date).ToUniversalTime().ToString('yyyy-MM-ddTHH:mm:ssZ')
                notes       = $notesText
                downloadUrl = "https://github.com/Ararataki-number-one/LumaBrowse/releases/download/v$version/LumaBrowse-v$version-Windows-x64.zip"
                sha256      = $zipHash
                sizeBytes   = [int64]$zipSize
            }
            if ($Installer) {
                $manifestObj.installerUrl = "https://github.com/Ararataki-number-one/LumaBrowse/releases/download/v$version/$setupName"
                $manifestObj.installerSha256 = $setupHash
                $manifestObj.installerSizeBytes = [int64]$setupSize
            }
            # Keep the release asset and Git's LF-normalized updater feed byte-identical.
            $manifestJson = ($manifestObj | ConvertTo-Json -Depth 4).Replace("`r`n", "`n") + "`n"
            $latestJsonPath = Join-Path $updatesDir 'latest.json'
            [IO.File]::WriteAllText($latestJsonPath, $manifestJson, (New-Object System.Text.UTF8Encoding($false)))
            Write-Host "Update manifest written: $latestJsonPath"
            }
        }

        $vi = (Get-Item -LiteralPath (Join-Path $destination 'LumaBrowse.exe')).VersionInfo
        Write-Host "Packaged LumaBrowse v$version -> $destination (PE FileVersion=$($vi.FileVersion) ProductVersion=$($vi.ProductVersion))"
    } finally {
        Pop-Location
    }
} finally {
    Pop-Location
}
