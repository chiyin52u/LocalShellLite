# 正式签名前检查 SignPath 配置。缺少真实凭据时立即失败，避免把未签名安装包当成正式发布文件。
$ErrorActionPreference = "Stop"

$required = [ordered]@{
    SIGNPATH_API_TOKEN                     = $env:SIGNPATH_API_TOKEN
    SIGNPATH_ORGANIZATION_ID               = $env:SIGNPATH_ORGANIZATION_ID
    SIGNPATH_PROJECT_SLUG                  = $env:SIGNPATH_PROJECT_SLUG
    SIGNPATH_SIGNING_POLICY_SLUG           = $env:SIGNPATH_SIGNING_POLICY_SLUG
    SIGNPATH_ARTIFACT_CONFIGURATION_SLUG   = $env:SIGNPATH_ARTIFACT_CONFIGURATION_SLUG
}

$missing = @()
$placeholders = @()

foreach ($name in $required.Keys) {
    $value = [string]$required[$name]
    if ([string]::IsNullOrWhiteSpace($value)) {
        $missing += $name
        continue
    }
    if ($value -match "^(REPLACE_ME|YOUR_|<.*>|TODO)") {
        $placeholders += $name
    }
}

if ($missing.Count -gt 0 -or $placeholders.Count -gt 0) {
    if ($missing.Count -gt 0) {
        Write-Host "缺少 SignPath 配置: $($missing -join ', ')"
    }
    if ($placeholders.Count -gt 0) {
        Write-Host "SignPath 配置仍是占位符: $($placeholders -join ', ')"
    }
    throw "SignPath 尚未完成配置。请按 docs/windows-signing.md 填写 GitHub Secrets 和 Variables。正式发布不会上传未签名安装包。"
}

$policy = [string]$env:SIGNPATH_SIGNING_POLICY_SLUG
if ($policy -match "(?i)test") {
    throw "正式发布必须使用正式签名策略，不能使用测试策略 '$policy'。请把 SIGNPATH_SIGNING_POLICY_SLUG 改成 SignPath 后台的正式策略 slug。"
}

Write-Host "SignPath 配置检查通过。"
Write-Host "organization-id=$($env:SIGNPATH_ORGANIZATION_ID)"
Write-Host "project-slug=$($env:SIGNPATH_PROJECT_SLUG)"
Write-Host "signing-policy-slug=$policy"
Write-Host "artifact-configuration-slug=$($env:SIGNPATH_ARTIFACT_CONFIGURATION_SLUG)"
