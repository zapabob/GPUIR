@echo off
setlocal
cd /d "%~dp0" || exit /b 1
set "RUSTUP_HOME=%~dp0target\rustup"
set "RUSTUP_TOOLCHAIN=nightly-2026-12-30"
if not defined GPUCC set "GPUCC=%~dp0..\gpucc\build-win\gpucc.exe"
set "GPUIR_ALLOW_LLVM=0"
set "FLAGS=--edition=2021 -Dwarnings --crate-type=rlib -Copt-level=2 -Clto=off -Ccodegen-units=1 -Coverflow-checks=no --out-dir target"
call build-backend.cmd || exit /b 1
call gpu-rustc.cmd %FLAGS% examples\kernels.rs || exit /b 1
rustc --edition=2021 -Dwarnings tests\native\backend.rs --extern kernels=target\libkernels.rlib -o target\backend-test.exe || exit /b 1
target\backend-test.exe || exit /b 1
call gpu-rustc.cmd %FLAGS% tests\native\unsupported.rs >target\unsupported.log 2>&1
if not errorlevel 1 exit /b 1
findstr /C:"unsupported type u128" target\unsupported.log || exit /b 1
call gpu-rustc.cmd %FLAGS% tests\native\invalid_borrow.rs >target\borrow.log 2>&1
if not errorlevel 1 exit /b 1
findstr /C:"E0499" target\borrow.log || exit /b 1
echo Strict GPU path and borrow diagnostics passed.
