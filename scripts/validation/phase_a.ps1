# phase_a.ps1 — Phase A 执行器入口(thin wrapper;UTF-8 BOM)。
# 用法: powershell -File scripts/validation/phase_a.ps1 -Task T0 [-Filter X-] [-Keep] [-Release] [-All]
param(
    [string]$Task = "T0",
    [string]$Filter = "",
    [switch]$Keep,
    [switch]$Release,
    [switch]$All
)
$repo = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
$node = (Get-Command node -ErrorAction Stop).Source
$argv = @("$repo\scripts\validation\phase_a.mjs", "--task", $(if ($All) { "all" } else { $Task }))
if ($Filter -ne "") { $argv += @("--filter", $Filter) }
if ($Keep) { $argv += "--keep" }
if ($Release) { $argv += "--release" }
& $node @argv
exit $LASTEXITCODE
