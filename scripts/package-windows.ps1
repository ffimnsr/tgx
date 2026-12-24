#requires -Version 5.1
# Package a portable Windows zip with checksum. Optional WiX installer source
# is in packaging/windows/tgx.wxs; build it on Windows with WiX Toolset and a
# code-signing certificate (see docs/RELEASE.md).
param(
  [string]$Target = "x86_64-pc-windows-msvc",
  [string]$Bin = "target\release\tgx.exe"
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

$versionLine = Select-String -Path 'crates\tgx-cli\Cargo.toml' -Pattern '^version = ' | Select-Object -First 1
$version = ($versionLine.Line -split '"')[1]
if (-not (Test-Path $Bin)) {
  $alt = "target\$Target\release\tgx.exe"
  if (Test-Path $alt) { $Bin = $alt } else { throw "missing release binary: $Bin" }
}

$stage = "dist\tgx-$version-windows-$Target"
if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
New-Item -ItemType Directory -Force -Path $stage | Out-Null
Copy-Item $Bin "$stage\tgx.exe"
Copy-Item README.md, CHANGELOG.md, LICENSE "$stage\"
Copy-Item packaging\windows\tgx.wxs "$stage\"

$zip = "dist\tgx-$version-windows-$Target.zip"
if (Test-Path $zip) { Remove-Item -Force $zip }
Compress-Archive -Path "$stage\*" -DestinationPath $zip
$hash = (Get-FileHash -Algorithm SHA256 $zip).Hash.ToLower()
"$hash  tgx-$version-windows-$Target.zip" | Set-Content -Encoding ASCII "$zip.sha256"
Write-Host "packaged $zip"
