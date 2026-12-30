@echo off
setlocal
cd /d "%~dp0" || exit /b 1
set "RUSTUP_HOME=%~dp0target\rustup"
set "RUSTUP_TOOLCHAIN=nightly-2026-12-30"
set "GPUIR_ALLOW_LLVM=0"
set "FLAGS=--edition=2021 -Dwarnings --crate-type=rlib -Copt-level=2 -Clto=off -Ccodegen-units=1"
call build-backend.cmd || exit /b 1
call gpu-rustc.cmd %FLAGS% -Coverflow-checks=no -Cpanic=unwind --out-dir target examples\features.rs || exit /b 1
rustc --edition=2021 -Dwarnings tests\native\features.rs --extern features=target\libfeatures.rlib -o target\feature-test.exe || exit /b 1
target\feature-test.exe || exit /b 1
call gpu-rustc.cmd %FLAGS% -Coverflow-checks=yes --out-dir target examples\checked.rs || exit /b 1
rustc --edition=2021 -Dwarnings tests\native\checked.rs --extern checked=target\libchecked.rlib -o target\checked-test.exe || exit /b 1
target\checked-test.exe || exit /b 1
if not exist target\abort mkdir target\abort
call gpu-rustc.cmd %FLAGS% -Coverflow-checks=no -Cpanic=abort --out-dir target\abort examples\features.rs || exit /b 1
rustc --edition=2021 -Dwarnings -Cpanic=abort tests\native\features.rs --extern features=target\abort\libfeatures.rlib -o target\abort\feature-test.exe || exit /b 1
target\abort\feature-test.exe || exit /b 1
target\abort\feature-test.exe bounds 2>target\abort\panic.log
if "%ERRORLEVEL%"=="0" exit /b 1
if "%ERRORLEVEL%"=="42" exit /b 1
findstr /C:"index out of bounds: the len is 0 but the index is 0" target\abort\panic.log >nul || exit /b 1
echo Abort path passed.
exit /b 0
