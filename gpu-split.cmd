@echo off
setlocal
set "GPUIR_SPLIT=1"
set "GPUIR_ALLOW_LLVM=0"
call "%~dp0gpu-rustc.cmd" -Clto=off -Ccodegen-units=1 %*
exit /b %ERRORLEVEL%
