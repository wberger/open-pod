@echo off
rem Runs every benchmark of open-pod into benchmark-results\ beside this file; result.txt there is
rem the one to send. Needs the game's DATA folder beside this file, or: benchmark.bat C:\path\DATA
setlocal
set DATA=
if not "%~1"=="" set DATA=--data "%~1"
"%~dp0open-pod.exe" %DATA% --bench-suite "%~dp0benchmark-results"
echo.
pause
