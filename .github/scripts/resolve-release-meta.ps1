# 解析应用版本，并在正式 Tag 发布时核对 Tag 与版本号一致。
$ErrorActionPreference = "Stop"

$tauriConfigPath = Join-Path $PSScriptRoot "..\..\src-tauri\tauri.conf.json"
if (-not (Test-Path $tauriConfigPath)) {
    throw "找不到 src-tauri/tauri.conf.json"
}

$config = Get-Content -Raw -Path $tauriConfigPath | ConvertFrom-Json
$version = [string]$config.version
$productName = [string]$config.productName

if ([string]::IsNullOrWhiteSpace($version)) {
    throw "tauri.conf.json 缺少 version"
}
if ([string]::IsNullOrWhiteSpace($productName)) {
    throw "tauri.conf.json 缺少 productName"
}

$installerName = "{0}_{1}_x64-setup.exe" -f $productName, $version
$isReleaseTag = $env:GITHUB_REF -like "refs/tags/*"
$tagName = ""
$normalizedTag = ""

if ($isReleaseTag) {
    $tagName = [string]$env:GITHUB_REF_NAME
    $normalizedTag = $tagName -replace "^v", ""
    if ($normalizedTag -ne $version) {
        throw "Git Tag '$tagName' 与应用版本 '$version' 不一致。请先把 package.json、src-tauri/tauri.conf.json 和 src-tauri/Cargo.toml 的版本改成要发布的版本，再推送 Tag。"
    }
}

if ($env:GITHUB_OUTPUT) {
    @(
        "version=$version"
        "product_name=$productName"
        "installer_name=$installerName"
        "is_release_tag=$($isReleaseTag.ToString().ToLowerInvariant())"
        "tag_name=$tagName"
    ) | Add-Content -Path $env:GITHUB_OUTPUT -Encoding utf8NoBOM
}

Write-Host "productName=$productName"
Write-Host "version=$version"
Write-Host "installerName=$installerName"
Write-Host "isReleaseTag=$isReleaseTag"
if ($tagName) {
    Write-Host "tagName=$tagName"
}
