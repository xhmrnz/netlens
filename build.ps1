# Builds the NetLens release into dist\NetLens.exe
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
$env:Path = "$env:USERPROFILE\.cargo\bin;$env:Path"
if (-not (Get-Command windres -ErrorAction SilentlyContinue)) {
    $gcc = Get-ChildItem "$env:LOCALAPPDATA\Microsoft\WinGet\Packages\BrechtSanders.WinLibs*\mingw64\bin" -Directory -ErrorAction SilentlyContinue | Select-Object -First 1
    if (-not $gcc) { throw 'C compiler not found. Run: winget install BrechtSanders.WinLibs.POSIX.UCRT' }
    $env:Path = "$($gcc.FullName);$env:Path"
}
cargo test
if ($LASTEXITCODE) { throw 'Tests failed' }
# Hide folder paths so your Windows user name is not stored inside the executable.
$env:CARGO_ENCODED_RUSTFLAGS = @("--remap-path-prefix=$env:USERPROFILE=~", "--remap-path-prefix=$PSScriptRoot=netlens") -join [char]0x1f
cargo build --release
if ($LASTEXITCODE) { throw 'Build failed' }
New-Item -ItemType Directory -Force dist | Out-Null
Remove-Item dist\NetLens.old*.exe -Force -ErrorAction SilentlyContinue
try { Copy-Item target\release\netlens.exe dist\NetLens.exe -Force }
catch {
    # NetLens is running. Windows lets a running file be renamed, so the open window is not disturbed.
    Rename-Item dist\NetLens.exe "NetLens.old$(Get-Date -Format HHmmss).exe"
    Copy-Item target\release\netlens.exe dist\NetLens.exe
    Write-Host 'NetLens is open. Restart it to use the new version.'
}
$env:CARGO_ENCODED_RUSTFLAGS = $null
Get-Item dist\NetLens.exe | Select-Object FullName, Length
