[CmdletBinding()]
param()

$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"
# Node can pass module paths from a different PowerShell version.
if ($env:OS -eq "Windows_NT") {
    $env:PSModulePath = "$PSHOME\Modules;$env:PSModulePath"
}

$manifestPath = [IO.Path]::GetFullPath([IO.Path]::Combine($PSScriptRoot, "..", "core", "assets", "llama-runtime.json"))
$manifest = Get-Content -LiteralPath $manifestPath -Raw -Encoding UTF8 | ConvertFrom-Json
$asset = $manifest.assets | Where-Object { $_.os -eq "windows" -and $_.arch -eq "x86_64" -and $_.backend -eq "vulkan" } | Select-Object -First 1
if (-not $asset) { throw "Missing windows/x86_64/vulkan entry in $manifestPath" }

$release = $manifest.version
$checksum = $asset.sha256
$archive = Join-Path ([System.IO.Path]::GetTempPath()) "vrcs-llama-$release-vulkan.zip"
$destination = [IO.Path]::GetFullPath([IO.Path]::Combine($PSScriptRoot, "..", "apps", "desktop", "src-tauri", "resources", "qwen-runtime"))
$marker = Join-Path $destination "version.txt"
$required = @($asset.required_files)
if ((Test-Path -LiteralPath $marker) -and (Get-Content -LiteralPath $marker -Raw).Trim() -eq $checksum) {
    if (@($required | Where-Object { -not (Test-Path -LiteralPath (Join-Path $destination $_)) }).Count -eq 0) { return }
}

function Invoke-DownloadWithRetry {
    param(
        [Parameter(Mandatory)][string]$Uri,
        [Parameter(Mandatory)][string]$OutFile,
        [int]$TimeoutSec = 60
    )

    for ($attempt = 1; $attempt -le 3; $attempt++) {
        try {
            Invoke-WebRequest -Uri $Uri -OutFile $OutFile -TimeoutSec $TimeoutSec
            if (-not (Test-Path -LiteralPath $OutFile -PathType Leaf) -or (Get-Item -LiteralPath $OutFile).Length -eq 0) {
                throw "Downloaded file was empty"
            }
            return
        }
        catch {
            Remove-Item -LiteralPath $OutFile -Force -ErrorAction SilentlyContinue
            if ($attempt -eq 3) { throw }
            Start-Sleep -Seconds 2
        }
    }
}

if (-not (Test-Path -LiteralPath $archive) -or (Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash.ToLowerInvariant() -ne $checksum) {
    Write-Host "Downloading Qwen ASR runtime ($release, Vulkan + CPU)"
    Invoke-DownloadWithRetry -Uri $asset.url -OutFile $archive -TimeoutSec 300
}
if ((Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash.ToLowerInvariant() -ne $checksum) {
    throw "Qwen ASR runtime archive failed SHA256 verification"
}

New-Item -ItemType Directory -Path $destination -Force | Out-Null
Add-Type -AssemblyName System.IO.Compression.FileSystem
$zip = [System.IO.Compression.ZipFile]::OpenRead($archive)
try {
    foreach ($entry in $zip.Entries) {
        $name = $entry.Name
        if ($name -eq "llama-server.exe" -or $name -eq "LICENSE-LLVM-OpenMP" -or
            $name -match '^(ggml.*|llama|llama-common|llama-server-impl|mtmd|libomp)\.dll$') {
            [System.IO.Compression.ZipFileExtensions]::ExtractToFile($entry, (Join-Path $destination $name), $true)
        }
    }
}
finally { $zip.Dispose() }
$licensePath = Join-Path $destination "LICENSE"
$licenseChecksum = if ($manifest.license -and $manifest.license.sha256) { $manifest.license.sha256.ToLowerInvariant() } else { "" }
if ([string]::IsNullOrWhiteSpace($licenseChecksum)) {
    throw "Missing license.sha256 in $manifestPath"
}
Invoke-DownloadWithRetry -Uri $manifest.license.url -OutFile $licensePath
if ((Get-FileHash -LiteralPath $licensePath -Algorithm SHA256).Hash.ToLowerInvariant() -ne $licenseChecksum) {
    Remove-Item -LiteralPath $licensePath -Force -ErrorAction SilentlyContinue
    throw "Qwen ASR runtime LICENSE failed SHA256 verification"
}
Set-Content -LiteralPath $marker -Value $checksum -Encoding ascii
Write-Host "Qwen ASR runtime ready: $release"
