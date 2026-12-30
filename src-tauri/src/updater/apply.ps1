param(
 [Parameter(Mandatory=$true)][int]$ParentPid,
 [Parameter(Mandatory=$true)][string]$InstallDir,
 [Parameter(Mandatory=$true)][string]$StagedDir,
 [Parameter(Mandatory=$true)][string]$OldVersion,
 [Parameter(Mandatory=$true)][string]$ExpectedManifest,
 [Parameter(Mandatory=$true)][string]$Relaunch
)
$ErrorActionPreference = 'Stop'
for ($i = 0; $i -lt 120; $i++) {
 if (-not (Get-Process -Id $ParentPid -ErrorAction SilentlyContinue)) { break }
 Start-Sleep -Milliseconds 250
}
if (Get-Process -Id $ParentPid -ErrorAction SilentlyContinue) { exit 3 }
$stagedRoot = [IO.Path]::GetFullPath($StagedDir).TrimEnd('\')
$installRoot = [IO.Path]::GetFullPath($InstallDir).TrimEnd('\')
$rows = New-Object System.Collections.ArrayList
$backups = New-Object System.Collections.ArrayList
$placed = New-Object System.Collections.ArrayList
function Assert-Physical([string]$file) {
 if (([IO.File]::GetAttributes($file) -band [IO.FileAttributes]::ReparsePoint) -ne 0) { throw 'Link rejected' }
}
function Read-Digest([string]$file) {
 Assert-Physical $file
 $sha=[System.Security.Cryptography.SHA256]::Create()
 try {
  $s=[IO.File]::OpenRead($file)
  try { [BitConverter]::ToString($sha.ComputeHash($s)).Replace('-','') }
  finally { $s.Dispose() }
 } finally { $sha.Dispose() }
}
$journal=Join-Path $PSScriptRoot 'install-transaction.json'
$marker=Join-Path $PSScriptRoot 'last-install-status.txt'
function Save-Transaction([string]$status) {
 $files=@(foreach($row in $rows){@{path=$row.Rel;oldSha256=$row.Old;newSha256=$row.Hash;state=$row.State}})
 $bytes=[Text.Encoding]::UTF8.GetBytes((@{status=$status;files=$files}|ConvertTo-Json -Depth 5 -Compress))
 $temp=$journal+'.'+[guid]::NewGuid().ToString('N')
 $s=[IO.File]::Open($temp,'CreateNew','Write','None')
 try{$s.Write($bytes,0,$bytes.Length);$s.Flush($true)}finally{$s.Dispose()}
 if([IO.File]::Exists($journal)){[IO.File]::Replace($temp,$journal,$temp+".prev");[IO.File]::Delete($temp+".prev")}else{[IO.File]::Move($temp,$journal)}
}
if([IO.File]::Exists($journal)){
 Assert-Physical $journal
 if ((Get-Item -LiteralPath $journal -Force).Length -gt 8MB) { throw 'Oversized transaction' }
 $last=[IO.File]::ReadAllText($journal)|ConvertFrom-Json
 if($last.status -notin @('installed','rolled_back')){
  # Interrupted helpers never authorize a new swap until every original
  # is independently verified. A manual recovery can unblock the next run.
  $verified=$last.files.Count -gt 0
  foreach($file in $last.files){
   try{
    $target=[IO.Path]::GetFullPath((Join-Path $installRoot $file.path))
    if(!$target.StartsWith(($installRoot+'\'),[StringComparison]::OrdinalIgnoreCase)){throw 'Invalid path'}
    if($file.oldSha256){if((Read-Digest $target) -ne $file.oldSha256){$verified=$false}}
    elseif(Test-Path -LiteralPath $target){$verified=$false}
   }catch{$verified=$false}
  }
  if(!$verified){[IO.File]::WriteAllText($marker,'recovery_required');exit 4}
 }
}
$prepared=$false
try {
 Assert-Physical $stagedRoot
 Assert-Physical $installRoot
 $sums = Join-Path $stagedRoot 'SHA256SUMS.txt'
 Assert-Physical $sums
 if ((Get-Item -LiteralPath $sums -Force).Length -gt 512KB) { throw 'Oversized manifest' }
 if ((Read-Digest $sums) -ne $ExpectedManifest) { throw 'Manifest mismatch' }
 $expected = @{'SHA256SUMS.txt'=$ExpectedManifest}
 foreach($line in [IO.File]::ReadAllLines($sums)) {
  if (!$line.Trim()) { continue }
  if ($line -notmatch '^([a-fA-F0-9]{64})\s+\*?(.+)$') { throw 'Invalid checksum' }
  $rel = $Matches[2].Replace('/','\')
  $hash = $Matches[1]
  if ($expected.ContainsKey($rel) -or [IO.Path]::IsPathRooted($rel) -or $rel.Contains(':') -or ($rel -split '\\') -contains '..') { throw 'Invalid path' }
  $expected[$rel]=$hash
 }
 if ((Read-Digest $sums) -ne $ExpectedManifest) { throw 'Manifest changed' }
 $files = @(Get-ChildItem -LiteralPath $stagedRoot -Force -Recurse)
 $count = 0
 foreach($f in $files){
  Assert-Physical $f.FullName
  if ($f.PSIsContainer) { continue }
  $count++
  $rel = $f.FullName.Substring($stagedRoot.Length+1)
  if (!$expected.ContainsKey($rel) -or (Read-Digest $f.FullName) -ne $expected[$rel]) { throw 'Unlisted or altered file' }
  $dest = [IO.Path]::GetFullPath((Join-Path $installRoot $rel))
  if (!$dest.StartsWith(($installRoot+'\'),[StringComparison]::OrdinalIgnoreCase)) { throw 'Invalid path' }
  $cursor = $dest
  while($cursor.Length -gt $installRoot.Length){
   if (Test-Path -LiteralPath $cursor) { Assert-Physical $cursor }
   $cursor = [IO.Path]::GetDirectoryName($cursor)
  }
  if ((Test-Path -LiteralPath "$dest.old") -or (Test-Path -LiteralPath $dest -PathType Container)) { throw 'Existing backup or directory' }
  $old=if([IO.File]::Exists($dest)){Read-Digest $dest}else{$null}
  [void]$rows.Add(@{ Rel=$rel;Old=$old;State="prepared"; Src=$f.FullName; Dest=$dest; Temp=($dest+'.'+[guid]::NewGuid().ToString('N')+'.part'); Hash=$expected[$rel] })
 }
 if ($count -ne $expected.Count) { throw 'Missing file' }
 Save-Transaction "prepared"
 $prepared=$true
 foreach ($row in $rows) {
  $dir = [IO.Path]::GetDirectoryName($row.Dest)
  [void][IO.Directory]::CreateDirectory($dir)
  [IO.File]::Copy($row.Src,$row.Temp,$false)
  if ((Read-Digest $row.Temp) -ne $row.Hash) { throw 'Copy checksum mismatch' }
 }
 foreach ($row in $rows) {
  if ([IO.File]::Exists($row.Dest)) {
   [IO.File]::Move($row.Dest,$row.Dest+'.old')
   [void]$backups.Add($row.Dest)
   $row.State="backed_up"; Save-Transaction "applying"
  }
  [IO.File]::Move($row.Temp,$row.Dest)
  [void]$placed.Add($row.Dest)
  $row.State="placed"; Save-Transaction "applying"
 }
 foreach($row in $rows){if ((Read-Digest $row.Dest) -ne $row.Hash){throw 'Post-install checksum mismatch'}}
 Save-Transaction 'installed'
 if ($Relaunch -eq '1') {
  Start-Process -FilePath (Join-Path $installRoot 'LumaBrowse.exe') -WorkingDirectory $installRoot -ArgumentList @('--updated-from',$OldVersion)
 }
} catch {
 $result='recovery_required'
 if ($prepared) {
  foreach($target in $backups){
   try{
    $item=$rows | Where-Object {$_.Dest -eq $target} | Select-Object -First 1
    if((Read-Digest ($target+'.old')) -ne $item.Old){continue}
    if([IO.File]::Exists($target)){
      Assert-Physical $target
      if(!$placed.Contains($target)){continue}
      [IO.File]::Delete($target)
    }
    [IO.File]::Copy($target+'.old',$target,$false)
   }catch{}
  }
  foreach($row in $rows){
   if(!$row.Old -and $placed.Contains($row.Dest)){
    try{if((Read-Digest $row.Dest) -eq $row.Hash){[IO.File]::Delete($row.Dest)}}catch{}
   }
   try{
    $valid=if($row.Old){(Read-Digest $row.Dest) -eq $row.Old}else{!(Test-Path -LiteralPath $row.Dest)}
    $row.State=if($valid){'restored'}else{'recovery_required'}
   }catch{$row.State='recovery_required'}
  }
  if($rows.Count -gt 0 -and !($rows | Where-Object {$_.State -ne 'restored'})){$result='rolled_back'}
  try{Save-Transaction $result}catch{$result='recovery_required'}
  if($result -eq 'rolled_back'){foreach($target in $backups){Remove-Item -LiteralPath ($target+'.old') -Force -ErrorAction SilentlyContinue}}
 }
 [IO.File]::WriteAllText($marker,$result)
 exit 2
} finally {
 foreach ($row in $rows) { Remove-Item -LiteralPath $row.Temp -Force -ErrorAction SilentlyContinue }
}
foreach ($target in $backups) { Remove-Item -LiteralPath ($target+'.old') -Force -ErrorAction SilentlyContinue }
[IO.File]::WriteAllText((Join-Path $PSScriptRoot 'last-install-status.txt'),'installed')

# Update only the matching current-user installation after the verified swap.
# A portable copy must never change a different installation's version.
try {
 $reg = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\dev.lumabrowse.desktop_is1'
 if (Test-Path -LiteralPath $reg) {
  $location = (Get-ItemProperty -LiteralPath $reg -Name InstallLocation).InstallLocation
  if ($location -and [IO.Path]::GetFullPath($location).TrimEnd('\') -eq $installRoot) {
   $exe = Join-Path $installRoot 'LumaBrowse.exe'
   $version = [Diagnostics.FileVersionInfo]::GetVersionInfo($exe).ProductVersion
   if ($version -match '^\d+\.\d+\.\d+(?:[-+][0-9A-Za-z.-]+)?$') {
    Set-ItemProperty -LiteralPath $reg -Name DisplayVersion -Value $version
   }
  }
 }
} catch {
 # Registry metadata is advisory. A committed update must not be rolled back.
 [IO.File]::WriteAllText((Join-Path $PSScriptRoot 'registry-refresh-error.txt'),'DisplayVersion')
}
