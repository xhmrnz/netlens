# Membangun NetLens versi rilis ke dist\NetLens.exe
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
$env:Path = "$env:USERPROFILE\.cargo\bin;$env:Path"
if (-not (Get-Command windres -ErrorAction SilentlyContinue)) {
    $gcc = Get-ChildItem "$env:LOCALAPPDATA\Microsoft\WinGet\Packages\BrechtSanders.WinLibs*\mingw64\bin" -Directory -ErrorAction SilentlyContinue | Select-Object -First 1
    if (-not $gcc) { throw 'Compiler C belum ada. Jalankan: winget install BrechtSanders.WinLibs.POSIX.UCRT' }
    $env:Path = "$($gcc.FullName);$env:Path"
}
cargo test
if ($LASTEXITCODE) { throw 'Tes gagal' }
# Samarkan lokasi folder supaya nama pengguna Windows tidak ikut tersimpan di dalam exe.
$env:CARGO_ENCODED_RUSTFLAGS = @("--remap-path-prefix=$env:USERPROFILE=~", "--remap-path-prefix=$PSScriptRoot=netlens") -join [char]0x1f
cargo build --release
if ($LASTEXITCODE) { throw 'Build gagal' }
New-Item -ItemType Directory -Force dist | Out-Null
Copy-Item target\release\netlens.exe dist\NetLens.exe -Force
$env:CARGO_ENCODED_RUSTFLAGS = $null
Get-Item dist\NetLens.exe | Select-Object FullName, Length
