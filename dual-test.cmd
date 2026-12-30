@echo off
setlocal
cd /d "%~dp0" || exit /b 1
set "RUSTUP_HOME=%~dp0target\rustup"
set "RUSTUP_TOOLCHAIN=nightly-2026-12-30"
set "GPUIR_NATIVE=%~dp0target\gpuir-native.exe"
set "BENCH_RUSTC=%RUSTUP_HOME%\toolchains\%RUSTUP_TOOLCHAIN%-x86_64-pc-windows-msvc\bin\rustc.exe"
call build-native.cmd || exit /b 1
call build-backend.cmd || exit /b 1
rustc --edition=2021 -Dwarnings bench\dual.rs -o target\dual-test.exe || exit /b 1
target\dual-test.exe || exit /b 1
rustc --edition=2021 -Dwarnings tests\native\wide_slots.rs -o target\wide-slots.exe || exit /b 1
target\wide-slots.exe || exit /b 1
