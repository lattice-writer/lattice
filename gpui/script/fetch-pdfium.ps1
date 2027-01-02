# Download the PDFium build the prototype is pinned to (bblanchon/pdfium-binaries
# chromium/8179, matching pdfium-render's `pdfium_8179` feature) into
# vendor\pdfium\win-x64\, verifying its SHA-256. A folder holding another
# build is replaced.
$ErrorActionPreference = "Stop"

$build = 8179
$release = "chromium%2F$build"
$platform = "win-x64"
$sha = "836a77c9053f624839c66010cddea7b675628a36b8831d2330178bb169d241b6"
$root = Split-Path -Parent $PSScriptRoot
$target = Join-Path $root "vendor\pdfium\$platform"

if ((Test-Path (Join-Path $target "bin\pdfium.dll")) -and
    (Select-String -Path (Join-Path $target "VERSION") -Pattern "^BUILD=$build$" -Quiet -ErrorAction SilentlyContinue)) {
    Write-Host "PDFium already present in $target"
    exit 0
}

$archive = Join-Path ([System.IO.Path]::GetTempPath()) "pdfium-$platform.tgz"
Invoke-WebRequest -Uri "https://github.com/bblanchon/pdfium-binaries/releases/download/$release/pdfium-$platform.tgz" -OutFile $archive
$actual = (Get-FileHash -Algorithm SHA256 $archive).Hash.ToLower()
if ($actual -ne $sha) { throw "PDFium archive checksum mismatch: $actual" }
if (Test-Path $target) { Remove-Item -Recurse -Force $target }
New-Item -ItemType Directory -Force -Path $target | Out-Null
tar -xzf $archive -C $target
Remove-Item $archive
Write-Host "PDFium installed in $target"
