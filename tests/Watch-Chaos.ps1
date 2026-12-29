# Persistent read-only sampler. Keep a process handle open between validation
# and taskkill so Windows cannot recycle a validated PID under the caller.
$ErrorActionPreference = 'Stop'
$manager = Get-Process -Id ([int]$env:LUMA_MANAGER_PID)
if ($manager.Path -ne $env:LUMA_TEST_BINARY) { throw 'Manager path mismatch' }
$null = $manager.Handle
$start = $manager.StartTime
$pinned = $null
$observed = @{}
[Console]::WriteLine('ready')
try {
    while ($null -ne ($line = [Console]::ReadLine())) {
        if ($line -eq 'exited') {
            if (!$pinned -or !$pinned.WaitForExit(12000)) { throw 'Browser exit not observed' }
            [Console]::WriteLine(([DateTimeOffset]$pinned.ExitTime).ToUnixTimeMilliseconds())
            continue
        }
        if ($pinned) { $pinned.Dispose(); $pinned = $null }
        if ($line -eq 'stop') { break }
        $request = ConvertFrom-Json -InputObject $line
        if ($request.kill) {
            $target = [int]$request.kill
            if ($target -le 0 -or $manager.HasExited) { throw 'Invalid ownership' }
            $pinned = Get-Process -Id $target
            $null = $pinned.Handle
            $child = Get-CimInstance Win32_Process -Filter "ProcessId=$target"
            $profile = Join-Path $env:LUMA_DATA_DIR ("sessions\" + [int]$request.profile)
            $pattern = '--user-data-dir="?' + [regex]::Escape($profile) + '(?=["\s]|$)'
            if ($pinned.HasExited -or $child.ParentProcessId -ne $manager.Id -or
                $child.Name -notmatch '^(chrome|msedge|brave|chromium)\.exe$' -or
                $child.CommandLine -notmatch $pattern -or $child.CommandLine -match '--type=') {
                throw 'Refusing to target a process outside this test profile'
            }
        }
        $children = @{}
        $tree = Get-CimInstance Win32_Process -Property ProcessId,ParentProcessId,CreationDate
        $born = @{}
        foreach ($item in $tree) {
            if ($item.CreationDate -lt $start) { continue }
            $born[[int]$item.ProcessId] = $item.CreationDate
            $parent = [int]$item.ParentProcessId
            if (!$children.ContainsKey($parent)) { $children[$parent] = @() }
            $children[$parent] += [int]$item.ProcessId
        }
        $queue = New-Object 'System.Collections.Generic.Queue[int]'
        $queue.Enqueue($manager.Id)
        foreach ($id in $request.roots) {
            # Exited browser roots can leave a child behind between samples.
            if (!$born.ContainsKey([int]$id)) { $queue.Enqueue([int]$id) }
        }
        foreach ($id in $observed.Keys) {
            if (!$born.ContainsKey($id) -or $observed[$id] -eq $born[$id]) { $queue.Enqueue($id) }
        }
        $found = @{}
        while ($queue.Count -gt 0) {
            $parent = $queue.Dequeue()
            foreach ($id in $children[$parent]) {
                if (!$found.ContainsKey($id)) { $found[$id] = $true; $queue.Enqueue($id) }
            }
        }
        # Include surviving roots with a dead parent, also after manager exit.
        $live = @{}
        foreach ($id in $born.Keys) {
            if ($found.ContainsKey($id) -or $observed[$id] -eq $born[$id]) {
                $observed[$id] = $born[$id]
                $live[$id] = $true
            }
        }
        $handles = if (!$manager.HasExited) { (Get-Process -Id $manager.Id).HandleCount } else { 0 }
        $result = @{ handles = $handles; children = @($live.Keys); pinned = [int]$request.kill }
        [Console]::WriteLine((ConvertTo-Json -Compress -InputObject $result))
    }
} finally {
    if ($pinned) { $pinned.Dispose() }
    $manager.Dispose()
}
