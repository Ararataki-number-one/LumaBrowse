import { execFileSync } from 'node:child_process';
export function assertMinimized(pid, restore = false) {
  const script = `
Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
public static class WindowState {
  public delegate bool Visit(IntPtr h, IntPtr param);
  [DllImport("user32.dll")] static extern bool EnumWindows(Visit visit, IntPtr param);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll")] static extern bool IsIconic(IntPtr h);
  [DllImport("user32.dll")] static extern bool ShowWindowAsync(IntPtr h, int cmd);
  public static bool Minimized(uint pid, bool restore) {
    bool found=false;
    EnumWindows(delegate(IntPtr h,IntPtr p){
      uint owner; GetWindowThreadProcessId(h,out owner);
      if(owner==pid && IsIconic(h)){
        found=true;
        if(restore) {
          ShowWindowAsync(h,4); // SW_SHOWNOACTIVATE
          for(int i=0;i<100 && IsIconic(h);i++) System.Threading.Thread.Sleep(30);
          if(IsIconic(h)) throw new InvalidOperationException("Manager did not restore");
        }
      }
      return !found;
    },IntPtr.Zero);
    return found;
  }
}
"@
if(![WindowState]::Minimized(${pid},${restore ? '$true' : '$false'})){throw "Manager not minimized"}
`;
  execFileSync('powershell.exe', ['-NoProfile', '-NonInteractive', '-Command', script], {
    windowsHide: true,
    timeout: 30000,
  });
}
