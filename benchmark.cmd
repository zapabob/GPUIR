@echo off
setlocal
set "GPUIR_NATIVE="
cd /d "%~dp0" || exit /b 1
set "RUSTUP_HOME=%~dp0target\rustup"
set "RUSTUP_TOOLCHAIN=nightly-2026-12-30"
set "BENCH_RUSTC=%RUSTUP_HOME%\toolchains\%RUSTUP_TOOLCHAIN%-x86_64-pc-windows-msvc\bin\rustc.exe"
if not exist target\bench05 mkdir target\bench05
if not defined GPUCC set "GPUCC=%~dp0..\gpucc\build-win\gpucc.exe"
if not exist target\bench05\gpucc.exe copy /B "%GPUCC%" target\bench05\gpucc.exe >nul || exit /b 1
set "GPUCC=%~dp0target\bench05\gpucc.exe"
call build-backend.cmd || exit /b 1
rustc --edition=2021 -Dwarnings bench\compare.rs -o target\bench05\compare.exe || exit /b 1
target\bench05\compare.exe || exit /b 1
