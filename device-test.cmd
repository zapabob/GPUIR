@echo off
setlocal
cd /d "%~dp0" || exit /b 1
if not defined VSCMD_VER call "%ProgramFiles(x86)%\Microsoft Visual Studio\2022\BuildTools\VC\Auxiliary\Build\vcvars64.bat" >nul || exit /b 1
set "RUSTUP_HOME=%~dp0target\rustup"
set "RUSTUP_TOOLCHAIN=nightly-2026-12-30"
set "BENCH_RUSTC=%RUSTUP_HOME%\toolchains\%RUSTUP_TOOLCHAIN%-x86_64-pc-windows-msvc\bin\rustc.exe"
set "GPUIR_NATIVE=%~dp0target\gpuir-native.exe"
call build-native.cmd || exit /b 1
call build-backend.cmd || exit /b 1
rustc --edition=2021 -Dwarnings bench\device.rs -o target\device-test.exe || exit /b 1
target\device-test.exe || exit /b 1
