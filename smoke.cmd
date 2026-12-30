@echo off
setlocal
cd /d "%~dp0" || exit /b 1
set "RUSTFLAGS=-Dwarnings"
cargo build --offline || exit /b 1
target\debug\gpuir c cuda < examples\formula.c > target\wrap.cuh || exit /b 1
target\debug\gpuir rust-wrap cuda < examples\formula.rs > target\rust.cuh || exit /b 1
fc /b target\wrap.cuh target\rust.cuh || exit /b 1
target\debug\gpuir rust-check cuda < examples\formula.rs > target\check.cuh || exit /b 1
rustc -Dwarnings --crate-type lib -C overflow-checks=no --emit mir examples\choose.rs -o target\cuda.mir || exit /b 1
target\debug\gpuir mir cuda < target\cuda.mir > target\choose.cuh || exit /b 1
target\debug\gpuir rust-check cuda < examples\choose.rs > target\guard.cuh || exit /b 1
cl /nologo /W4 /WX /c examples\formula.c /Fotarget\formula.obj || exit /b 1
nvcc -arch=native -Xcompiler /utf-8,/WX -I target tests\smoke.cu target\formula.obj -o target\smoke.exe || exit /b 1
target\smoke.exe || exit /b 1
