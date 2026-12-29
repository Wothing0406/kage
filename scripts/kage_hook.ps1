# KageNeko fast non-blocking hook forwarder for Antigravity (~/.gemini/config/hooks.json).
# Reads JSON payload from stdin, forwards to http://127.0.0.1:47821/hook with short timeout, exits 0.
$ErrorActionPreference = 'SilentlyContinue'
$inputJson = [Console]::In.ReadToEnd()
if (-not [string]::IsNullOrWhiteSpace($inputJson)) {
    try {
        Invoke-RestMethod -Uri "http://127.0.0.1:47821/hook" -Method Post -ContentType "application/json; charset=utf-8" -Body $inputJson -TimeoutSec 1 | Out-Null
    } catch {}
}
exit 0
