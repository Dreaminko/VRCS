[CmdletBinding()]
param(
    [ValidatePattern('^\d+\.\d+\.\d+(-[0-9A-Za-z.-]+)?$')]
    [string]$Version,
    [ValidateSet('stable', 'nightly')][string]$Channel = 'stable',
    [string]$BuildDate,
    [string]$SourceSha,
    [string]$ReleaseNotesFile,
    [string]$RepoRoot = (Join-Path $PSScriptRoot '..'),
    [switch]$SkipInstall,
    [switch]$SkipTests,
    [switch]$KeepOpenVrCache
)

$ErrorActionPreference = "Stop"
$repoRoot = [System.IO.Path]::GetFullPath($RepoRoot)
$tauriConfigPath = Join-Path $repoRoot "apps\desktop\src-tauri\tauri.conf.json"
$tauriReleaseConfigTemplatePath = Join-Path $repoRoot "apps\desktop\src-tauri\tauri.release.conf.json"
$generatedTauriConfigPath = Join-Path $repoRoot "apps\desktop\src-tauri\tauri.release.generated.conf.json"
$generatedTauriConfigArgument = "src-tauri/tauri.release.generated.conf.json"
$cargoManifestPath = Join-Path $repoRoot "apps\desktop\src-tauri\Cargo.toml"
$cliManifestPath = Join-Path $repoRoot "apps\cli\Cargo.toml"
$desktopPackagePath = Join-Path $repoRoot "apps\desktop\package.json"
$coreManifestPath = Join-Path $repoRoot "core\Cargo.toml"
$defaultTargetRoot = Join-Path $repoRoot ".build"
$artifactRoot = Join-Path $repoRoot "release-artifacts"
$tauriConfig = Get-Content -LiteralPath $tauriConfigPath -Raw | ConvertFrom-Json
if ([string]::IsNullOrWhiteSpace($env:TAURI_SIGNING_PRIVATE_KEY)) { throw "TAURI_SIGNING_PRIVATE_KEY is required for release builds" }
if ([string]::IsNullOrWhiteSpace($env:TAURI_UPDATER_PUBLIC_KEY)) { throw "TAURI_UPDATER_PUBLIC_KEY is required for release builds" }
$baseVersion = $tauriConfig.version
if ($Channel -eq 'nightly') {
    $dateSuffix = $BuildDate.Replace('-', '')
    if ($BuildDate -cnotmatch '^\d{4}-\d{2}-\d{2}$' -or
        $SourceSha -cnotmatch '^[0-9a-f]{40}$' -or
        $Version -cnotmatch "^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)-nightly\.$dateSuffix$") {
        throw 'Nightly builds require a matching version, build date, and full source SHA'
    }
    $actualSha = & git -C $repoRoot rev-parse HEAD
    if ($LASTEXITCODE -ne 0 -or $actualSha -cne $SourceSha) {
        throw "Nightly checkout does not match source SHA $SourceSha"
    }
    $cargoVersion = (Select-String -LiteralPath $cargoManifestPath -Pattern '^version = "(.+)"$').Matches[0].Groups[1].Value
    $cliVersion = (Select-String -LiteralPath $cliManifestPath -Pattern '^version = "(.+)"$').Matches[0].Groups[1].Value
    $desktopPackageVersion = (Get-Content -LiteralPath $desktopPackagePath -Raw | ConvertFrom-Json).version
    $coreVersion = (Select-String -LiteralPath $coreManifestPath -Pattern '^version = "(.+)"$').Matches[0].Groups[1].Value

    foreach ($actual in @($cargoVersion, $cliVersion, $desktopPackageVersion, $coreVersion)) {
        if ($actual -cne $baseVersion) {
            throw "Release base version mismatch: Tauri contains $baseVersion but a project manifest contains $actual"
        }
    }
} else {
    if (-not $Version) { $Version = $baseVersion }
    if ($Version -cne $baseVersion) {
        throw "Stable release version $Version does not match Tauri version $baseVersion"
    }
    & node (Join-Path $PSScriptRoot "release-metadata.mjs") check-version $Version $repoRoot
    if ($LASTEXITCODE -ne 0) { throw "Release version check failed" }
}

function Assert-NonEmptyFile {
    param([Parameter(Mandatory)][string]$Path)

    $file = Get-Item -LiteralPath $Path -ErrorAction SilentlyContinue
    if (-not $file -or $file.Length -eq 0) {
        throw "Expected a non-empty file: $Path"
    }
}

function Write-ReleaseTauriConfig {
    param(
        [Parameter(Mandatory)][string]$TemplatePath,
        [Parameter(Mandatory)][string]$DestinationPath,
        [Parameter(Mandatory)][string]$PublicKey,
        [string]$CliBinaryPath
    )

    $releaseConfig = Get-Content -LiteralPath $TemplatePath -Raw | ConvertFrom-Json
    if ($Channel -eq 'nightly') {
        $releaseConfig | Add-Member -Force -NotePropertyName "version" -NotePropertyValue $Version
    }
    if (-not [string]::IsNullOrWhiteSpace($CliBinaryPath)) {
        $releaseConfig.bundle.resources | Add-Member -Force -NotePropertyName $CliBinaryPath -NotePropertyValue "vrcs.exe"
    }
    $releaseConfig | Add-Member -Force -NotePropertyName "plugins" -NotePropertyValue ([PSCustomObject]@{
        updater = [PSCustomObject]@{
            pubkey = $PublicKey
            endpoints = @("https://github.com/Dreaminko/VRCS/releases/latest/download/latest.json")
        }
    })
    $releaseConfigJson = $releaseConfig | ConvertTo-Json -Depth 10
    $utf8WithoutBom = New-Object System.Text.UTF8Encoding($false)
    [System.IO.File]::WriteAllText($DestinationPath, $releaseConfigJson, $utf8WithoutBom)
}

function Invoke-ReleaseBuild {
    param(
        [Parameter(Mandatory)]
        [string]$Label,
        [string[]]$Features = @()
    )

    $buildTargetRoot = $defaultTargetRoot
    $bundleRoot = Join-Path $buildTargetRoot "release\bundle\nsis"

    $arguments = @(
        "--workspace", "apps/desktop",
        "run", "tauri", "--",
        "build"
    )
    if ($Features.Count -gt 0) {
        $arguments += @("--features", ($Features -join ","))
    }
    $arguments += @(
        "--config", $generatedTauriConfigArgument,
        "--bundles", "nsis",
        "--", "--locked"
    )

    $previousCargoTargetDir = [Environment]::GetEnvironmentVariable("CARGO_TARGET_DIR", "Process")
    try {
        $env:CARGO_TARGET_DIR = $buildTargetRoot
        $resolvedBundleRoot = [System.IO.Path]::GetFullPath($bundleRoot)
        $resolvedTargetRoot = [System.IO.Path]::GetFullPath($buildTargetRoot).TrimEnd('\') + '\'
        if (-not $resolvedBundleRoot.StartsWith($resolvedTargetRoot, [System.StringComparison]::OrdinalIgnoreCase)) {
            throw "Bundle cleanup path is outside the build target"
        }
        if (Test-Path -LiteralPath $resolvedBundleRoot) {
            Remove-Item -LiteralPath $resolvedBundleRoot -Recurse -Force
        }
        New-Item -ItemType Directory -Path $bundleRoot -Force | Out-Null

        Write-Host "Building $Label release"
        & npm @arguments | Out-Host
        if ($LASTEXITCODE -ne 0) { throw "$Label Tauri NSIS build failed" }
    }
    finally {
        [Environment]::SetEnvironmentVariable("CARGO_TARGET_DIR", $previousCargoTargetDir, "Process")
    }

    $desktopExecutable = Join-Path $buildTargetRoot "release\vrcs-desktop.exe"
    if (-not (Test-Path -LiteralPath $desktopExecutable -PathType Leaf)) {
        throw "Built desktop executable not found: $desktopExecutable"
    }
    $selfTestLogId = [Guid]::NewGuid().ToString("N")
    $selfTestStdout = Join-Path ([System.IO.Path]::GetTempPath()) "vrcs-self-test-$selfTestLogId.stdout.log"
    $selfTestStderr = Join-Path ([System.IO.Path]::GetTempPath()) "vrcs-self-test-$selfTestLogId.stderr.log"
    try {
        $selfTest = Start-Process -FilePath $desktopExecutable -ArgumentList "--release-self-test" -PassThru -WindowStyle Hidden `
            -RedirectStandardOutput $selfTestStdout -RedirectStandardError $selfTestStderr
        $exited = $selfTest.WaitForExit(120000)
        if (-not $exited) {
            try { $selfTest.Kill() } catch {}
            try { $selfTest.WaitForExit(5000) | Out-Null } catch {}
        }
        if (-not $exited -or $selfTest.ExitCode -ne 0) {
            foreach ($logStream in @(
                @{ Name = "stdout"; Path = $selfTestStdout },
                @{ Name = "stderr"; Path = $selfTestStderr }
            )) {
                if (Test-Path -LiteralPath $logStream.Path -PathType Leaf) {
                    $content = (Get-Content -LiteralPath $logStream.Path -Raw).Trim()
                    if (-not [string]::IsNullOrWhiteSpace($content)) {
                        Write-Host "[$Label self-test $($logStream.Name)]`n$content"
                    }
                }
            }
            if (-not $exited) {
                throw "$Label release self-test timed out after 120 seconds"
            }
            throw "$Label release self-test failed with exit code $($selfTest.ExitCode)"
        }
    }
    finally {
        Remove-Item -LiteralPath $selfTestStdout, $selfTestStderr -Force -ErrorAction SilentlyContinue
    }

    $installers = @(Get-ChildItem -LiteralPath $bundleRoot -Filter "*.exe" -File)
    if ($installers.Count -ne 1) {
        throw "Expected exactly one NSIS installer in $bundleRoot, found $($installers.Count)"
    }
    $installer = $installers[0]
    Assert-NonEmptyFile $installer.FullName

    $installerSignature = "$($installer.FullName).sig"
    Assert-NonEmptyFile $installerSignature

    New-Item -ItemType Directory -Path $artifactRoot -Force | Out-Null
    $artifactName = "VRCS-$Version-windows-x64.exe"
    $artifactPath = Join-Path $artifactRoot $artifactName
    $signaturePath = "$artifactPath.sig"
    Copy-Item -LiteralPath $installer.FullName -Destination $artifactPath -Force
    Copy-Item -LiteralPath $installerSignature -Destination $signaturePath -Force
    Assert-NonEmptyFile $artifactPath
    Assert-NonEmptyFile $signaturePath

    $checksumPath = "$artifactPath.sha256"
    if ($Channel -eq 'nightly') {
        $hash = Get-FileHash -LiteralPath $artifactPath -Algorithm SHA256
        "$($hash.Hash.ToLowerInvariant())  $artifactName" | Set-Content -LiteralPath $checksumPath -Encoding ascii
        Assert-NonEmptyFile $checksumPath
    }
    # Stable builds let release-metadata.mjs validate the package and write the checksum.

    return [PSCustomObject]@{
        ArtifactName = $artifactName
        ArtifactPath = $artifactPath
        SignaturePath = $signaturePath
        ChecksumPath = $checksumPath
    }
}

$previousReleaseCargoTargetDir = [Environment]::GetEnvironmentVariable("CARGO_TARGET_DIR", "Process")
Push-Location $repoRoot
try {
    $env:CARGO_TARGET_DIR = $defaultTargetRoot
    # OpenVR's CMake cache cannot be reused after a generator or toolchain change.
    if (-not $KeepOpenVrCache) {
        & cargo clean --manifest-path $cargoManifestPath -p openvr_sys
        if ($LASTEXITCODE -ne 0) { throw "OpenVR build cache cleanup failed" }
    }
    # Build the thin console `vrcs.exe` (zero vrcs-core duplication) so NSIS installs it beside vrcs-desktop.exe.
    $env:CARGO_TARGET_DIR = $defaultTargetRoot
    & cargo build --manifest-path $cliManifestPath --release --locked
    if ($LASTEXITCODE -ne 0) { throw "Thin CLI (vrcs.exe) release build failed" }
    $builtCliExecutable = Join-Path $defaultTargetRoot "release\vrcs.exe"
    Assert-NonEmptyFile $builtCliExecutable

    Write-ReleaseTauriConfig `
        -TemplatePath $tauriReleaseConfigTemplatePath `
        -DestinationPath $generatedTauriConfigPath `
        -PublicKey $env:TAURI_UPDATER_PUBLIC_KEY `
        -CliBinaryPath $builtCliExecutable

    if (-not $SkipInstall) {
        & npm ci
        if ($LASTEXITCODE -ne 0) { throw "npm ci failed" }
    }

    if (-not $SkipTests) {
        & (Join-Path $repoRoot 'scripts/test-core.ps1') -Vulkan
        if ($LASTEXITCODE -ne 0) { throw "Rust Core tests failed" }
        & npm --workspace apps/desktop test
        if ($LASTEXITCODE -ne 0) { throw "Frontend tests failed" }
        & cargo test --manifest-path $cargoManifestPath --features vulkan
        if ($LASTEXITCODE -ne 0) { throw "Desktop Rust tests failed" }
    }

    $releaseBuilds = @(Invoke-ReleaseBuild -Label "standard" -Features @("vulkan"))
    $metadataPath = & (Join-Path $PSScriptRoot "write-release-metadata.ps1") `
        -Version $Version -ArtifactRoot $artifactRoot -Channel $Channel -BuildDate $BuildDate -SourceSha $SourceSha -NotesFile $ReleaseNotesFile
    Assert-NonEmptyFile $metadataPath

    $releaseArtifacts = @($releaseBuilds | ForEach-Object {
        $_.ArtifactPath
        $_.SignaturePath
        $_.ChecksumPath
    }) + $metadataPath
}
finally {
    [Environment]::SetEnvironmentVariable("CARGO_TARGET_DIR", $previousReleaseCargoTargetDir, "Process")
    if (Test-Path -LiteralPath $generatedTauriConfigPath) {
        Remove-Item -LiteralPath $generatedTauriConfigPath -Force
    }
    Pop-Location
}

Write-Host "Release packages ready"
foreach ($artifact in $releaseArtifacts) {
    Write-Host "  $artifact"
}
