# Records one bus in the original OMSI 2 (docs/CONFORMANCE.md): builds the plugin, puts it into
# the game, starts it, and once the game has ended moves the recordings to <Out>\<Bus> and takes
# the plugin out again.
param(
    [Parameter(Mandatory)][string]$Bus,
    [string]$Omsi = "C:\Program Files (x86)\Steam\steamapps\common\OMSI 2",
    [string]$Out = "$env:USERPROFILE\openomsi-conformance\original"
)
$ErrorActionPreference = "Stop"

if (-not (Test-Path "$Omsi\Omsi.exe")) { throw "no Omsi.exe in $Omsi (give its folder with -Omsi)" }
if (Get-Process Omsi -ErrorAction SilentlyContinue) { throw "OMSI 2 is running: end it first" }
if (Test-Path "$Out\$Bus\*.csv") { throw "$Out\$Bus already has recordings: move them, or give another -Out" }

$target = "i686-pc-windows-msvc"
$build = Join-Path $env:TEMP "openomsi-capture-build"
rustup target add $target
if ($LASTEXITCODE) { throw "rustup could not add $target" }
$flags = $env:RUSTFLAGS
try {
    # (nothing to install beside the DLL: the C runtime is built in)
    $env:RUSTFLAGS = "-C target-feature=+crt-static"
    cargo build --release --target $target --target-dir $build --manifest-path "$PSScriptRoot\plugin\Cargo.toml"
    if ($LASTEXITCODE) { throw "the plugin did not build" }
}
finally {
    $env:RUSTFLAGS = $flags
}

$recordings = "$Omsi\openomsi-capture"
$dll = "$Omsi\plugins\openomsi-capture.dll"
$opl = "$Omsi\plugins\openomsi-capture.opl"
if (Test-Path $recordings) { throw "$recordings is left from an earlier run: move or delete it" }
New-Item -ItemType Directory -Force "$Omsi\plugins" | Out-Null
try {
    Copy-Item "$build\$target\release\openomsi_capture.dll" $dll
    # (line by line: the checkout may have Unix line ends)
    Get-Content "$PSScriptRoot\plugin\openomsi-capture.opl" | Set-Content $opl -Encoding ASCII
    Start-Process "$Omsi\Omsi.exe" -WorkingDirectory $Omsi
    # Steam may have to start first, or end this process and start the game again: ten minutes for
    # the game to appear, then over once it has been gone for a minute.
    $seen = $false
    $until = (Get-Date).AddMinutes(10)
    while ((Get-Date) -lt $until) {
        if (Get-Process Omsi -ErrorAction SilentlyContinue) {
            $seen = $true
            $until = (Get-Date).AddMinutes(1)
        }
        Start-Sleep -Seconds 2
    }
    if (-not $seen) { throw "OMSI 2 did not start within ten minutes" }
}
finally {
    Remove-Item $dll, $opl -ErrorAction SilentlyContinue
    foreach ($file in $dll, $opl) {
        if (Test-Path $file) { Write-Warning "still there, delete it once the game has ended: $file" }
    }
}

if (-not (Test-Path "$recordings\*.csv")) { throw "nothing was recorded" }
New-Item -ItemType Directory -Force "$Out\$Bus" | Out-Null
Move-Item "$recordings\*.csv" "$Out\$Bus" -Force
Remove-Item $recordings
Get-ChildItem "$Out\$Bus"
