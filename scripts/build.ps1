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
# IMAGE_OPTIONAL_HEADER.Subsystem must be WINDOWS_GUI (2). A console build
# briefly creates a terminal even when main() detaches immediately.
$exe = [IO.File]::OpenRead((Resolve-Path "$release/servoshell.exe").Path)
try {
    $reader = [IO.BinaryReader]::new($exe)
    $exe.Position = 0x3c
    $offset = $reader.ReadUInt32()
    $exe.Position = $offset + 24 + 68
    if ($reader.ReadUInt16() -ne 2) { throw 'Expected Windows GUI subsystem' }
    Write-Host 'PASS Nautilus uses the Windows GUI subsystem'
} finally { $exe.Dispose() }
Copy-Item "$release/servoshell.exe" dist/Nautilus.exe
Copy-Item "$release/*.dll" dist
Copy-Item engine/resources dist -Recurse -Force
Copy-Item engine/LICENSE dist/Servo-LICENSE.txt
Copy-Item README.md dist
