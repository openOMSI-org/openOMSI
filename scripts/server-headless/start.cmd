@echo off
rem start.cmd "C:\path\to\OMSI2" [server.cfg]
setlocal
set "CFG=%~2"
if "%CFG%"=="" set "CFG=%~dp0server-simulation.cfg"
if "%~1"=="" (
  echo Usage: start.cmd "C:\path\to\OMSI2" [server.cfg]
  exit /b 1
)
"%~dp0omsi-server.exe" "%~1" "%CFG%" --experimental-simulation
exit /b %ERRORLEVEL%
