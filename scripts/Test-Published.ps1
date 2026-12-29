# Run from a checkout of the release commit, after publishing the four assets.
[CmdletBinding()]
param()
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$repo = 'Ararataki-number-one/LumaBrowse'
$feed = Join-Path $root 'updates\latest.json'
$info = Get-Content -LiteralPath $feed -Raw -Encoding UTF8 | ConvertFrom-Json
$tag = $info.tag
if ($tag -notmatch '^v\d+\.\d+\.\d+$' -or $tag -ne "v$($info.version)") {
    throw 'Invalid release tag'
}
$basename = "LumaBrowse-$tag-Windows-x64"
$artifacts = Join-Path $root 'artifacts'
$source = Join-Path $artifacts "release-$tag"
$ref = "https://github.com/$repo/releases"
$download = "$ref/download/$tag"
$raw = "https://raw.githubusercontent.com/$repo/main/updates/latest.json"
$stage = 'public-' + [guid]::NewGuid().ToString('N')
$dir = Join-Path $artifacts $stage
$names = @("$basename-Setup.exe", "$basename.zip", 'latest.json', 'SHA256SUMS.txt')
if ($info.installerUrl -cne "$download/$($names[0])" -or $info.downloadUrl -cne "$download/$($names[1])") {
    throw 'Feed does not target this repository and tag'
}
$localHash = @{}
foreach ($name in $names) {
    $localHash[$name] = (Get-FileHash -LiteralPath (Join-Path $source $name)).Hash.ToLowerInvariant()
}
if ($localHash['latest.json'] -ne (Get-FileHash -LiteralPath $feed).Hash -or
    $localHash[$names[0]] -ne $info.installerSha256 -or $localHash[$names[1]] -ne $info.sha256) {
    throw 'Local update feed does not match published candidate'
}
function Test-PublicUrl([string] $Url, [string] $Name, [string] $Digest) {
    $path = Join-Path $dir $Name
    for ($i = 0; $i -lt 6; $i++) {
        # No session, authentication or cookies. Keep the final response code
        # after GitHub's signed asset redirects, not a redirect's Location.
        $code = & curl.exe -q -sS -L --proto '=https' --proto-redir '=https' --connect-timeout 15 --max-time 180 -w '%{http_code}' -o $path $Url
        if ($LASTEXITCODE -eq 0 -and $code -eq '200' -and (Test-Path -LiteralPath $path -PathType Leaf)) {
            $actual = (Get-FileHash -LiteralPath $path).Hash.ToLowerInvariant()
            $length = (Get-Item -LiteralPath $path).Length
            if (($Digest -and $actual -ceq $Digest) -or
                (!$Digest -and $length -gt 0 -and (Select-String -LiteralPath $path -SimpleMatch $tag -Quiet))) {
                return [pscustomobject]@{url=$Url; status=[int]$code; bytes=$length; sha256=$actual}
            }
        }
        if ($i -lt 5) { Start-Sleep -Seconds ([Math]::Min(60, [Math]::Pow(2, $i + 1))) }
    }
    throw "Public GET failed or bytes differ: $Url (last HTTP $code)"
}
if ((Get-Item -LiteralPath $artifacts).Attributes -band [IO.FileAttributes]::ReparsePoint) {
    throw 'Unexpected artifact root'
}
New-Item -ItemType Directory -Path $dir | Out-Null
try {
    $checks = @(
        Test-PublicUrl "$ref/tag/$tag" 'release.html' ''
        foreach ($name in $names) { Test-PublicUrl "$download/$name" $name $localHash[$name] }
        Test-PublicUrl $raw 'feed.json' $localHash['latest.json']
    )
    if ($checks.Count -ne 6) { throw 'Incomplete public checks' }
    $checks | Format-Table status,bytes,url -AutoSize
    $report = Join-Path $artifacts "public-$tag.json"
    [IO.File]::WriteAllText($report, ($checks | ConvertTo-Json -Depth 4), [Text.UTF8Encoding]::new($false))
} finally {
    $item = Get-Item -LiteralPath $dir -Force
    if ($item.Name -ne $stage -or $item.Parent.FullName -ne $artifacts -or
        ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)) { throw 'Unsafe public check cleanup' }
    Remove-Item -LiteralPath $item.FullName -Recurse -Force
}
