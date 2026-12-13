$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $MyInvocation.MyCommand.Path
Set-Location $root

$target = 'x86_64-pc-windows-msvc'
$hook = Join-Path $root "target\$target\release\hook.dll"
$launcher = Join-Path $root "target\$target\release\GTPS-Launcher.exe"

cargo build --release --target $target -p hook
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
if (-not (Test-Path $hook)) { throw "hook DLL not found: $hook" }

$env:TLS_HOOK_DLL = $hook
cargo build --release --target $target -p launcher
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

New-Item -ItemType Directory -Force -Path (Join-Path $root 'dist') | Out-Null
Copy-Item -Force $launcher (Join-Path $root 'dist\GTPS-Launcher.exe')

$exe = Get-Item (Join-Path $root 'dist\GTPS-Launcher.exe')
$dll = Get-Item $hook
"hook.dll : {0:N1} KB" -f ($dll.Length / 1KB)
"GTPS-Launcher.exe : {0:N1} KB" -f ($exe.Length / 1KB)
