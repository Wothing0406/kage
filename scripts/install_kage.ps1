<#
.SYNOPSIS
  Cài đặt Kage (Mèo Mướp Pixel Dynamic Island) thành ứng dụng chạy nền khởi động cùng Windows.
.DESCRIPTION
  - Copy file thực thi độc lập Kage.exe vào %LocalAppData%\Kage\Kage.exe
  - Bật tự khởi động cùng Windows (HKCU\Software\Microsoft\Windows\CurrentVersion\Run\Kage)
  - Tạo shortcut ngoài Start Menu & Desktop
  - Cập nhật start_with_windows = true trong %AppData%\KageIsland\config.json
#>
$ErrorActionPreference = "Stop"

$Root = Split-Path -Parent $PSScriptRoot
$SrcExe = Join-Path $Root "target\release\kage.exe"
if (-not (Test-Path $SrcExe)) {
    throw "Chưa tìm thấy $SrcExe — hãy chạy 'cargo build --release' trước."
}

$InstallDir = Join-Path $env:LOCALAPPDATA "Kage"
$DstExe = Join-Path $InstallDir "Kage.exe"

# Dừng tiến trình Kage cũ nếu đang chạy
Get-Process kage -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
Start-Sleep -Milliseconds 300

New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
Copy-Item -Path $SrcExe -Destination $DstExe -Force

# Đăng ký khởi động cùng Windows (HKCU Run)
$RunKey = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run"
Set-ItemProperty -Path $RunKey -Name "Kage" -Value "`"$DstExe`""

# Đồng bộ cấu hình start_with_windows = true
$CfgDir = Join-Path $env:APPDATA "KageIsland"
$CfgPath = Join-Path $CfgDir "config.json"
New-Item -ItemType Directory -Force -Path $CfgDir | Out-Null
if (Test-Path $CfgPath) {
    $json = Get-Content $CfgPath -Raw | ConvertFrom-Json
    $json.start_with_windows = $true
    $json | ConvertTo-Json -Depth 6 | Set-Content -Path $CfgPath -Encoding UTF8
}

# Tạo Shortcut trong Start Menu và Desktop
$Wsh = New-Object -ComObject WScript.Shell
$StartMenu = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs\Kage.lnk"
$Desktop = Join-Path ([Environment]::GetFolderPath("Desktop")) "Kage.lnk"
foreach ($lnk in @($StartMenu, $Desktop)) {
    $sc = $Wsh.CreateShortcut($lnk)
    $sc.TargetPath = $DstExe
    $sc.WorkingDirectory = $InstallDir
    $sc.Description = "Kage — Mèo Mướp Pixel Dynamic Island (Google Dev Neo)"
    $sc.Save()
}

Write-Output "INSTALLED_EXE=$DstExe"
Write-Output "AUTOSTART_REG=$((Get-ItemProperty -Path $RunKey -Name 'Kage').Kage)"
Write-Output "SHORTCUT_DESKTOP=$Desktop"
Write-Output "SHORTCUT_STARTMENU=$StartMenu"
