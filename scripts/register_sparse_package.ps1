# Builds and registers the Kage Windows Sparse Package (`DeviceCapability Name="bluetooth"`).
# Requires Windows 10/11 SDK (makeappx.exe, signtool.exe) and Developer Mode enabled for local dev cert.
param(
    [string]$ExternalLocation = "$env:LOCALAPPDATA\Kage"
)

$ErrorActionPreference = "Stop"
$repoRoot = Split-Path -Parent $PSScriptRoot
$manifestDir = Join-Path $repoRoot "packaging\sparse"
$assetsDir = Join-Path $manifestDir "Assets"
$outDir = Join-Path $env:TEMP "KageSparseBuild"
New-Item -ItemType Directory -Force -Path $assetsDir, $outDir | Out-Null

# 1. Generate minimal clean dark-obsidian logos if missing (required by makeappx.exe).
Add-Type -AssemblyName System.Drawing
foreach ($spec in @(
    @{ Name = "StoreLogo.png"; Size = 50 },
    @{ Name = "Square44x44Logo.png"; Size = 44 },
    @{ Name = "Square150x150Logo.png"; Size = 150 }
)) {
    $path = Join-Path $assetsDir $spec.Name
    if (-not (Test-Path $path)) {
        $bmp = New-Object System.Drawing.Bitmap($spec.Size, $spec.Size)
        $g = [System.Drawing.Graphics]::FromImage($bmp)
        $g.Clear([System.Drawing.Color]::FromArgb(255, 11, 13, 17))
        $pad = [int]($spec.Size * 0.22)
        $sz = $spec.Size - ($pad * 2)
        $brush = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb(255, 66, 133, 244))
        $g.FillRectangle($brush, $pad, $pad, $sz, $sz)
        $g.Dispose()
        $bmp.Save($path, [System.Drawing.Imaging.ImageFormat]::Png)
        $bmp.Dispose()
    }
}

# 2. Locate makeappx.exe and signtool.exe from Windows SDK.
$makeappx = Get-ChildItem "C:\Program Files (x86)\Windows Kits\10\bin" -Filter "makeappx.exe" -Recurse -ErrorAction SilentlyContinue |
    Where-Object { $_.FullName -match '\\x64\\' } | Sort-Object FullName -Descending | Select-Object -First 1
$signtool = Get-ChildItem "C:\Program Files (x86)\Windows Kits\10\bin" -Filter "signtool.exe" -Recurse -ErrorAction SilentlyContinue |
    Where-Object { $_.FullName -match '\\x64\\' } | Sort-Object FullName -Descending | Select-Object -First 1
if (-not $makeappx -or -not $signtool) {
    throw "Windows SDK makeappx.exe / signtool.exe not found."
}

$msixPath = Join-Path $outDir "Kage.msix"
if (Test-Path $msixPath) { Remove-Item $msixPath -Force }
& $makeappx.FullName pack /d $manifestDir /p $msixPath /nv /o | Out-Host
if ($LASTEXITCODE -ne 0) { throw "makeappx failed ($LASTEXITCODE)" }

# 3. Use/create local self-signed dev cert (stored in CurrentUser\My, never committed to git).
$subject = "CN=Wothing0406.Kage"
$cert = Get-ChildItem "Cert:\CurrentUser\My" | Where-Object { $_.Subject -eq $subject } | Select-Object -First 1
if (-not $cert) {
    $cert = New-SelfSignedCertificate -Type Custom -Subject $subject -KeyUsage DigitalSignature `
        -FriendlyName "Kage Local Sparse Dev" -CertStoreLocation "Cert:\CurrentUser\My" `
        -TextExtension @("2.5.29.37={text}1.3.6.1.5.5.7.3.3", "2.5.29.19={text}")
}
$pfxPath = Join-Path $outDir "KageDev.pfx"
$pw = ConvertTo-SecureString -String "kage-local-dev" -Force -AsPlainText
Export-PfxCertificate -Cert $cert -FilePath $pfxPath -Password $pw | Out-Null
& $signtool.FullName sign /fd SHA256 /a /f $pfxPath /p "kage-local-dev" $msixPath | Out-Host
if ($LASTEXITCODE -ne 0) { throw "signtool failed ($LASTEXITCODE)" }
Remove-Item $pfxPath -Force -ErrorAction SilentlyContinue

# 4. Register sparse package pointing at ExternalLocation (%LocalAppData%\Kage).
if (-not (Test-Path (Join-Path $ExternalLocation "Kage.exe"))) {
    throw "Kage.exe not found in $ExternalLocation"
}
$existing = Get-AppxPackage -Name "Wothing0406.Kage" -ErrorAction SilentlyContinue
if ($existing) {
    Remove-AppxPackage -Package $existing.PackageFullName -ErrorAction SilentlyContinue
}

Add-AppxPackage -Path $msixPath -ExternalLocation $ExternalLocation -AllowUnsigned -ErrorAction Stop
Write-Output "REGISTERED=True Package=$((Get-AppxPackage -Name 'Wothing0406.Kage').PackageFullName)"
