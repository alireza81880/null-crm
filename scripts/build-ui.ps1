# Builds the Dioxus 0.7 web UI, copies the output into crates/ui/dist and installs a clean
# production index.html (no dx dev toast, no external font requests).
#
# Usage:
#   .\scripts\build-ui.ps1
#   .\scripts\build-ui.ps1 -ApiBase "https://api.example.com/api/v1" -Release -Dx "D:\tools\dx\dx.exe"
param(
    [string]$ApiBase = "http://localhost:8080/api/v1",
    [switch]$Release,
    [string]$Dx = "dx"
)

$ErrorActionPreference = "Stop"
$repo = Split-Path -Parent $PSScriptRoot
$ui = Join-Path $repo "crates\ui"
$profile = if ($Release) { "release" } else { "debug" }

$env:NULL_CRM_API_BASE = $ApiBase

Push-Location $ui
try {
    $dxArgs = @("build", "--web")
    if ($Release) { $dxArgs += "--release" }
    & $Dx @dxArgs
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
} finally {
    Pop-Location
}

$metadataJson = & cargo metadata --format-version 1 --no-deps 2>$null
$targetDir = ($metadataJson | ConvertFrom-Json).target_directory
$out = Join-Path $targetDir "dx\null-crm-ui\$profile\web\public"
if (-not (Test-Path (Join-Path $out "index.html"))) {
    Write-Error "dx build output not found at $out"
    exit 1
}

$dist = Join-Path $ui "dist"
if (Test-Path $dist) { Remove-Item -Recurse -Force $dist }
Copy-Item -Recurse $out $dist
Copy-Item -Force (Join-Path $ui "index.prod.html") (Join-Path $dist "index.html")

Write-Host "UI built into $dist"
Write-Host "Serve it with UI_DIST_DIR=$dist (single binary) or: node scripts/serve-ui.mjs `"$dist`" 5173"
