# Tests and builds MapArtGenerator-Rust.exe. Only needs Rust itself, no Microsoft build tools.
#   powershell -ExecutionPolicy Bypass -File build.ps1            tests, then builds
#   powershell -ExecutionPolicy Bypass -File build.ps1 -TestOnly  tests only
param([switch]$TestOnly)
$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"
if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) { throw 'Rust is not installed. Get it from https://rustup.rs' }
rustup toolchain install stable-x86_64-pc-windows-gnu --profile minimal --component llvm-tools 2>$null | Out-Null
$env:RUSTUP_TOOLCHAIN = 'stable-x86_64-pc-windows-gnu'

# Rust's bundled GNU linker makes programs here that crash at start, so use the LLVM tools that come with Rust.
# Both tools decide what to do by their file name. The short folder keeps paths under Windows' length limit.
$work = "$env:TEMP\map-art-rust"
$bin = "$(rustc --print sysroot)\lib\rustlib\x86_64-pc-windows-gnu\bin"
New-Item -ItemType Directory -Force "$work\tools" | Out-Null
Copy-Item "$bin\rust-lld.exe" "$work\tools\ld.lld.exe"
Copy-Item "$bin\llvm-ar.exe" "$work\tools\dlltool.exe"
$env:PATH = "$work\tools;$env:PATH"
$env:CARGO_TARGET_DIR = "$work\target"
$env:RUSTFLAGS = "-Clinker=$work\tools\ld.lld.exe -Clinker-flavor=ld.lld -Clink-self-contained=yes"

Push-Location $PSScriptRoot
try {
    cargo test --quiet
    if ($LASTEXITCODE) { throw 'A test failed, so nothing was built.' }
    if ($TestOnly) { return }
    cargo build --release --quiet
    if ($LASTEXITCODE) { throw 'The build failed.' }
    Copy-Item "$work\target\release\map-art-generator.exe" "$PSScriptRoot\MapArtGenerator-Rust.exe" -ErrorAction Stop # fails when the app is open
    'Built MapArtGenerator-Rust.exe'
} finally { Pop-Location }
