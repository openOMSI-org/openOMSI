# The openOMSI dedicated server with a window: openomsi-server-launcher (run-server.cmd
# starts it with a double click). Kept for scripts that called run-server.ps1.
& (Join-Path $PSScriptRoot 'openomsi-server-launcher.exe') @args
exit $LASTEXITCODE
