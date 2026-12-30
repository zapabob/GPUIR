@echo off
setlocal
cd /d "%~dp0" || exit /b 1
if not defined GPUCC set "GPUCC=%~dp0..\gpucc\build-win\gpucc.exe"
set "RUSTFLAGS=-Dwarnings"
cargo build --offline || exit /b 1
rustc -Dwarnings --crate-type lib -C overflow-checks=no --emit mir examples\choose.rs -o target\choose.mir || exit /b 1
target\debug\gpuir batch mir target\choose.mir c examples\choose.c rust-check examples\choose.rs rust-wrap examples\formula.rs >target\batch.c || exit /b 1
"%GPUCC%" --target=win64 --profile -c target\batch.c -o target\batch.obj || exit /b 1
rustc --edition=2021 -Dwarnings -C overflow-checks=no -C link-arg=target\batch.obj tests\native\check.rs -o target\native.exe || exit /b 1
target\native.exe || exit /b 1
