# W101: a WARP window whose GPU device is lost; does it draw again, and does the app close?
# Run in the rune repo root, checked out at the commit under test, with probe\w130\observe.cs
# beside probe\w101\run.ps1. Usage: .\probe\w101\run.ps1 -Out C:\w101\<label> [-Runs 3] [-Only a,b]
param([Parameter(Mandatory)][string]$Out, [int]$Runs = 3, [string[]]$Only = @())
$ErrorActionPreference = 'Stop'
$Only = @($Only | ForEach-Object { $_ -split ',' } | Where-Object { $_ })
New-Item -ItemType Directory -Force $Out | Out-Null
Add-Type -Path "$PSScriptRoot\..\w130\observe.cs" -ReferencedAssemblies System.Drawing
Add-Type @'
using System; using System.Runtime.InteropServices; using System.Text;
public static class W101Close {
  delegate bool EnumProc(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc f, IntPtr l);
  [DllImport("user32.dll")] static extern int GetWindowThreadProcessId(IntPtr h, out int pid);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  public static bool Close(int pid, string title) {
    IntPtr found = IntPtr.Zero;
    EnumWindows((h, l) => { int p; GetWindowThreadProcessId(h, out p); if (p != pid) return true;
      var sb = new StringBuilder(256); GetWindowText(h, sb, 256); if (sb.ToString() == title) { found = h; return false; } return true; }, IntPtr.Zero);
    return found != IntPtr.Zero && PostMessage(found, 0x0010, IntPtr.Zero, IntPtr.Zero);
  }
}
'@
git rev-parse HEAD | Out-File "$Out\commit.txt"
cargo build -p lab
$exe = (Resolve-Path target\debug\lab.exe).Path
$modes = @(
  @{ name = 'gpufirst';        env = @{ RUNE_CPU_FIRST = '0' };                                                      secs = 15 },
  @{ name = 'default';         env = @{};                                                                            secs = 15 },
  @{ name = 'gpufirst-lose1';  env = @{ RUNE_CPU_FIRST = '0'; RUNE_LOSE_GPU_AFTER = '10' };                          secs = 30 },
  @{ name = 'default-lose1';   env = @{ RUNE_LOSE_GPU_AFTER = '10' };                                                secs = 30 },
  @{ name = 'gpufirst-lose4';  env = @{ RUNE_CPU_FIRST = '0'; RUNE_LOSE_GPU_AFTER = '10'; RUNE_LOSE_GPU_TIMES = '4' }; secs = 60 }
)
foreach ($r in 1..$Runs) { foreach ($m in $modes) {
  if ($Only.Count -gt 0 -and $Only -notcontains $m.name) { continue }
  $tag = "$($m.name)-$r"
  Get-ChildItem env: | Where-Object { $_.Name -match '^(RUNE_|WGPU_|LAB_)' } | ForEach-Object { Remove-Item "env:$($_.Name)" }
  $env:RUNE_CLOAK_LOG = '1'; $env:LAB_TIMINGS = '1'; $env:LAB_SECOND = 'glow'
  foreach ($k in $m.env.Keys) { Set-Item "env:$k" $m.env[$k] }
  $p = Start-Process $exe -ArgumentList '--scene','lens-frost' -PassThru -RedirectStandardError "$Out\stderr-$tag.txt" -RedirectStandardOutput "$Out\stdout-$tag.txt"
  [W130Observer]::Run($p.Id, $m.secs, 0, "$Out\obs-$tag.txt")
  $sent = Get-Date
  $posted = [W101Close]::Close($p.Id, 'Rune Lab')
  $exited = $p.WaitForExit(15000)
  $ms = [int]((Get-Date) - $sent).TotalMilliseconds
  if (-not $exited) {
    "$tag close posted=$posted exited=NO after 15000 ms (killed)" | Out-File -Append "$Out\close.txt"
    Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue
  } else {
    "$tag close posted=$posted exited=yes after $ms ms code=$($p.ExitCode)" | Out-File -Append "$Out\close.txt"
  }
  Start-Sleep 3
}}
Compress-Archive -Force "$Out\*" "$Out.zip"
"done: $Out.zip"
