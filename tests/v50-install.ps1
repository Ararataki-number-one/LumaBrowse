# Called solely by e2e-v50-upgrade-drill.mjs, which starts the foreground hook
# before both the loader and its transient Inno worker.
[CmdletBinding()]
param([Parameter(Mandatory)][ValidateSet('legacy','upgrade','uninstall')][string] $Phase)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..\v50.tmp\install-test')).Path
$work = (Get-Location).Path
$dir = Join-Path $work 'Test Install'
if ((Split-Path -Parent $work) -ne $root -or (Split-Path -Leaf $work) -notmatch '^qa-[a-zA-Z0-9_-]{6}$' -or
    $env:TEMP -ne $work -or $env:TMP -ne $work -or $env:LUMA_BACKGROUND_TEST -ne '1') {
    throw 'Invalid installer workspace'
}
foreach ($folder in $root,$work,$dir) {
    if ((Test-Path -LiteralPath $folder) -and
        ((Get-Item -LiteralPath $folder).Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw 'Refusing redirected installation'
    }
}

$env:LUMA_INSTALL_TEST = '1'
$env:LUMA_INSTALL_DRILL = '1'
$env:LUMA_INSTALL_TARGET = $dir
$log = Join-Path $work "$Phase.log"
$options = '/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /LOG="' + $log + '"'
if ($Phase -eq 'uninstall') {
    $file = Join-Path $dir 'unins000.exe'
} else {
    $file = Join-Path $work "$Phase.exe"
    $options += ' /CURRENTUSER /NOCLOSEAPPLICATIONS /NORESTARTAPPLICATIONS /LANG=zhCN /DIR="' + $dir + '"'
}
if ((Get-Item -LiteralPath $file).Attributes -band [IO.FileAttributes]::ReparsePoint) {
    throw 'Invalid setup path'
}
$process = Start-Process -FilePath $file -ArgumentList $options -WindowStyle Hidden -PassThru
$ids = New-Object 'System.Collections.Generic.HashSet[int]'
[void]$ids.Add($process.Id)
$limit = (Get-Date).AddMinutes(3)
while (!$process.WaitForExit(60)) {
    if ((Get-Date) -gt $limit) { throw 'Inno timeout' }
    foreach ($child in Get-CimInstance Win32_Process -Filter "ParentProcessId=$($process.Id)") {
        [void]$ids.Add($child.ProcessId)
    }
}
foreach ($processId in $ids) { Write-Output "tracked=$processId" }
if ($process.ExitCode -ne 0) { throw "Inno exit code $($process.ExitCode)" }
if ($Phase -eq 'uninstall') {
    for ($i=0; $i -lt 80 -and (Test-Path -LiteralPath $file); $i++) { Start-Sleep -Milliseconds 125 }
    if (Test-Path -LiteralPath $file) { throw 'Uninstaller remained' }
} else {
    if ($ids.Count -lt 2) { throw 'Did not observe the setup worker' }
    $trace = Get-Content -LiteralPath $log -Raw
    if ($trace -match 'Creating uninstall (registry )?key|Uninstall\\dev\.lumabrowse\.desktop_is1') {
        throw 'Unexpected uninstall registration'
    }
    $exe = Join-Path $dir 'LumaBrowse.exe'
    foreach ($kind in 'desktop','group') {
        $links = @(Get-ChildItem -LiteralPath (Join-Path $dir "test-shell\$kind") -Filter '*.lnk')
        if ($links.Count -ne 1) { throw "Missing isolated $kind shortcut" }
        $link = (New-Object -ComObject WScript.Shell).CreateShortcut($links[0].FullName)
        if ($link.TargetPath -ne $exe -or $link.WorkingDirectory -ne $dir -or $link.IconLocation -notlike "*$exe*") {
            throw "Unexpected $kind shortcut"
        }
    }
    Write-Output ('installed=' + (Get-Item -LiteralPath $exe).VersionInfo.ProductVersion)
}
