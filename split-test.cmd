@echo off
setlocal
cd /d "%~dp0" || exit /b 1
set "RUSTUP_HOME=%~dp0target\rustup"
set "RUSTUP_TOOLCHAIN=nightly-2026-12-30"
set "GPUIR_SPLIT=0"
set "GPUIR_ALLOW_LLVM=0"
set "FLAGS=--edition=2021 -Dwarnings -Copt-level=2 -Coverflow-checks=no"
call build-backend.cmd || exit /b 1
call gpu-split.cmd %FLAGS% examples\split.rs -o target\split.exe || exit /b 1
target\split.exe || exit /b 1
call gpu-split.cmd %FLAGS% --crate-type=rlib --crate-name=invalid tests\native\split-invalid.rs --out-dir target >target\split-invalid.log 2>&1
if not errorlevel 1 exit /b 1
findstr /C:"virtual method must be extern C" target\split-invalid.log || exit /b 1
call gpu-rustc.cmd %FLAGS% --crate-type=rlib -Clto=off -Ccodegen-units=1 --out-dir target examples\layout.rs || exit /b 1
rustc --edition=2021 -Dwarnings tests\native\layout.rs --extern layout=target\liblayout.rlib -o target\layout-test.exe || exit /b 1
target\layout-test.exe || exit /b 1
echo Split backend and layout checks passed.
