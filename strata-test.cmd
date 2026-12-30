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
if defined GPUIR_STRATA_OUT goto export
if not exist "%GPUIR_NATIVE%" call build-native.cmd || exit /b 1
call build-backend.cmd || exit /b 1
rustc --edition=2021 -Dwarnings bench\strata.rs -o target\strata-test.exe || exit /b 1
target\strata-test.exe
exit /b %ERRORLEVEL%

:export
rem A consumer build must not rewrite a DLL or runner in use by another job.
if not exist "%GPUIR_NATIVE%" exit /b 1
if not exist "target\rustc_codegen_gpuir.dll" exit /b 1
if not exist "%GPUIR_STRATA_OUT%\." exit /b 1
if exist "%GPUIR_STRATA_OUT%\strata-gguf-preflight.exe" (
  echo Refusing to overwrite strata-gguf-preflight.exe 1>&2
  exit /b 1
)
set "RUNNER=%TEMP%\strata-runner-%RANDOM%-%RANDOM%"
mkdir "%RUNNER%" || exit /b 1
rustc --edition=2021 -Dwarnings bench\strata.rs -o "%RUNNER%\strata-test.exe" || exit /b 1
"%RUNNER%\strata-test.exe"
exit /b %ERRORLEVEL%
