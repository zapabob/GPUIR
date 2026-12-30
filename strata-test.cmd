@echo off
setlocal
cd /d "%~dp0" || exit /b 1
if not defined STRATA_REPO set "STRATA_REPO=%~dp0..\Strata"
if not defined GPUIR_NVME_DIR exit /b 1
powershell.exe -NoProfile -Command "$ErrorActionPreference='Stop'; $p=Get-Item -LiteralPath $env:GPUIR_NVME_DIR; if(!$p.PSIsContainer -or ($p.Attributes -band [IO.FileAttributes]::ReparsePoint) -or (Get-Partition -DriveLetter $p.PSDrive.Name | Get-Disk).BusType -ne 'NVMe'){throw 'Expected a local NVMe directory'}" || exit /b 1
set "TEMP=%GPUIR_NVME_DIR%"
set "TMP=%TEMP%"
set "RUSTUP_HOME=%~dp0target\rustup"
set "RUSTUP_TOOLCHAIN=nightly-2026-12-30"
set "GPUIR_NATIVE=%~dp0target\gpuir-native.exe"
if not exist "%GPUIR_NATIVE%" call build-native.cmd || exit /b 1
call build-backend.cmd || exit /b 1
rustc --edition=2021 -Dwarnings bench\strata.rs -o target\strata-test.exe || exit /b 1
target\strata-test.exe
exit /b %ERRORLEVEL%
