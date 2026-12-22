# The openOMSI dedicated server's launcher: in this terminal by default, `--web` for its panel
# in the browser (the window is the openOMSI Server app, run-server.cmd). Kept for scripts
# that called run-server.ps1.
& (Join-Path $PSScriptRoot 'openomsi-server-launcher.exe') @args
exit $LASTEXITCODE
