$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
Set-Location $root
python scripts/prepare.py
if ($LASTEXITCODE) { exit $LASTEXITCODE }
Push-Location engine
try {
    ./mach.ps1 fetch
    if ($LASTEXITCODE) { exit $LASTEXITCODE }
    ./mach.ps1 bootstrap-gstreamer
    if ($LASTEXITCODE) { exit $LASTEXITCODE }
    ./mach.ps1 build --release --locked --features subtlecrypto
    if ($LASTEXITCODE) { exit $LASTEXITCODE }
} finally { Pop-Location }
$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { 'engine/target' }
$release = Join-Path $target 'release'
New-Item -ItemType Directory -Force dist | Out-Null
Copy-Item "$release/servoshell.exe" dist/Nautilus.exe
Copy-Item "$release/*.dll" dist
Copy-Item engine/resources dist -Recurse -Force
Copy-Item engine/LICENSE dist/Servo-LICENSE.txt
Copy-Item README.md dist
