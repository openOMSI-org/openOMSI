@echo off
rem The openOMSI dedicated server with a window (a double click): the openOMSI Server app,
rem which starts openomsi-server-launcher and shows the server's whole panel - the OMSI 2
rem folder and the map, server.cfg, start and stop, the players and their moderation, the
rem log. Without the app (or with a server.cfg of its own) use start.cmd, the terminal.
rem See README.md.
setlocal
if exist "%~dp0openomsi-server-app.exe" (
  start "" "%~dp0openomsi-server-app.exe"
  exit /b 0
)
"%~dp0openomsi-server-launcher.exe" %*
set "CODE=%ERRORLEVEL%"
if not "%CODE%"=="0" pause
exit /b %CODE%
