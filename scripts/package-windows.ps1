# Packages the Windows build into dist/hum-<tag>-windows-x64.zip:
# Hum.exe, the SoundFont, its licence and a short read-me.
# Usage (after `cargo build --release -p hum-app --bin hum-app`):
#   pwsh scripts/package-windows.ps1 -Tag v0.7.0
param([Parameter(Mandatory = $true)][string]$Tag)
$ErrorActionPreference = "Stop"

$name = "hum-$Tag-windows-x64"
$dir = Join-Path "dist" $name
if (Test-Path $dir) { Remove-Item -Recurse -Force $dir }
New-Item -ItemType Directory -Force $dir | Out-Null

Copy-Item "target/release/hum-app.exe" (Join-Path $dir "Hum.exe")
Copy-Item "assets/soundfonts/GeneralUser-GS.sf2" $dir
Copy-Item "assets/soundfonts/GeneralUser-GS-LICENSE.txt" $dir
Copy-Item "scripts/windows-readme.txt" (Join-Path $dir "README.txt")

$zip = Join-Path "dist" "$name.zip"
if (Test-Path $zip) { Remove-Item -Force $zip }
Compress-Archive -Path $dir -DestinationPath $zip
$hash = (Get-FileHash -Algorithm SHA256 $zip).Hash.ToLower()
Set-Content -NoNewline -Path "$zip.sha256" -Value "$hash  $name.zip`n"
Get-ChildItem dist
Get-Content "$zip.sha256"
