# Validate the exact candidate consumed by the installer, updater and E2E.
[CmdletBinding()]
param()
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
function Read-ReleaseJson([string] $File) {
    Get-Content -LiteralPath $File -Encoding UTF8 -Raw | ConvertFrom-Json
}
function Get-ReleaseDigest([string] $File) {
    (Get-FileHash -LiteralPath $File -Algorithm SHA256).Hash.ToLowerInvariant()
}
$v = (Read-ReleaseJson (Join-Path $root 'package.json')).version
if ($v -notmatch '^\d+\.\d+\.\d+$') { throw 'Invalid package version' }
$name = "LumaBrowse-v$v-Windows-x64"
$out = Join-Path $root "artifacts\release-v$v"
$base = Join-Path $out $name
foreach ($dir in (Join-Path $root 'artifacts'), $out, $base) {
    $item = Get-Item -LiteralPath $dir -Force
    if (!$item.PSIsContainer -or $item.Attributes -band [IO.FileAttributes]::ReparsePoint) {
        throw "Invalid release directory $dir"
    }
}
if (Get-ChildItem -LiteralPath $out -Recurse -Force -Attributes ReparsePoint) {
    throw 'Release tree contains a reparse point'
}
$config = Read-ReleaseJson (Join-Path $root 'src-tauri\tauri.conf.json')
$iss = [IO.File]::ReadAllBytes((Join-Path $root 'installer\LumaBrowse.iss'))
if ([BitConverter]::ToString($iss, 0, 3) -ne 'EF-BB-BF' -or
    ![Text.Encoding]::UTF8.GetString($iss).Contains(('#define AppVersion "{0}"' -f $v)) -or
    $config.productName -cne 'LumaBrowse' -or $config.version -cne $v) {
    throw 'Version, installer UTF-8 BOM or ASCII productName mismatch'
}
$manifestPath = Join-Path $out 'latest.json'
$rawManifest = [IO.File]::ReadAllText($manifestPath)
if ($rawManifest.Contains("`r`n")) {
    throw 'The released manifest must use the same LF line endings as the public feed'
}
$manifest = Read-ReleaseJson $manifestPath
if ($manifest.version -cne $v -or $manifest.tag -cne "v$v" -or !$manifest.notes) {
    throw 'Incorrect release manifest'
}
$url = "https://github.com/Ararataki-number-one/LumaBrowse/releases/download/v$v"
$zip = Join-Path $out "$name.zip"
$setup = Join-Path $out "$name-Setup.exe"
$zipHash = Get-ReleaseDigest $zip
$setupHash = Get-ReleaseDigest $setup
if ($zipHash -cne $manifest.sha256 -or (Get-Item -LiteralPath $zip).Length -ne $manifest.sizeBytes -or
    $setupHash -cne $manifest.installerSha256 -or (Get-Item -LiteralPath $setup).Length -ne $manifest.installerSizeBytes -or
    $manifest.downloadUrl -cne "$url/$name.zip" -or $manifest.installerUrl -cne "$url/$name-Setup.exe") {
    throw 'Download URL, size or SHA-256 mismatch'
}
$exe = Get-Item -LiteralPath (Join-Path $base 'LumaBrowse.exe')
if (($exe.VersionInfo.ProductVersion -split '[+-]')[0] -notin @($v, "$v.0")) { throw 'Incorrect PE version' }
foreach ($file in 'LumaBrowse.exe', 'lumactl.exe') {
    if ((Get-ReleaseDigest (Join-Path $base $file)) -ne
        (Get-ReleaseDigest (Join-Path $root "src-tauri\target\release\$file"))) {
        throw "Package differs from local release binary: $file"
    }
}
$sums = Join-Path $base 'SHA256SUMS.txt'
$expected = @{}
foreach ($line in (Get-Content -LiteralPath $sums -Encoding UTF8)) {
    if ($line -cnotmatch '^([a-f0-9]{64})  ([A-Za-z0-9_./-]+)$' -or
        $Matches[2] -match '(^/|//|\.\.)' -or $expected.ContainsKey($Matches[2])) {
        throw "Malformed or duplicate internal checksum: $line"
    }
    $expected[$Matches[2]] = $Matches[1]
}
if ($expected.Count -ne 7 -or $expected.ContainsKey('SHA256SUMS.txt')) { throw 'Expected seven files plus the checksum list' }
$expected['SHA256SUMS.txt'] = Get-ReleaseDigest $sums
$files = @(Get-ChildItem -LiteralPath $base -Recurse -File -Force)
if ($files.Count -ne 8) { throw 'Unexpected payload count' }
foreach ($f in $files) {
    $relative = $f.FullName.Substring($base.Length + 1).Replace('\', '/')
    if ($expected[$relative] -cne (Get-ReleaseDigest $f.FullName)) { throw "Payload mismatch: $relative" }
}
Add-Type -AssemblyName System.IO.Compression.FileSystem
$archive = [IO.Compression.ZipFile]::OpenRead($zip)
try {
    if ($archive.Entries.Count -ne 8) { throw 'Expected eight ZIP entries' }
    foreach ($entry in $archive.Entries) {
        if (!$entry.FullName.StartsWith("$name/", [StringComparison]::Ordinal) -or
            $entry.FullName -match '\\|:|//|\.\.|/\.($|/)' -or $entry.Length -gt 96MB) {
            throw "Invalid archive member: $($entry.FullName)"
        }
        $key = $entry.FullName.Substring($name.Length + 1)
        if (!$expected.ContainsKey($key)) { throw "Unexpected or duplicate member: $key" }
        $stream = $entry.Open()
        try { $digest = (Get-FileHash -InputStream $stream -Algorithm SHA256).Hash.ToLowerInvariant() }
        finally { $stream.Dispose() }
        if ($expected[$key] -cne $digest) { throw "Archive mismatch: $key" }
        $expected.Remove($key)
    }
} finally { $archive.Dispose() }
if ($expected.Count -ne 0) { throw 'Missing archive members' }

# Uncompressed members were byte-matched above. Check also the wrapper files
# and partial home path in all three encodings, including unaligned strings.
$map = [Text.Encoding]::GetEncoding(28591)
$homePart = Split-Path -Leaf $env:USERPROFILE
$patterns = foreach ($prefix in @("Users\$homePart", "Users/$homePart", "Users\\$homePart")) {
    foreach ($enc in [Text.Encoding]::UTF8, [Text.Encoding]::Unicode, [Text.Encoding]::BigEndianUnicode) {
        $map.GetString($enc.GetBytes($prefix))
    }
}
$checksums = @("$setupHash  $name-Setup.exe", "$zipHash  $name.zip", "$(Get-ReleaseDigest $manifestPath)  latest.json")
$outer = Join-Path $out 'SHA256SUMS.txt'
[IO.File]::WriteAllLines($outer, [string[]] $checksums, [Text.UTF8Encoding]::new($false))
foreach ($file in @($files.FullName) + @($zip, $setup, $manifestPath, $outer)) {
    $data = $map.GetString([IO.File]::ReadAllBytes($file))
    foreach ($pattern in $patterns) {
        if ($data.IndexOf($pattern, [StringComparison]::OrdinalIgnoreCase) -ge 0) {
            throw "Private build path in $(Split-Path -Leaf $file)"
        }
    }
}
Write-Host "PASS v$v PE, BOM, productName, manifest, 8 POSIX ZIP entries, all digests, UTF-8/UTF-16LE/BE (0 private paths)"
$checksums
"$(Get-ReleaseDigest $outer)  SHA256SUMS.txt"
