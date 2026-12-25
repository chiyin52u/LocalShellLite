# 仅发布已验证签名的安装包。已有 Release 时保留原说明，只上传或覆盖安装包。
$ErrorActionPreference = "Stop"

$tagName = $env:TAG_NAME
$installerPath = $env:SIGNED_INSTALLER_PATH

if ([string]::IsNullOrWhiteSpace($tagName)) {
    throw "缺少 TAG_NAME"
}
if ([string]::IsNullOrWhiteSpace($installerPath) -or -not (Test-Path -LiteralPath $installerPath)) {
    throw "找不到已签名安装包: $installerPath"
}

$signature = Get-AuthenticodeSignature -LiteralPath $installerPath
if ($signature.Status -ne "Valid") {
    throw "拒绝发布未通过签名验证的安装包: Status=$($signature.Status)"
}

$previousNativePreference = $PSNativeCommandUseErrorActionPreference
$PSNativeCommandUseErrorActionPreference = $false
gh release view $tagName --json name,body,isDraft,isPrerelease,tagName | Out-Null
$releaseExists = ($LASTEXITCODE -eq 0)
$PSNativeCommandUseErrorActionPreference = $previousNativePreference

if ($releaseExists) {
    Write-Host "已存在 Release '$tagName'，保留原有说明并上传已签名安装包。"
    gh release upload $tagName $installerPath --clobber
    if ($LASTEXITCODE -ne 0) {
        throw "上传已签名安装包失败"
    }
} else {
    Write-Host "尚未存在 Release '$tagName'，创建首次发布并上传已签名安装包。"
    gh release create $tagName $installerPath --title $tagName --generate-notes --verify-tag
    if ($LASTEXITCODE -ne 0) {
        throw "创建 GitHub Release 失败"
    }
}

Write-Host "已发布已签名安装包到 Release $tagName"
