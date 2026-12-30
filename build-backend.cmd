@echo off
setlocal
cd /d "%~dp0" || exit /b 1
set "RUSTUP_HOME=%~dp0target\rustup"
set "RUSTUP_TOOLCHAIN=nightly-2026-12-30"
if not exist "%RUSTUP_HOME%\toolchains\%RUSTUP_TOOLCHAIN%-x86_64-pc-windows-msvc\bin\rustc.exe" (
  echo Install the pinned rustc-dev toolchain as described in README.md. 1>&2
  exit /b 1
)
rustc --edition=2021 -Dwarnings -Copt-level=2 --crate-name rustc_codegen_gpuir --crate-type dylib backend\lib.rs -o target\rustc_codegen_gpuir.dll || exit /b 1
