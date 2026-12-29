# Observe EVENT_SYSTEM_FOREGROUND before the first spawn. The fixture matches only
# its disposable child PIDs, including previous processes in recovery tests.
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Windows.Forms
Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
public static class Foreground {
    delegate void Callback(IntPtr hook, uint ev, IntPtr hwnd, int obj, int child, uint thread, uint time);
    [DllImport("user32.dll")] static extern IntPtr SetWinEventHook(uint min, uint max, IntPtr module,
        Callback cb, uint pid, uint thread, uint flags);
    [DllImport("user32.dll")] static extern bool UnhookWinEvent(IntPtr hook);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
    [DllImport("user32.dll")] static extern IntPtr GetAncestor(IntPtr hwnd, uint flags);
    static readonly Callback handler = OnChange;
    static void OnChange(IntPtr hook, uint ev, IntPtr hwnd, int obj, int child, uint thread, uint time) {
        uint pid;
        uint owner;
        GetWindowThreadProcessId(hwnd, out pid);
        GetWindowThreadProcessId(GetAncestor(hwnd, 3), out owner);
        Console.WriteLine(pid + " " + owner);
    }
    public static IntPtr Start() { return SetWinEventHook(3, 3, IntPtr.Zero, handler, 0, 0, 0); }
    public static bool Stop(IntPtr hook) { return UnhookWinEvent(hook); }
    public static System.Threading.Tasks.Task<string> WaitForStop() {
        return System.Threading.Tasks.Task.Run(() => Console.ReadLine());
    }
}
"@
$hook = [Foreground]::Start()
if (!$hook) { throw 'Could not observe foreground changes' }
try {
    $stop = [Foreground]::WaitForStop()
    [Console]::WriteLine('ready')
    while (!$stop.IsCompleted) {
        [System.Windows.Forms.Application]::DoEvents()
        Start-Sleep -Milliseconds 20
    }
    [System.Windows.Forms.Application]::DoEvents()
    if ($stop.GetAwaiter().GetResult() -cne 'stop') { throw 'Foreground watcher lost its control pipe' }
} finally {
    if (![Foreground]::Stop($hook)) { throw 'Could not stop foreground hook' }
}
# A clean end marker distinguishes an empty event stream from a truncated one.
[Console]::WriteLine('stopped')
