# W130: second-window show on WARP. Run in the rune repo root, checked out at the commit under test.
# Put observe.cs next to this script. Usage: .\run.ps1 -Out C:\w130\<label> [-Runs 2]
param([Parameter(Mandatory)][string]$Out, [int]$Runs = 2, [string[]]$Only = @())
$ErrorActionPreference = 'Stop'
$Only = @($Only | ForEach-Object { $_ -split ',' } | Where-Object { $_ })
New-Item -ItemType Directory -Force $Out | Out-Null
Add-Type -Path "$PSScriptRoot\observe.cs" -ReferencedAssemblies System.Drawing
git rev-parse HEAD | Out-File "$Out\commit.txt"
cargo build -p lab
$exe = (Resolve-Path target\debug\lab.exe).Path
$modes = @(
  @{ name = 'default';      env = @{};                                             secs = 12; resize = 0 },
  @{ name = 'default-rsz';  env = @{};                                             secs = 12; resize = 4.5 },
  @{ name = 'gpufirst';     env = @{ RUNE_CPU_FIRST = '0' };                       secs = 14; resize = 0 },
  @{ name = 'gpufirst-rsz'; env = @{ RUNE_CPU_FIRST = '0' };                       secs = 14; resize = 4.5 },
  @{ name = 'reshow';       env = @{ LAB_RESHOW_AT = '15' };                       secs = 20; resize = 0 },
  @{ name = 'reshow-gpu';   env = @{ RUNE_CPU_FIRST = '0'; LAB_RESHOW_AT = '15' }; secs = 20; resize = 0 },
  @{ name = 'reopen';       env = @{ LAB_REOPEN_AT = '15' };                       secs = 20; resize = 0 }
)
foreach ($r in 1..$Runs) { foreach ($m in $modes) {
  if ($Only.Count -gt 0 -and $Only -notcontains $m.name) { continue }
  $tag = "$($m.name)-$r"
  Get-ChildItem env: | Where-Object { $_.Name -match '^(RUNE_|WGPU_|LAB_)' } | ForEach-Object { Remove-Item "env:$($_.Name)" }
  $env:RUNE_CLOAK_LOG = '1'; $env:LAB_TIMINGS = '1'; $env:LAB_SECOND = 'glow'
  foreach ($k in $m.env.Keys) { Set-Item "env:$k" $m.env[$k] }
  $p = Start-Process $exe -ArgumentList '--scene','lens-frost' -PassThru -RedirectStandardError "$Out\stderr-$tag.txt" -RedirectStandardOutput "$Out\stdout-$tag.txt"
  [W130Observer]::Run($p.Id, $m.secs, $m.resize, "$Out\obs-$tag.txt")
  Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue
  Start-Sleep 3
}}
Compress-Archive -Force "$Out\*" "$Out.zip"
"done: $Out.zip"
