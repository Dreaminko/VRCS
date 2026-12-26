[CmdletBinding()]
param([string]$Tag)

$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"
$manifestPath = [IO.Path]::GetFullPath([IO.Path]::Combine($PSScriptRoot, "..", "core", "assets", "llama-runtime.json"))
$manifest = Get-Content -LiteralPath $manifestPath -Raw -Encoding UTF8 | ConvertFrom-Json
$oldVersion = $manifest.version
$curlBin = if (Get-Command curl.exe -ErrorAction SilentlyContinue) { "curl.exe" } else { "curl" }

function Get-Sha256Hex {
    param([Parameter(Mandatory)][byte[]]$Bytes)
    $sha = [Security.Cryptography.SHA256]::Create()
    try { return ([BitConverter]::ToString($sha.ComputeHash($Bytes))).Replace("-", "").ToLowerInvariant() }
    finally { $sha.Dispose() }
}

function Invoke-CurlDownload {
    param(
        [Parameter(Mandatory)][string]$Uri,
        [Parameter(Mandatory)][string]$OutFile,
        [int]$TimeoutSec = 300
    )
    & $curlBin -fsSL --max-time $TimeoutSec -o $OutFile $Uri
    if ($LASTEXITCODE -ne 0) {
        throw "curl failed ($LASTEXITCODE) downloading $Uri"
    }
}

if ([string]::IsNullOrWhiteSpace($Tag)) {
    $version = (& $curlBin -fsSL --max-time 30 "https://github.com/ggml-org/llama.cpp/releases/latest/download/nightly-tag.txt").Trim()
    if ($LASTEXITCODE -ne 0 -or [string]::IsNullOrWhiteSpace($version)) {
        throw "Could not resolve latest stable llama.cpp nightly-tag.txt"
    }
}
elseif ($Tag -match '^v\d') {
    $version = (& $curlBin -fsSL --max-time 30 "https://github.com/ggml-org/llama.cpp/releases/download/$Tag/nightly-tag.txt").Trim()
    if ($LASTEXITCODE -ne 0 -or [string]::IsNullOrWhiteSpace($version)) {
        throw "Could not resolve nightly-tag.txt for $Tag"
    }
}
else {
    $version = $Tag.Trim()
}

$lsRemote = (& git ls-remote https://github.com/ggml-org/llama.cpp.git "refs/tags/$version" 2>&1)
if ($LASTEXITCODE -ne 0 -or [string]::IsNullOrWhiteSpace($lsRemote)) {
    throw "Could not resolve commit SHA for tag $version"
}
$commit = ($lsRemote -split '\s+')[0].Trim()
if ($commit -notmatch '^[0-9a-f]{40}$') {
    throw "Unexpected commit SHA for tag ${version}: $commit"
}

$suffixes = @{
    "windows/x86_64/vulkan" = "-bin-win-vulkan-x64.zip"
    "linux/x86_64/cpu"      = "-bin-ubuntu-x64.tar.gz"
    "linux/aarch64/cpu"     = "-bin-ubuntu-arm64.tar.gz"
    "linux/x86_64/vulkan"   = "-bin-ubuntu-vulkan-x64.tar.gz"
    "linux/aarch64/vulkan"  = "-bin-ubuntu-vulkan-arm64.tar.gz"
    "macos/aarch64/metal"   = "-bin-macos-arm64.tar.gz"
}

$tempDir = Join-Path ([IO.Path]::GetTempPath()) ("vrcs-llama-update-" + [Guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Path $tempDir -Force | Out-Null
Add-Type -AssemblyName System.IO.Compression.FileSystem

try {
    $licenseUrl = "https://raw.githubusercontent.com/ggml-org/llama.cpp/$commit/LICENSE"
    $licenseFile = Join-Path $tempDir "LICENSE"
    Invoke-CurlDownload -Uri $licenseUrl -OutFile $licenseFile -TimeoutSec 60
    $licenseBytes = [IO.File]::ReadAllBytes($licenseFile)

    $updatedAssets = @()
    foreach ($entry in $manifest.assets) {
        $key = "$($entry.os)/$($entry.arch)/$($entry.backend)"
        $suffix = $suffixes[$key]
        if (-not $suffix) { throw "Unsupported asset key in manifest: $key" }
        $assetName = "llama-$version$suffix"
        $assetUrl = "https://github.com/ggml-org/llama.cpp/releases/download/$version/$assetName"

        $archiveFile = Join-Path $tempDir $entry.archive_name
        Write-Host "Fetching $assetName ($key)..."
        Invoke-CurlDownload -Uri $assetUrl -OutFile $archiveFile -TimeoutSec 300
        $archiveBytes = (Get-Item -LiteralPath $archiveFile).Length
        $archiveSha = (Get-FileHash -LiteralPath $archiveFile -Algorithm SHA256).Hash.ToLowerInvariant()

        $archiveRoot = $null
        $requiredFiles = @()
        $extraLicenses = @()
        if ($entry.format -eq "zip") {
            $zip = [System.IO.Compression.ZipFile]::OpenRead($archiveFile)
            try {
                $names = @($zip.Entries | ForEach-Object { $_.Name })
                foreach ($req in $entry.required_files) {
                    if ($req -ne "LICENSE" -and $names -notcontains $req) {
                        throw "Archive $assetName is missing required file: $req"
                    }
                    $requiredFiles += $req
                }
                foreach ($lic in $entry.extra_licenses) {
                    $licEntry = $zip.Entries | Where-Object { $_.Name -eq $lic.name } | Select-Object -First 1
                    if (-not $licEntry) { throw "Archive $assetName is missing license: $($lic.name)" }
                    $stream = $licEntry.Open()
                    $ms = [IO.MemoryStream]::new()
                    try {
                        $stream.CopyTo($ms)
                        $bytes = $ms.ToArray()
                        $extraLicenses += [ordered]@{
                            name   = $lic.name
                            bytes  = $bytes.Length
                            sha256 = Get-Sha256Hex -Bytes $bytes
                        }
                    }
                    finally {
                        $ms.Dispose()
                        $stream.Dispose()
                    }
                }
            }
            finally { $zip.Dispose() }
        }
        elseif ($entry.format -eq "tar.gz") {
            $members = @(& tar -tzf $archiveFile)
            if ($LASTEXITCODE -ne 0 -or $members.Count -eq 0) {
                throw "Failed to inspect tar archive $assetName"
            }
            $roots = @($members | ForEach-Object { ($_ -split '/')[0] } | Where-Object { $_ } | Select-Object -Unique)
            if ($roots.Count -ne 1) {
                throw "Expected single top-level directory in $assetName, found: $($roots -join ', ')"
            }
            $archiveRoot = $roots[0]
            foreach ($req in $entry.required_files) {
                if ($members -contains "$archiveRoot/$req") {
                    $requiredFiles += $req
                }
                elseif ($req -match '^(lib[a-z0-9-]+)\.so\.\d+$') {
                    $stem = $Matches[1]
                    $prefix = "$archiveRoot/$stem.so."
                    $match = $members | Where-Object {
                        $_.StartsWith($prefix) -and $_.Substring($prefix.Length) -match '^\d+$'
                    } | Select-Object -First 1
                    if (-not $match) {
                        throw "Archive $assetName is missing required library: $archiveRoot/$req"
                    }
                    $requiredFiles += $match.Substring($archiveRoot.Length + 1)
                }
                elseif ($req -match '^(lib[a-z0-9-]+)\.\d+\.dylib$') {
                    $stem = $Matches[1]
                    $prefix = "$archiveRoot/$stem."
                    $match = $members | Where-Object {
                        $_.StartsWith($prefix) -and $_.Substring($prefix.Length) -match '^\d+\.dylib$'
                    } | Select-Object -First 1
                    if (-not $match) {
                        throw "Archive $assetName is missing required library: $archiveRoot/$req"
                    }
                    $requiredFiles += $match.Substring($archiveRoot.Length + 1)
                }
                else {
                    throw "Archive $assetName is missing required file: $archiveRoot/$req"
                }
            }
        }
        else {
            throw "Unsupported archive format: $($entry.format)"
        }

        $updatedAssets += [ordered]@{
            os             = $entry.os
            arch           = $entry.arch
            backend        = $entry.backend
            url            = $assetUrl
            format         = $entry.format
            archive_name   = $entry.archive_name
            bytes          = $archiveBytes
            sha256         = $archiveSha
            archive_root   = $archiveRoot
            executable     = $entry.executable
            required_files = $requiredFiles
            extra_licenses = $extraLicenses
        }
    }

    $nextManifest = [ordered]@{
        version = $version
        commit  = $commit
        license = [ordered]@{
            name   = "LICENSE"
            bytes  = $licenseBytes.Length
            sha256 = Get-Sha256Hex -Bytes $licenseBytes
            url    = $licenseUrl
        }
        assets  = $updatedAssets
    }
    $json = ($nextManifest | ConvertTo-Json -Depth 10) + [Environment]::NewLine
    [IO.File]::WriteAllText($manifestPath, $json, [Text.UTF8Encoding]::new($false))
    Write-Output "Updated llama-runtime.json: $oldVersion -> $version ($commit)"
}
finally {
    Remove-Item -LiteralPath $tempDir -Recurse -Force -ErrorAction SilentlyContinue
}
