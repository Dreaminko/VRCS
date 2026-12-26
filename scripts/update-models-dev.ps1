[CmdletBinding()]
param()

$ErrorActionPreference = 'Stop'
$sourceUrl = 'https://models.dev/api.json'
$response = Invoke-WebRequest -Uri $sourceUrl -TimeoutSec 30
$rawBytes = [Text.Encoding]::UTF8.GetBytes($response.Content)
if ($rawBytes.Length -gt 16MB) { throw 'The models.dev catalog exceeds the download limit' }
$catalog = $response.Content | ConvertFrom-Json
$providerIds = @('openai', 'google', 'groq', 'deepseek', 'openrouter', 'alibaba', 'alibaba-cn', 'alibaba-token-plan-cn')
$modelFields = @('modalities', 'limit', 'reasoning', 'reasoning_options', 'temperature', 'structured_output', 'tool_call', 'status', 'canonical_model_id')
$providers = [ordered]@{}
foreach ($providerId in $providerIds) {
    $provider = $catalog.PSObject.Properties[$providerId].Value
    if (-not $provider.models) { throw "Missing provider: $providerId" }
    $models = [ordered]@{}
    foreach ($model in $provider.models.PSObject.Properties) {
        $entry = [ordered]@{}
        foreach ($field in $modelFields) {
            $property = $model.Value.PSObject.Properties[$field]
            if ($null -ne $property) { $entry[$field] = $property.Value }
        }
        $models[$model.Name] = $entry
    }
    $providers[$providerId] = @{ models = $models }
}
$timestamp = [DateTimeOffset]::UtcNow
$snapshot = @{ updated_at = $timestamp.ToUnixTimeSeconds(); providers = $providers } | ConvertTo-Json -Depth 30 -Compress
$lsRemote = (& git ls-remote https://github.com/anomalyco/models.dev.git 'refs/heads/dev' 2>&1)
if ($LASTEXITCODE -ne 0 -or [string]::IsNullOrWhiteSpace($lsRemote)) {
    throw 'Could not resolve commit SHA for anomalyco/models.dev dev branch'
}
$licenseCommit = ($lsRemote -split '\s+')[0].Trim()
if ($licenseCommit -notmatch '^[0-9a-f]{40}$') {
    throw "Unexpected commit SHA for anomalyco/models.dev dev branch: $licenseCommit"
}
$licenseUrl = "https://raw.githubusercontent.com/anomalyco/models.dev/$licenseCommit/LICENSE"
$license = (Invoke-WebRequest -Uri $licenseUrl -TimeoutSec 30).Content
$licenseBytes = [Text.Encoding]::UTF8.GetBytes($license)
$sha = [Security.Cryptography.SHA256]::Create()
try {
    $digest = ([BitConverter]::ToString($sha.ComputeHash($rawBytes))).Replace('-', '').ToLowerInvariant()
    $licenseDigest = ([BitConverter]::ToString($sha.ComputeHash($licenseBytes))).Replace('-', '').ToLowerInvariant()
}
finally { $sha.Dispose() }
$provenance = [ordered]@{
    source         = $sourceUrl
    fetched_at     = $timestamp.ToString('o')
    etag           = [string]$response.Headers['ETag']
    sha256         = $digest
    license_commit = $licenseCommit
    license_url    = $licenseUrl
    license_sha256 = $licenseDigest
} | ConvertTo-Json
$target = [IO.Path]::GetFullPath([IO.Path]::Combine($PSScriptRoot, '..', 'core', 'assets', 'models-dev'))
[IO.Directory]::CreateDirectory($target) | Out-Null
$encoding = [Text.UTF8Encoding]::new($false)
[IO.File]::WriteAllText((Join-Path $target 'catalog.json'), $snapshot + [Environment]::NewLine, $encoding)
[IO.File]::WriteAllText((Join-Path $target 'provenance.json'), $provenance + [Environment]::NewLine, $encoding)
[IO.File]::WriteAllText((Join-Path $target 'LICENSE'), $license, $encoding)
Write-Output "Updated models.dev snapshot ($($providers.Count) providers, $($snapshot.Length) characters)"
