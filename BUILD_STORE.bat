@echo off
rem Builds all Store packages. Progress is written to build_log.txt.
cd /d "%~dp0"
set LOG=%~dp0build_log.txt
echo START %date% %time%> "%LOG%"
rem crt-static: puts the Microsoft C runtime inside the .exe, so it also runs on PCs without VC++ installed
set RUSTFLAGS=-C target-feature=+crt-static
set CARGO_TARGET_DIR=%LOCALAPPDATA%\kala-store-target
"%USERPROFILE%\.cargo\bin\cargo.exe" test --release >> "%LOG%" 2>&1 || (echo RESULT FAIL test>> "%LOG%" & exit /b 1)
"%USERPROFILE%\.cargo\bin\cargo.exe" build --release >> "%LOG%" 2>&1 || (echo RESULT FAIL build>> "%LOG%" & exit /b 1)
for %%A in (prakash rekha prastuti lekh naad chitra chala roop sthapati patra) do call :pack %%A
echo RESULT DONE>> "%LOG%"
exit /b 0
:pack
set S=%CARGO_TARGET_DIR%\stage-%1
if exist "%S%" rmdir /s /q "%S%"
mkdir "%S%"
copy "%CARGO_TARGET_DIR%\release\%1.exe" "%S%" >> "%LOG%" 2>&1
copy "apps\%1\packaging\AppxManifest.xml" "%S%" >> "%LOG%" 2>&1
xcopy "apps\%1\packaging\Assets" "%S%\Assets\" /e /i /q >> "%LOG%" 2>&1
copy LICENSE-APACHE "%S%" >> "%LOG%" 2>&1
copy NOTICE "%S%" >> "%LOG%" 2>&1
"C:\Program Files (x86)\Windows Kits\10\bin\10.0.26100.0\x64\makeappx.exe" pack /d "%S%" /p "%~dp0%1_1.0.0.0_x64.msix" /o >> "%LOG%" 2>&1 || echo RESULT FAIL pack %1>> "%LOG%"
exit /b 0
