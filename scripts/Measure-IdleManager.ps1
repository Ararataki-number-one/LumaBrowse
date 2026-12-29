[CmdletBinding()]
param(
    [Parameter(Mandatory)][int] $ManagerPid,
    [Parameter(Mandatory)][string] $ExePath
)
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
# Only inspect the specific test process and its WebView2 children. Do not
# count the profile browser, other WebViews or the interactive installation.
$root = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
$exe = (Resolve-Path -LiteralPath $ExePath).Path
if (!$exe.StartsWith("$root\artifacts\", [StringComparison]::OrdinalIgnoreCase) -or
    (Split-Path -Leaf $exe) -ine 'LumaBrowse.exe' -or $env:LUMA_TEST_BACKGROUND -ne '1') {
    throw 'Refusing an unisolated CPU sample'
}
$manager = Get-Process -Id $ManagerPid
if ($manager.Path -ne $exe -or $manager.HasExited) { throw 'Wrong test process' }
function Get-ManagerTree {
    $result = @{}
    $result[$ManagerPid] = 'main'
    $parents = @($ManagerPid)
    while ($parents.Count -gt 0) {
        $filter = "Name='msedgewebview2.exe' AND (" + (($parents | ForEach-Object { "ParentProcessId=$_" }) -join ' OR ') + ')'
        $children = @(Get-CimInstance -ClassName Win32_Process -Filter $filter -Property ProcessId,CommandLine,CreationDate)
        $parents = @()
        foreach ($child in $children) {
            $childId = [int]$child.ProcessId
            if ($result.ContainsKey($childId) -or $child.CreationDate -lt $manager.StartTime.AddSeconds(-1)) {continue}
            # Do not log or serialize the command line.
            if ($child.CommandLine -match '(^|\s)--force[_-]low[_-]power[_-]gpu(\s|$)') {
                throw 'Unexpected forced adapter on Manager WebView2'
            }
            $role = switch -Regex ($child.CommandLine) {
                '--type=gpu-process' { 'gpu'; break }
                '--type=renderer' { 'renderer'; break }
                '--utility-sub-type=network\.' { 'network'; break }
                '--type=' { 'utility'; break }
                default { 'browser' }
            }
            $result[$childId] = $role
            $parents += $childId
        }
        if ($result.Count -gt 100) { throw 'Unexpected WebView2 tree size' }
    }
    if ($result.Values -notcontains 'gpu' -or $result.Values -notcontains 'renderer') {
        throw 'Missing WebView2 GPU or renderer process'
    }
    return $result
}
function Read-GpuTimes([int[]] $Ids) {
    $filter = ($Ids | ForEach-Object { "Name LIKE 'pid_$_" + "_%'" }) -join ' OR '
    $raw = Get-CimInstance -ClassName Win32_PerfRawData_GPUPerformanceCounters_GPUEngine -Filter $filter -Property Name,RunningTime,Timestamp_Sys100NS
    $result = @{}
    foreach ($item in $raw) {
        if ($item.Name -match '^pid_(\d+)_luid_0x([0-9a-f]+)_0x([0-9a-f]+)_phys_\d+_eng_\d+_engtype_(3D|Copy)$' -and
            $Ids -contains [int]$Matches[1]) {
            $key = $Matches[2].PadLeft(8,'0') + $Matches[3].PadLeft(8,'0')
            $result[$item.Name] = @{
                Adapter=$key; Type=$Matches[4]; Running=[long]$item.RunningTime; Stamp=[long]$item.Timestamp_Sys100NS
            }
        }
    }
    return $result
}
$tree = Get-ManagerTree
$ids = [int[]]@($tree.Keys)
$children = @($ids | ForEach-Object { Get-Process -Id $_ })
$adapters = @{}
Get-ItemProperty -Path 'HKLM:\SOFTWARE\Microsoft\DirectX\*' -ErrorAction SilentlyContinue | ForEach-Object {
    if ($_.AdapterLuid -and $_.Description) { $adapters['{0:x16}' -f $_.AdapterLuid] = $_.Description }
}
$gpuStart = $null
try { $gpuStart = Read-GpuTimes $ids } catch { $gpuStart = $null }
$startTicks = @{}
foreach ($p in $children) { $p.Refresh(); $startTicks[$p.Id] = $p.TotalProcessorTime.Ticks }
$timer = [Diagnostics.Stopwatch]::StartNew()
Start-Sleep -Milliseconds 4000
$endTicks = @{}
foreach ($p in $children) {
    $p.Refresh()
    if ($p.HasExited) { throw 'Manager tree changed during CPU interval' }
    $endTicks[$p.Id] = $p.TotalProcessorTime.Ticks
}
$elapsed = $timer.Elapsed.TotalSeconds
$gpu = @()
if ($gpuStart -and $gpuStart.Count) {
    $groups = @{}
    $gpuEnd = Read-GpuTimes $ids
    foreach ($key in $gpuStart.Keys) {
        $a = $gpuStart[$key]
        $b = $gpuEnd[$key]
        if (!$b -or $b.Stamp -le $a.Stamp -or $b.Running -lt $a.Running) { continue }
        $name = $adapters[$a.Adapter]
        if (!$name) { $name = 'luid-' + $a.Adapter }
        $label = "$name $($a.Type)"
        if (!$groups.ContainsKey($label)) {
            $groups[$label] = @{ adapter=$name; engine=$a.Type; percent=0.0; counters=0; spanMs=0.0 }
        }
        $group = $groups[$label]
        $group.percent += 100.0 * ($b.Running - $a.Running) / ($b.Stamp - $a.Stamp)
        $group.spanMs = [Math]::Round(($b.Stamp - $a.Stamp) / 1e4, 1)
        $group.counters++
    }
    foreach ($key in @($groups.Keys | Sort-Object)) {
        $groups[$key].percent = [Math]::Round($groups[$key].percent, 3)
        $gpu += $groups[$key]
    }
}
$after = Get-ManagerTree
if (@(Compare-Object -ReferenceObject $ids -DifferenceObject ([int[]]@($after.Keys))).Count) {
    throw 'Manager or WebView2 processes changed during idle sample'
}
$cpu = 0L
$items = foreach ($p in $children) {
    $ticks = $endTicks[$p.Id] - $startTicks[$p.Id]
    if ($ticks -lt 0) { throw 'Invalid processor time' }
    $cpu += $ticks
    [pscustomobject]@{pid=$p.Id; role=$tree[$p.Id]; cpuMs=$ticks/1e4; cpuPct=[Math]::Round($ticks / 1e5 / $elapsed, 3)}
    $p.Dispose()
}
$manager.Dispose()
[pscustomobject]@{
    cpuPct=[Math]::Round($cpu / 1e5 / $elapsed, 4)
    cpuMs=$cpu/1e4
    elapsedMs=[Math]::Round($elapsed * 1000, 2)
    processes=@($items | Sort-Object role)
    gpu=$gpu
} | ConvertTo-Json -Depth 6 -Compress
