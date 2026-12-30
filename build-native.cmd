@echo off
setlocal
cd /d "%~dp0" || exit /b 1
if not exist target mkdir target
if not defined VSCMD_VER call "%ProgramFiles(x86)%\Microsoft Visual Studio\2022\BuildTools\VC\Auxiliary\Build\vcvars64.bat" >nul || exit /b 1
nvcc -Xcompiler /utf-8 -Xcompiler /Zc:preprocessor -std=c++17 -O2 -gencode arch=compute_86,code=sm_86 -gencode arch=compute_120,code=sm_120 backend\native.cu -o target\gpuir-native.exe || exit /b 1
