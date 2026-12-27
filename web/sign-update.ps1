#Requires -Version 7.4
# No arguments: verify publisher identity before pushing a release tag.
param([string]$Tag, [string]$Checksums)
$ErrorActionPreference = 'Stop'
$keys = Join-Path $PSScriptRoot '../src/update'
$key = [Security.Cryptography.CngKey]::Open('MeowFollow.UpdateSigner.v1')
$rsa = [Security.Cryptography.RSACng]::new($key)
try {
    $blob = $key.Export([Security.Cryptography.CngKeyBlobFormat]::GenericPublicBlob)
    if ($rsa.KeySize -ne 3072 -or
        [Convert]::ToHexString($blob) -ne [Convert]::ToHexString([IO.File]::ReadAllBytes("$keys/public.blob")) -or
        $rsa.ExportSubjectPublicKeyInfoPem().Replace("`r","").Trim() -cne [IO.File]::ReadAllText("$keys/public.pem").Replace("`r","").Trim()) {
        throw 'Update signing key differs from client public keys'
    }
    if (-not $Tag -and -not $Checksums) { return }
    if ($Tag -cnotmatch '^v(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$') { throw 'Invalid version' }
    $lines = Get-Content -LiteralPath $Checksums -Encoding ascii
    $body = "MeowFollow/1 $Tag`n"
    foreach ($suffix in @('win-x64.zip','linux-x64.tar.gz','macos-universal.zip')) {
        $name = "MeowFollow-$Tag-$suffix"
        $match = @($lines -cmatch "^([a-f0-9]{64})  $([regex]::Escape($name))$")
        if ($match.Count -ne 1) { throw "Missing or ambiguous checksum for $name" }
        $body += $match[0] + "`n"
    }
    $bytes = [Text.Encoding]::ASCII.GetBytes($body)
    $hash = [Security.Cryptography.HashAlgorithmName]::SHA256
    $pad = [Security.Cryptography.RSASignaturePadding]::Pkcs1
    $sig = $rsa.SignData($bytes,$hash,$pad)
    if (-not $rsa.VerifyData($bytes,$sig,$hash,$pad)) { throw 'Signature self-check failed' }
    [Convert]::ToHexString($sig).ToLowerInvariant() + "`n" + $body
} finally {
    $rsa.Dispose()
    $key.Dispose()
}
