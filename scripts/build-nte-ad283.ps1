# Windows x64 only. Run from the repository root with CMake and Rust on PATH.
# Install the matching LLVM tools with rustup component add llvm-tools-preview.
# Run once with -Mode train -Root <OMSI folder>, then with -Mode use.
# The optimized executable targets the local CPU.
param(
    [ValidateSet("train", "use")][string]$Mode = "use",
    [string]$Root,
    [int]$TrainingSeconds = 300
)
$ErrorActionPreference = 'Stop'
$triple = "x86_64-pc-windows-msvc"
$bench = (New-Item -ItemType Directory -Force "target/nte-bench").FullName
$profile = Join-Path $bench "training.profdata"
$profdata = Join-Path (rustc --print sysroot) "lib/rustlib/$triple/bin/llvm-profdata.exe"
if (!(Test-Path $profdata)) { throw "Install llvm-tools-preview for the active Rust toolchain." }
if ($Mode -eq "train") {
    if (!$Root -or !(Test-Path -LiteralPath $Root -PathType Container)) {
        throw "Specify the OMSI installation with -Root."
    }
    $profiles = (New-Item -ItemType Directory -Force "$bench/profiles").FullName
    $flag = "-Cprofile-generate=$profiles"
} else {
    if (!(Test-Path $profile)) { throw "Run -Mode train before -Mode use." }
    $flag = "-Cprofile-use=$profile"
}

$previous = $env:CARGO_ENCODED_RUSTFLAGS
try {
    # Cargo's encoded form keeps profile paths containing spaces intact.
    $env:CARGO_ENCODED_RUSTFLAGS = ("-Clink-arg=/STACK:8388608", "-Ctarget-cpu=native", $flag) -join [char]31
    cargo build --locked --target $triple --release --bin openomsi
    if ($LASTEXITCODE) { throw "Build failed." }
} finally {
    $env:CARGO_ENCODED_RUSTFLAGS = $previous
}
$release = "target/$triple/release"
if ($Mode -eq "use") {
    Copy-Item "$release/openomsi.exe" "$bench/optimized.exe"
    Copy-Item "$release/steam_api64.dll" $bench
    return
}

# Instrumentation keeps Steam imports that a release link can discard.
# Use the linked crate's matching DLL in the training directory only.
$trainer = (New-Item -ItemType Directory -Force "$bench/trainer").FullName
Copy-Item "$release/openomsi.exe" "$trainer/train.exe"
$metadata = cargo metadata --format-version 1 --locked --filter-platform $triple | ConvertFrom-Json
if ($LASTEXITCODE) { throw "Unable to locate the Steam dependency." }
$manifest = ($metadata.packages | Where-Object name -eq 'steamworks-sys').manifest_path
$steam = Split-Path -Parent $manifest
Copy-Item "$steam/lib/steam/redistributable_bin/win64/steam_api64.dll" $trainer
$sample = "training-" + (Get-Date -Format yyyyMMddHHmmss)
$oldProfile = $env:LLVM_PROFILE_FILE
try {
    $env:LLVM_PROFILE_FILE = "$profiles/$sample-%p.profraw"
    python "$PSScriptRoot/bench-nte-ad283.py" --root $Root --exe "$trainer/train.exe" --name $sample --seconds $TrainingSeconds
    if ($LASTEXITCODE) { throw "Training failed." }
} finally {
    $env:LLVM_PROFILE_FILE = $oldProfile
}
$raw = (Get-ChildItem "$profiles/$sample-*.profraw").FullName
if (!$raw) { throw "No instrumentation data was recorded." }
& $profdata merge -o $profile $raw
if ($LASTEXITCODE) { throw "Profile merge failed." }
