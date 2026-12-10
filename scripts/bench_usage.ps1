# ============================================================================
# APOGEE_V1 §11.8 性能预算门禁(D2.3 + 附录 D.3)。
# 百万级明细 fixture → UsageSpec 门面四形态 P95 阈值断言 + rollup ⇄ 明细
# 两轨恒等断言(不变量 V5);阈值:30 天 summary < 100ms / hour×7 天 series
# < 150ms / grouped < 120ms / 明细首页 < 30ms。release 档运行。
# 用法: powershell -File scripts/bench_usage.ps1 [-Rows 1000000]
#      -Rows 50000 可作快速自检;结果表贴回 历史任务书 §0.5。
# ============================================================================
param([int]$Rows = 1000000)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

$env:HERMES_ROUTER_BENCH_ROWS = "$Rows"
Write-Host "=== APOGEE 性能预算(rows=$Rows, release) ==="
cargo test --release -p hermes-router-gateway --test bench_usage -- --ignored --nocapture
if ($LASTEXITCODE -ne 0) {
    Write-Error "性能预算未达标或基准失败(退出码 $LASTEXITCODE)"
    exit 1
}
Write-Host '=== 性能预算 PASS(阈值见 bench_usage.rs 表) ==='
