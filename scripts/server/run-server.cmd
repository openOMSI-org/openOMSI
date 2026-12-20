@echo off
rem The openOMSI dedicated server with a window (a double click): openomsi-server-launcher
rem opens it in the browser, to choose the OMSI 2 folder and the map, change server.cfg and
rem start or stop the server. See README.md.
setlocal
"%~dp0openomsi-server-launcher.exe" %*
set "CODE=%ERRORLEVEL%"
if not "%CODE%"=="0" pause
exit /b %CODE%
