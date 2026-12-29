# Safely installs KageNeko's Stop hook into ~/.gemini/config/hooks.json (backs up existing file first).
$ErrorActionPreference = 'Stop'
$cfgDir = Join-Path $env:USERPROFILE ".gemini\config"
New-Item -ItemType Directory -Force -Path $cfgDir | Out-Null
$hooksPath = Join-Path $cfgDir "hooks.json"
$hookScript = (Resolve-Path (Join-Path $PSScriptRoot "kage_hook.ps1")).Path

if (Test-Path $hooksPath) {
    $backup = "$hooksPath.bak"
    Copy-Item $hooksPath $backup -Force
    Write-Output "BACKUP=$backup"
    $data = Get-Content $hooksPath -Raw | ConvertFrom-Json
} else {
    $data = [pscustomobject]@{}
}

$kageEntry = [pscustomobject]@{
    type    = "command"
    command = "powershell -NoProfile -NonInteractive -ExecutionPolicy Bypass -File `"$hookScript`""
}

if (-not $data.PSObject.Properties['Stop']) {
    $data | Add-Member -NotePropertyName 'Stop' -NotePropertyValue @($kageEntry)
} else {
    $existing = @($data.Stop)
    if (-not ($existing | Where-Object { $_.command -like "*kage_hook.ps1*" })) {
        $data.Stop = $existing + $kageEntry
    }
}

$data | ConvertTo-Json -Depth 10 | Set-Content -Path $hooksPath -Encoding UTF8
Write-Output "HOOK_INSTALLED=$hooksPath"
