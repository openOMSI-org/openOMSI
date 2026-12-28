@echo off
rem Start the openOMSI dedicated server in this window: start.cmd C:\path\to\OMSI2 [server.cfg]
rem (the OMSI 2 folder: a complete original installation, as the players have it). The
rem launcher's terminal mode runs openomsi-server and starts it again after a crash.
setlocal
set "HERE=%~dp0"
if "%~1"=="" (
  echo usage: start.cmd C:\path\to\OMSI2 [server.cfg]
  exit /b 1
)
set "CFG=%~2"
if "%CFG%"=="" set "CFG=%HERE%server.cfg"
"%HERE%openomsi-server-launcher.exe" --cli --root "%~1" --config "%CFG%"
