# ============================================================================
# Upstream capability probe (FULL_V1 T0.3): probe the test upstream's protocol
# support so the live test matrix (历史任务书 section 10.4 / Appendix A)
# can be filled with facts. Reads HERMES_ROUTER_TEST_API_KEY / HERMES_ROUTER_TEST_API_BASE /
# HERMES_ROUTER_TEST_MODEL from .env. Never prints the key.
# Usage: powershell -File scripts/probe_upstream.ps1
# ============================================================================
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

$envMap = @{}
Get-Content (Join-Path $root '.env') | ForEach-Object {
  if ($_ -match '^\s*([A-Z0-9_]+)\s*=\s*(.*)\s*$') { $envMap[$matches[1]] = $matches[2] }
}
$key   = $envMap['HERMES_ROUTER_TEST_API_KEY']
$base  = $envMap['HERMES_ROUTER_TEST_API_BASE']
$model = $envMap['HERMES_ROUTER_TEST_MODEL']
if (-not $key -or -not $base) { Write-Error 'HERMES_ROUTER_TEST_API_KEY / HERMES_ROUTER_TEST_API_BASE missing in .env'; exit 1 }
if (-not $model) { $model = 'agnes-2.0-flash' }
# Anthropic-protocol root: strip a trailing /v1 from the OpenAI-style base.
$anthropicRoot = ($base.TrimEnd('/') -replace '/v1$', '')

function Probe([string]$name, [string]$method, [string]$url, [hashtable]$headers, [object]$bodyObj) {
  $status = $null; $snippet = ''
  try {
    $args = @{ Uri = $url; Method = $method; Headers = $headers; UseBasicParsing = $true; TimeoutSec = 60 }
    if ($bodyObj -ne $null) {
      $json = $bodyObj | ConvertTo-Json -Depth 8
      $args.ContentType = 'application/json'
      $args.Body = $json
    }
    $resp = Invoke-WebRequest @args
    $status = [int]$resp.StatusCode
    $snippet = $resp.Content
  } catch {
    $r = $_.Exception.Response
    if ($r) {
      $status = [int]$r.StatusCode
      try { $snippet = (New-Object IO.StreamReader($r.GetResponseStream())).ReadToEnd() } catch { $snippet = '' }
    } else { $status = -1; $snippet = $_.Exception.Message }
  }
  if ($snippet -and $snippet.Length -gt 220) { $snippet = $snippet.Substring(0, 220) }
  $snippet = ($snippet -replace "`n", ' ' -replace "`r", '')
  Write-Host ("{0,-28} {1,-5} -> {2,-4} {3}" -f $name, $method, $status, $snippet)
  return $status
}

$authOai = @{ Authorization = "Bearer $key" }
Write-Host "=== upstream probe: $base (model=$model) ==="

# 1) chat/completions minimal
$s1 = Probe 'chat/completions' 'POST' "$base/chat/completions" $authOai @{
  model = $model; messages = @(@{ role = 'user'; content = 'reply with the single word: pong' }); max_tokens = 16
}

# 2) chat/completions + tools (function calling)
$s2 = Probe 'chat+tools' 'POST' "$base/chat/completions" $authOai @{
  model = $model
  messages = @(@{ role = 'user'; content = 'What is the weather in SF? Use the tool.' })
  tools = @(@{ type = 'function'; function = @{
    name = 'get_weather'; description = 'Get current weather'
    parameters = @{ type = 'object'; properties = @{ city = @{ type = 'string' } }; required = @('city') }
  } })
  tool_choice = 'auto'
  max_tokens = 100
}

# 3) chat/completions stream (SSE)
$s3 = $null
try {
  $req = [Net.HttpWebRequest]::Create("$base/chat/completions")
  $req.Method = 'POST'; $req.ContentType = 'application/json'
  $req.Headers.Add('Authorization', "Bearer $key")
  $body = @{ model = $model; stream = $true; stream_options = @{ include_usage = $true }
    messages = @(@{ role = 'user'; content = 'count to three' }); max_tokens = 30 } | ConvertTo-Json -Depth 6
  $buf = [Text.Encoding]::UTF8.GetBytes($body)
  $req.ContentLength = $buf.Length
  $rs = $req.GetRequestStream(); $rs.Write($buf, 0, $buf.Length); $rs.Close()
  $resp = $req.GetResponse()
  $s3 = [int]$resp.StatusCode
  $reader = New-Object IO.StreamReader($resp.GetResponseStream())
  $lines = @(); for ($i = 0; $i -lt 12 -and -not $reader.EndOfStream; $i++) { $lines += $reader.ReadLine() }
  $resp.Close()
  $sample = ($lines | Select-Object -First 4) -join ' | '
  Write-Host ("{0,-28} {1,-5} -> {2,-4} {3}" -f 'chat stream SSE', 'POST', $s3, $sample)
} catch {
  $r = $_.Exception.Response
  if ($r) { $s3 = [int]$r.StatusCode } else { $s3 = -1 }
  Write-Host ("{0,-28} {1,-5} -> {2,-4} (stream probe failed)" -f 'chat stream SSE', 'POST', $s3)
}

# 4) Responses API (OpenAI)
$s4 = Probe 'responses (OpenAI)' 'POST' "$base/responses" $authOai @{
  model = $model; input = 'reply with the single word: pong'; max_output_tokens = 16; store = $false
}

# 5) Anthropic Messages protocol
$anthHeaders = @{ 'x-api-key' = $key; 'anthropic-version' = '2023-06-01' }
$s5 = Probe 'v1/messages (Anthropic)' 'POST' "$anthropicRoot/v1/messages" $anthHeaders @{
  model = $model; max_tokens = 16; messages = @(@{ role = 'user'; content = 'reply with the single word: pong' })
}

# 6) models list
$s6 = Probe 'models list' 'GET' "$base/models" $authOai $null

Write-Host ''
Write-Host '=== conclusions (fill 历史任务书 Appendix A) ==='
Write-Host ("chat_completions_basic : {0}" -f ($s1 -eq 200))
Write-Host ("tools                  : {0}" -f ($s2 -eq 200))
Write-Host ("stream_sse             : {0}" -f ($s3 -eq 200))
Write-Host ("responses_api          : {0} (status {1})" -f ($s4 -eq 200), $s4)
Write-Host ("anthropic_messages     : {0} (status {1})" -f ($s5 -eq 200), $s5)
