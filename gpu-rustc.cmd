@echo off
setlocal
set "RUSTUP_HOME=%~dp0target\rustup"
set "RUSTUP_TOOLCHAIN=nightly-2026-12-30"
if not defined GPUCC set "GPUCC=%~dp0..\gpucc\build-win\gpucc.exe"
if not exist "%~dp0target\rustc_codegen_gpuir.dll" (
  echo Run build-backend.cmd first. 1>&2
  exit /b 1
)
rustc "-Zcodegen-backend=%~dp0target\rustc_codegen_gpuir.dll" %*
exit /b %ERRORLEVEL%
