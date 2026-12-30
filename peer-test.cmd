@echo off
setlocal
cd /d "%~dp0" || exit /b 1
set "MODE=nvme"
if /i "%~1"=="auto" set "MODE=auto"
if /i "%~1"=="direct" set "MODE=direct"
if not "%~1"=="" if /i not "%~1"=="%MODE%" exit /b 1
if not defined GPUIR_NVME_DIR (
  echo Set GPUIR_NVME_DIR to an existing directory on an NVMe volume. 1>&2
  exit /b 1
)
powershell.exe -NoProfile -Command "$ErrorActionPreference='Stop'; $p=Get-Item -LiteralPath $env:GPUIR_NVME_DIR; if(!$p.PSIsContainer -or ($p.Attributes -band [IO.FileAttributes]::ReparsePoint) -or (Get-Partition -DriveLetter $p.PSDrive.Name | Get-Disk).BusType -ne 'NVMe'){throw 'Expected a local NVMe directory'}" || exit /b 1
set "WORK=%GPUIR_NVME_DIR%\pair-%RANDOM%-%RANDOM%"
mkdir "%WORK%" || exit /b 1
echo Evidence %WORK%
set "TEMP=%WORK%"
set "TMP=%WORK%"
if not defined VSCMD_VER call "%ProgramFiles(x86)%\Microsoft Visual Studio\2022\BuildTools\VC\Auxiliary\Build\vcvars64.bat" >nul || exit /b 1
call build-native.cmd || exit /b 1
call build-backend.cmd || exit /b 1
set "GPUIR_GPU_ONLY=1"
set "GPUIR_NATIVE=%~dp0target\gpuir-native.exe"
set "GPUIR_CUDA_FUTURE=%WORK%\task.cuh"
call gpu-rustc.cmd --edition=2021 --crate-type=rlib -Cpanic=abort -Copt-level=2 -Clto=off -Ccodegen-units=1 -Coverflow-checks=no --out-dir "%WORK%" examples\device_future.rs || exit /b 1
nvcc -std=c++17 -O2 -I"%WORK%" -Xcompiler /utf-8 -Xcompiler /Zc:preprocessor -gencode arch=compute_86,code=sm_86 -gencode arch=compute_120,code=sm_120 bench\peer.cu -o "%WORK%\peer.exe" || exit /b 1
"%WORK%\peer.exe" %MODE%
exit /b %ERRORLEVEL%
