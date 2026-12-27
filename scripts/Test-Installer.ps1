# Run after Build-Windows.ps1 -Zip -Installer -NoUpdateManifest.
[CmdletBinding()]
param([string]$PreviousSetup)
$ErrorActionPreference = 'Stop'
$project = Split-Path -Parent $PSScriptRoot
$version = (Get-Content -Raw (Join-Path $project package.json) | ConvertFrom-Json).version
$name = "LumaBrowse-v$version-Windows-x64"
$base = Join-Path (Split-Path -Parent $project) $name
$setup = "$base-Setup.exe"
$manifest = Get-Content -Raw (Join-Path $project "artifacts/release-v$version/latest.json") | ConvertFrom-Json
foreach ($row in @(
    @{File=$setup; Hash=$manifest.installerSha256; Size=$manifest.installerSizeBytes; Url=$manifest.installerUrl}
    @{File="$base.zip"; Hash=$manifest.sha256; Size=$manifest.sizeBytes; Url=$manifest.downloadUrl}
)) {
    $leaf = Split-Path -Leaf $row.File
    if ($row.Hash -ne (Get-FileHash -LiteralPath $row.File).Hash -or
        $row.Size -ne (Get-Item -LiteralPath $row.File).Length -or
        $row.Url -cne "https://github.com/Ararataki-number-one/LumaBrowse/releases/download/v$version/$leaf") {
        throw "Invalid candidate metadata for $leaf"
    }
}
$appId = 'dev.lumabrowse.desktop'
$key = "Software\Microsoft\Windows\CurrentVersion\Uninstall\$($appId)_is1"
$reg = "HKCU:\$key"
if ((Test-Path -LiteralPath $reg) -or (Test-Path -LiteralPath "HKLM:\$key") -or
    (Test-Path -LiteralPath "$env:LOCALAPPDATA\Programs\LumaBrowse")) {
    throw 'Refusing to modify a real installation. Use an isolated Windows user.'
}
function Get-LiveLinks {
    foreach ($folder in 'DesktopDirectory','Programs','CommonDesktopDirectory','CommonPrograms') {
        $relative = if ($folder.EndsWith('Programs')) {'LumaBrowse\LumaBrowse.lnk'} else {'LumaBrowse.lnk'}
        $file = Join-Path ([Environment]::GetFolderPath($folder)) $relative
        if (Test-Path -LiteralPath $file) { "$folder $((Get-FileHash -LiteralPath $file).Hash)" }
    }
}
$originalLinks = (Get-LiveLinks) -join ','
$temp = [IO.Path]::GetFullPath([IO.Path]::GetTempPath())
$root = Join-Path $temp ("LumaSetup-" + [guid]::NewGuid().ToString('N'))
$dir = Join-Path $root 'Test Install'
$exe = Join-Path $dir 'LumaBrowse.exe'
$uninstall = Join-Path $dir 'unins000.exe'
$tracked = New-Object 'System.Collections.Generic.HashSet[int]'
$info = New-Object System.Diagnostics.ProcessStartInfo
$info.FileName = 'powershell.exe'
$info.Arguments = "-NoProfile -ExecutionPolicy Bypass -File `"$project\tests\Watch-Foreground.ps1`""
$info.UseShellExecute = $false
$info.CreateNoWindow = $true
$info.RedirectStandardInput = $true
$info.RedirectStandardOutput = $true
$watcher = [Diagnostics.Process]::Start($info)
if ($watcher.StandardOutput.ReadLine() -ne 'ready') { throw 'Foreground watcher failed' }

function Invoke-Quiet([string]$File, [string]$Arguments) {
    $process = Start-Process -FilePath $File -ArgumentList $Arguments -WindowStyle Hidden -PassThru
    [void]$tracked.Add($process.Id)
    $limit = (Get-Date).AddMinutes(3)
    while (!$process.WaitForExit(100)) {
        if ((Get-Date) -gt $limit) { throw 'Installer timeout' }
        # Include the setup loader and its extracted worker.
        foreach ($child in Get-CimInstance Win32_Process -Filter "ParentProcessId=$($process.Id)") {
            [void]$tracked.Add($child.ProcessId)
        }
    }
    if ($process.ExitCode -ne 0) { throw "Silent operation failed with code $($process.ExitCode)" }
}

function Test-Registration([string]$Expected) {
    $entry = Get-ItemProperty -LiteralPath $reg
    if ($entry.InstallLocation.TrimEnd('\') -ne $dir -or $entry.DisplayVersion -ne $Expected -or
        $entry.DisplayIcon -notlike "*$exe*" -or $entry.Publisher -ne 'LumaBrowse' -or
        $entry.UninstallString.Trim('"') -ne $uninstall) { throw 'Wrong uninstall registration' }
}

function Test-Shortcut([string]$Kind) {
    $path = Join-Path $dir "test-shell\$Kind\LumaBrowse.lnk"
    if (!(Test-Path -LiteralPath $path)) { throw "Missing $Kind shortcut" }
    $link = (New-Object -ComObject WScript.Shell).CreateShortcut($path)
    $folder = (New-Object -ComObject Shell.Application).NameSpace((Split-Path -Parent $path))
    $id = $folder.ParseName('LumaBrowse.lnk').ExtendedProperty('System.AppUserModel.ID')
    if ($link.TargetPath -ne $exe -or $link.WorkingDirectory -ne $dir -or
        $link.IconLocation -notlike "*$exe*" -or $id -cne $appId) { throw "Invalid $Kind shortcut" }
}

function Remove-FixtureInstall {
    if ((Test-Path -LiteralPath $reg) -and (Test-Path -LiteralPath $uninstall) -and
        (Get-ItemProperty -LiteralPath $reg).InstallLocation.TrimEnd('\') -eq $dir) {
        Invoke-Quiet $uninstall '/VERYSILENT /SUPPRESSMSGBOXES /NORESTART'
        for ($i=0; $i -lt 80 -and (Test-Path -LiteralPath $uninstall); $i++) { Start-Sleep -Milliseconds 125 }
    }
    if ((Test-Path -LiteralPath $reg) -or (Test-Path -LiteralPath $uninstall) -or
        (Test-Path -LiteralPath $exe) -or (Test-Path -Path "$dir\test-shell\*\LumaBrowse.lnk")) {
        throw 'Uninstall incomplete'
    }
}
$previous = $env:LUMA_INSTALL_TEST
try {
    $env:LUMA_INSTALL_TEST = '1'
    New-Item -ItemType Directory -Path $root | Out-Null
    $argsBase = '/CURRENTUSER /VERYSILENT /SUPPRESSMSGBOXES /NORESTART /DIR="' + $dir + '"'
    $first = if ($PreviousSetup) { (Resolve-Path -LiteralPath $PreviousSetup).Path } else { $setup }
    Invoke-Quiet $first "$argsBase /LANG=zhCN"
    $before = (Get-Item -LiteralPath $exe).VersionInfo.ProductVersion
    Test-Registration $before
    Test-Shortcut desktop
    Test-Shortcut group
    $sentinel = Join-Path $dir 'unowned-user-data.txt'
    Set-Content -LiteralPath $sentinel -Value 'keep'
    Write-Host "PASS default tasks, menu, desktop, AppUserModelID, HKCU ($before)"

    # Run the shipped post-exit transaction against the actual portable payload.
    Expand-Archive -LiteralPath "$base.zip" -DestinationPath $root
    $payload = Join-Path $root $name
    $digest = (Get-FileHash -LiteralPath "$payload\SHA256SUMS.txt").Hash
    $helper = Join-Path $root 'apply.ps1'
    Copy-Item -LiteralPath "$project\src-tauri\src\updater\apply.ps1" -Destination $helper
    $swap = '-NoProfile -NonInteractive -ExecutionPolicy Bypass -File "' + $helper + '" -ParentPid 2147483647 -StagedDir "' + $payload + '" -ExpectedManifest ' + $digest + ' -OldVersion ' + $before + ' -Relaunch 0 -InstallDir "'
    $portable = Join-Path $root 'Standalone'
    New-Item -ItemType Directory -Path $portable | Out-Null
    Invoke-Quiet powershell.exe ($swap + $portable + '"')
    Test-Registration $before
    Invoke-Quiet powershell.exe ($swap + $dir + '"')
    Test-Registration $version
    if ((Get-FileHash $exe).Hash -ne (Get-FileHash "$payload\LumaBrowse.exe").Hash) { throw 'Swap failed' }
    Write-Host 'PASS portable isolation and installed DisplayVersion refresh'

    Invoke-Quiet $setup "$argsBase /LANG=english"
    Test-Registration $version
    Test-Shortcut desktop
    Test-Shortcut group
    Remove-FixtureInstall
    if ((Get-Content -LiteralPath $sentinel) -ne 'keep') { throw 'Unowned data lost' }
    Write-Host 'PASS upgrade, shortcut retention and non-destructive uninstall'

    Invoke-Quiet $setup ($argsBase + ' /TASKS="" /LANG=zhCN')
    Test-Registration $version
    Test-Shortcut group
    if (Test-Path -LiteralPath "$dir\test-shell\desktop\LumaBrowse.lnk") { throw 'Desktop task was not disabled' }
    Remove-FixtureInstall
    Write-Host 'PASS silent /TASKS="" and uninstall'
} finally {
    try {
        Remove-FixtureInstall
        if (((Get-LiveLinks) -join ',') -ne $originalLinks) { throw 'Live shortcuts changed' }
        if ((Split-Path -Parent ([IO.Path]::GetFullPath($root))).TrimEnd('\') -ne $temp.TrimEnd('\') -or
            (Split-Path -Leaf $root) -notmatch '^LumaSetup-[0-9a-f]{32}$') { throw 'Unsafe fixture path' }
        if (Test-Path -LiteralPath $root) { Remove-Item -LiteralPath $root -Recurse -Force }
    } finally {
        $env:LUMA_INSTALL_TEST = $previous
        $watcher.StandardInput.WriteLine('stop')
        $events = $watcher.StandardOutput.ReadToEnd()
        [void]$watcher.WaitForExit(5000)
        $count = 0
        foreach ($line in ($events -split '\r?\n')) {
            if ($line -match '^(\d+) (\d+)$' -and
                ($tracked.Contains([int]$Matches[1]) -or $tracked.Contains([int]$Matches[2]))) { $count++ }
        }
        Write-Host "Observed foreground activations: $count"
        if ($count) { throw 'Unexpected foreground activation' }
    }
}
