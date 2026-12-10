param([int]$Cycles = 30, [int]$DelayMs = 100)
$ErrorActionPreference = "Stop"
$exe = Join-Path $PSScriptRoot "..\target\release\file-rexplorer.exe" | Resolve-Path
$deskName = "RexplorerStress"

Add-Type @"
using System; using System.Text; using System.Runtime.InteropServices; using System.Collections.Generic;
public static class HD {
  [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
  public struct SI { public int cb; public string r; public string desk; public string title; public int x, y, w, h, cx, cy, fill, flags; public short show, r2; public IntPtr r3, i, o, e; }
  [StructLayout(LayoutKind.Sequential)]
  public struct PI { public IntPtr hProcess, hThread; public int pid, tid; }
  public delegate bool EnumProc(IntPtr h, IntPtr l);
  [DllImport("user32.dll", CharSet = CharSet.Unicode, SetLastError = true)] public static extern IntPtr CreateDesktop(string n, IntPtr d, IntPtr m, int f, uint a, IntPtr s);
  [DllImport("user32.dll")] public static extern bool CloseDesktop(IntPtr h);
  [DllImport("user32.dll")] public static extern bool EnumDesktopWindows(IntPtr d, EnumProc cb, IntPtr l);
  [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc cb, IntPtr l);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int GetClassName(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)] public static extern bool CreateProcess(string app, StringBuilder cmd, IntPtr pa, IntPtr ta, bool inh, uint flags, IntPtr env, string cwd, ref SI si, out PI pi);
  [DllImport("kernel32.dll")] public static extern bool CloseHandle(IntPtr h);

  public static int Start(string desk, string cmd) {
    var si = new SI(); si.cb = Marshal.SizeOf(si); si.desk = desk;
    PI pi;
    if (!CreateProcess(null, new StringBuilder(cmd), IntPtr.Zero, IntPtr.Zero, false, 0, IntPtr.Zero, null, ref si, out pi))
      throw new Exception("CreateProcess failed: " + Marshal.GetLastWin32Error());
    CloseHandle(pi.hThread); CloseHandle(pi.hProcess);
    return pi.pid;
  }
  static bool Match(IntPtr h, uint pid) {
    uint p; GetWindowThreadProcessId(h, out p);
    if (p != pid || !IsWindowVisible(h)) return false;
    var c = new StringBuilder(64); GetClassName(h, c, 64);
    return c.ToString() == "Zed::Window";
  }
  public static List<IntPtr> OnDesktop(IntPtr desk, uint pid) {
    var r = new List<IntPtr>();
    EnumDesktopWindows(desk, (h, l) => { if (Match(h, pid)) r.Add(h); return true; }, IntPtr.Zero);
    return r;
  }
  public static int OnUserDesktop(uint pid) {
    int n = 0;
    EnumWindows((h, l) => { if (Match(h, pid)) n++; return true; }, IntPtr.Zero);
    return n;
  }
}
"@

$desk = [HD]::CreateDesktop($deskName, [IntPtr]::Zero, [IntPtr]::Zero, 0, 0x10000000, [IntPtr]::Zero)
if ($desk -eq [IntPtr]::Zero) { throw "CreateDesktop failed" }

$env:FILE_REXPLORER_INSTANCE = "stress"

function Wait-Count([uint32]$procId, [int]$want, [int]$timeoutMs) {
  $sw = [Diagnostics.Stopwatch]::StartNew()
  while ($sw.ElapsedMilliseconds -lt $timeoutMs) {
    if ([HD]::OnDesktop($desk, $procId).Count -ge $want) { return $sw.ElapsedMilliseconds }
    Start-Sleep -Milliseconds 20
  }
  return -1
}

# Each cycle: open a window -> a 2nd launch opens a 2nd window in the same process and exits -> close all -> process exits.
$folders = "C:\Windows", "C:\Windows\System32", "C:\Users"
$fail = 0; $leaked = 0; $appPid = 0
try {
  for ($i = 1; $i -le $Cycles; $i++) {
    $appPid = [HD]::Start($deskName, "`"$exe`" --open `"$($folders[$i % 3])`"")
    $t = Wait-Count $appPid 1 6000
    if ($t -lt 0) { "cycle $i : FAILED to open"; $fail++; break }
    $second = [HD]::Start($deskName, "`"$exe`" --open `"$($folders[($i + 1) % 3])`"")
    $t2 = Wait-Count $appPid 2 4000
    if ($t2 -lt 0) { "cycle $i : 2nd window did not open in the same process"; $fail++; break }
    Start-Sleep -Milliseconds 300
    if (Get-Process -Id $second -ErrorAction SilentlyContinue) { "cycle $i : 2nd launch did not exit"; $fail++; break }
    $leaked += [HD]::OnUserDesktop($appPid)
    Start-Sleep -Milliseconds $DelayMs
    foreach ($h in [HD]::OnDesktop($desk, $appPid)) { [void][HD]::PostMessage($h, 0x0010, [IntPtr]::Zero, [IntPtr]::Zero) }
    $exit = [Diagnostics.Stopwatch]::StartNew()
    while ((Get-Process -Id $appPid -ErrorAction SilentlyContinue) -and $exit.ElapsedMilliseconds -lt 4000) { Start-Sleep -Milliseconds 20 }
    if (Get-Process -Id $appPid -ErrorAction SilentlyContinue) { "cycle $i : process did not exit after closing all windows"; $fail++; break }
    "cycle $i ok (open ${t}ms, 2nd window ${t2}ms, exit $($exit.ElapsedMilliseconds)ms)"
    $appPid = 0
  }
} finally {
  if ($appPid) { taskkill /F /PID $appPid /T 2>$null | Out-Null }
  Start-Sleep -Milliseconds 300
  [void][HD]::CloseDesktop($desk)
  Remove-Item -Path "HKCU:\Software\File Rexplorer_stress" -Recurse -ErrorAction SilentlyContinue
}
"RESULT: fail=$fail leaked_to_user_desktop=$leaked"
