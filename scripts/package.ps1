$ErrorActionPreference = 'Stop'
Set-Location (Join-Path $PSScriptRoot '..')
$target = 'x86_64-pc-windows-msvc'
if (-not $env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR = Join-Path $PWD.Path 'target' }
cargo build --locked --release -p worms3d-client --target $target
if ($LASTEXITCODE -ne 0) { throw 'Cargo build failed' }
$match = Select-String -Path Cargo.toml -Pattern '^version = "([^"]+)"' | Select-Object -First 1
$version = $match.Matches[0].Groups[1].Value
$dist = New-Item -ItemType Directory -Force -Path dist
$exe = Join-Path $dist.FullName 'Wormland.exe'
Copy-Item (Join-Path $env:CARGO_TARGET_DIR "$target/release/worms3d.exe") $exe -Force
Compress-Archive -Path $exe -DestinationPath (Join-Path $dist.FullName "Wormland-$version-windows-x64.zip") -Force
