# =============================================================================
# build.ps1 -- hermes-router full rebuild (backend only)
#
# Usage:  powershell -ExecutionPolicy Bypass -File scripts/build.ps1
# Exit:   0 = all passed; 1 = failures.
# =============================================================================

param(
    [switch]$SkipClean
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot

$Pass = 0; $Fail = 0
$Failures = New-Object System.Collections.ArrayList

function Report([string]$name, [bool]$ok, [string]$detail = "") {
    if ($ok) {
        $script:Pass++
        Write-Host "  [PASS] $name" -ForegroundColor Green
    } else {
        $script:Fail++
        $null = $script:Failures.Add("$name :: $detail")
        Write-Host "  [FAIL] $name :: $detail" -ForegroundColor Red
    }
}

function Section([string]$name) {
    Write-Host ""
    Write-Host "===== $name =====" -ForegroundColor Cyan
}

Write-Host "============================================" -ForegroundColor Cyan
Write-Host "   hermes-router BUILD (backend)"                     -ForegroundColor Cyan
Write-Host "============================================" -ForegroundColor Cyan

# --- Phase 0: clean old artifacts ---
if (-not $SkipClean) {
    Section "Phase 0: Clean old build artifacts"

    $targetDir = Join-Path $root "target"
    if (Test-Path $targetDir) {
        Write-Host "  Cleaning target/ ..." -ForegroundColor Yellow
        Remove-Item -Path $targetDir -Recurse -Force -ErrorAction SilentlyContinue
        if (-not (Test-Path $targetDir)) {
            Report "Clean target/ directory" $true
        } else {
            Report "Clean target/ directory" $false "directory still exists"
        }
    } else {
        Report "target/ does not exist (skip)" $true
    }
}

# --- Phase 1: build backend ---
Section "Phase 1: Build backend (Rust: hermes-router)"
Push-Location $root
$oldEap = $ErrorActionPreference
$ErrorActionPreference = "Continue"
& cargo build -p hermes-router-server 2>&1 | Out-Null
$cargoCode = $LASTEXITCODE
$ErrorActionPreference = $oldEap
Pop-Location
if ($cargoCode -ne 0) {
    Report "backend build" $false "exit code $cargoCode"
    Write-Host "============================================" -ForegroundColor Red
    Write-Host "   BUILD FAILED! ($script:Fail errors)"         -ForegroundColor Red
    Write-Host "============================================" -ForegroundColor Red
    foreach ($f in $Failures) { Write-Host "  - $f" -ForegroundColor Red }
    exit 1
} else {
    $serverExe = Join-Path $root "target\debug\hermes-router.exe"
    if (Test-Path $serverExe) {
        $size = (Get-Item $serverExe).Length / 1MB
        Report "backend build OK (hermes-router.exe: $([math]::Round($size, 2)) MB)" $true
    } else {
        Report "backend build OK but hermes-router.exe missing" $false
    }
}

# --- Phase 2: verify build artifacts ---
Section "Phase 2: Verify build artifacts"

$backendOk = Test-Path (Join-Path $root "target\debug\hermes-router.exe")
Report "backend binary: hermes-router.exe exists" $backendOk

# --- Summary ---
Write-Host ""
Write-Host "============================================" -ForegroundColor Cyan
if ($Fail -eq 0) {
    Write-Host "   ALL PASSED! ($Pass items)"                    -ForegroundColor Green
    Write-Host "============================================" -ForegroundColor Green
    Write-Host ""
    Write-Host "Build artifacts:" -ForegroundColor Yellow
    Write-Host "  Backend:  $root\target\debug\hermes-router.exe" -ForegroundColor White
    Write-Host ""
    Write-Host "Run command:" -ForegroundColor Yellow
    Write-Host "  cargo run -p hermes-router-server -- --db db/hermes-router.db" -ForegroundColor White
    exit 0
} else {
    Write-Host "   BUILD FAILED! ($Pass passed, $Fail failed)"   -ForegroundColor Red
    Write-Host "============================================" -ForegroundColor Red
    Write-Host ""
    Write-Host "Failures:" -ForegroundColor Red
    foreach ($f in $Failures) { Write-Host "  - $f" -ForegroundColor Red }
    exit 1
}
