@echo off
setlocal
cd /d "%~dp0" || exit /b 1
set "RUSTUP_HOME=%~dp0target\rustup"
set "RUSTUP_TOOLCHAIN=nightly-2026-12-30"
if not defined GPUCC set "GPUCC=%~dp0..\gpucc\build-win\gpucc.exe"
set "GPUIR_NATIVE=%~dp0target\gpuir-native.exe"
call build-native.cmd || exit /b 1
call build-backend.cmd || exit /b 1
set "BENCH_RUSTC=%RUSTUP_HOME%\toolchains\%RUSTUP_TOOLCHAIN%-x86_64-pc-windows-msvc\bin\rustc.exe"
rustc --edition=2021 -Dwarnings bench\native.rs -o target\test-native.exe || exit /b 1
target\test-native.exe || exit /b 1
