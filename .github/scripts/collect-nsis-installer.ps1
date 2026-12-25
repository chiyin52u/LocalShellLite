# 收集唯一的 NSIS 安装包，复制到暂存目录供后续上传和签名。
$ErrorActionPreference = "Stop"

$version = $env:APP_VERSION
$installerName = $env:INSTALLER_NAME
$destinationDir = $env:INSTALLER_STAGING_DIR

if ([string]::IsNullOrWhiteSpace($version) -or [string]::IsNullOrWhiteSpace($installerName)) {
    throw "缺少 APP_VERSION 或 INSTALLER_NAME"
}
if ([string]::IsNullOrWhiteSpace($destinationDir)) {
    $destinationDir = "unsigned-installer"
}

$bundleDir = Join-Path (Get-Location) "src-tauri\target\release\bundle\nsis"
if (-not (Test-Path $bundleDir)) {
    throw "找不到 NSIS 输出目录: $bundleDir"
}

$installers = @(Get-ChildItem -Path $bundleDir -Filter "*-setup.exe" -File)
if ($installers.Count -ne 1) {
    $found = if ($installers.Count -eq 0) { "(无)" } else { ($installers.Name -join ", ") }
    throw "NSIS 目录中应恰好有 1 个安装包，实际找到 $($installers.Count) 个: $found"
}

$installer = $installers[0]
if ($installer.Name -ne $installerName) {
    throw "安装包文件名 '$($installer.Name)' 与预期 '$installerName' 不一致"
}

$expectedToken = "_${version}_"
if ($installer.Name -notlike "*$expectedToken*") {
    throw "安装包文件名 '$($installer.Name)' 未包含版本 $version"
}

New-Item -ItemType Directory -Force -Path $destinationDir | Out-Null
$destination = Join-Path $destinationDir $installer.Name
Copy-Item -Path $installer.FullName -Destination $destination -Force

$hash = Get-FileHash -Path $destination -Algorithm SHA256
Write-Host "Collected installer: $destination"
Write-Host "Size: $($installer.Length) bytes"
Write-Host "SHA256: $($hash.Hash)"

if ($env:GITHUB_OUTPUT) {
    @(
        "installer_path=$destination"
        "installer_sha256=$($hash.Hash)"
    ) | Add-Content -Path $env:GITHUB_OUTPUT -Encoding utf8NoBOM
}
