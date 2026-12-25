# 验证 Windows Authenticode 签名。状态必须为 Valid，并检查签名者、证书链和时间戳。
param(
    [Parameter(Mandatory = $true)]
    [string]$Path
)

$ErrorActionPreference = "Stop"

if (-not (Test-Path -LiteralPath $Path)) {
    throw "找不到要验证的文件: $Path"
}

$signature = Get-AuthenticodeSignature -LiteralPath $Path
$signature | Format-List Status, StatusMessage, SignatureType, Path, SignerCertificate, TimeStamperCertificate

if ($signature.Status -ne "Valid") {
    throw "Authenticode 验证失败: Status=$($signature.Status); $($signature.StatusMessage)"
}

if ($null -eq $signature.SignerCertificate) {
    throw "Authenticode 验证失败: 无法读取签名者证书"
}

if ($null -eq $signature.TimeStamperCertificate) {
    throw "Authenticode 验证失败: 缺少时间戳证书"
}

$signer = $signature.SignerCertificate
$timestamper = $signature.TimeStamperCertificate

Write-Host "Signer subject: $($signer.Subject)"
Write-Host "Signer issuer: $($signer.Issuer)"
Write-Host "Signer thumbprint: $($signer.Thumbprint)"
Write-Host "Signer notBefore: $($signer.NotBefore.ToString('u'))"
Write-Host "Signer notAfter: $($signer.NotAfter.ToString('u'))"
Write-Host "Timestamp subject: $($timestamper.Subject)"
Write-Host "Timestamp issuer: $($timestamper.Issuer)"
Write-Host "Timestamp thumbprint: $($timestamper.Thumbprint)"

function Test-CertificateChain {
    param(
        [System.Security.Cryptography.X509Certificates.X509Certificate2]$Certificate,
        [string]$Label
    )

    $chain = New-Object System.Security.Cryptography.X509Certificates.X509Chain
    $chain.ChainPolicy.RevocationMode = [System.Security.Cryptography.X509Certificates.X509RevocationMode]::Online
    $chain.ChainPolicy.RevocationFlag = [System.Security.Cryptography.X509Certificates.X509RevocationFlag]::ExcludeRoot
    $chain.ChainPolicy.VerificationFlags = [System.Security.Cryptography.X509Certificates.X509VerificationFlags]::NoFlag
    $built = $chain.Build($Certificate)
    if (-not $built) {
        $statuses = ($chain.ChainStatus | ForEach-Object { "$($_.Status): $($_.StatusInformation)" }) -join "; "
        throw "$Label 证书链验证失败: $statuses"
    }

    Write-Host "$Label 证书链:"
    foreach ($element in $chain.ChainElements) {
        Write-Host ("  - {0}" -f $element.Certificate.Subject)
    }
}

Test-CertificateChain -Certificate $signer -Label "签名者"
Test-CertificateChain -Certificate $timestamper -Label "时间戳"

Write-Host "Authenticode 验证通过: $Path"
