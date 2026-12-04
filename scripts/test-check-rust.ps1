[CmdletBinding()]
param()

$ErrorActionPreference = "Stop"
$testRoot = Join-Path ([System.IO.Path]::GetTempPath()) "vrcs-check-rust-$([Guid]::NewGuid())"
$testScripts = Join-Path $testRoot "scripts"
New-Item -ItemType Directory -Path $testScripts | Out-Null
$checkScript = Join-Path $testScripts "check-rust.ps1"
Copy-Item -LiteralPath (Join-Path $PSScriptRoot "check-rust.ps1") -Destination $checkScript
$script:cargoCalls = [System.Collections.Generic.List[string]]::new()
$script:failCommand = $null
$script:failCallNumber = 0

function cargo {
    $cargoCalls.Add(($args -join " "))
    $global:LASTEXITCODE = if ($args[0] -eq $failCommand -or $cargoCalls.Count -eq $failCallNumber) { 17 } else { 0 }
}

function Assert-Calls {
    param(
        [hashtable]$Arguments,
        [string[]]$ExpectedCalls
    )

    $script:cargoCalls.Clear()
    & $checkScript @Arguments
    if (($script:cargoCalls -join "`n") -cne ($ExpectedCalls -join "`n")) {
        throw "Unexpected cargo calls:`nActual:`n$($script:cargoCalls -join "`n")`nExpected:`n$($ExpectedCalls -join "`n")"
    }
}

try {
    $fmtCall = "fmt --all -- --check"
    $cpuClippyCalls = @(
        "clippy --workspace --all-targets --locked -- -D warnings",
        "clippy -p vrcs-desktop --no-deps --all-targets --locked --features vr-preview -- -D warnings"
    )
    $cpuTestCalls = @("test --workspace --locked")
    $vulkanClippyCoreDesktop = "clippy -p vrcs-core -p vrcs-desktop --no-deps --all-targets --locked --features vulkan -- -D warnings"
    $vulkanClippyScan = "clippy -p player-audio-scan --no-deps --all-targets --locked -- -D warnings"
    $ciVulkanTestCalls = @("test -p vrcs-core --locked --features vulkan asr::qwen_runtime::tests::")
    $ciClippyCalls = @(
        "clippy --workspace --all-targets --locked -- -D warnings",
        "clippy -p vrcs-core -p vrcs-desktop --no-deps --all-targets --locked --features vulkan,vrcs-desktop/vr-preview -- -D warnings"
    )
    $ciTestCalls = $cpuTestCalls + $ciVulkanTestCalls

    Assert-Calls -Arguments @{ Check = "format"; Vulkan = $true } -ExpectedCalls @($fmtCall)
    Assert-Calls -Arguments @{ Check = "clippy" } -ExpectedCalls $cpuClippyCalls
    Assert-Calls -Arguments @{ Check = "test" } -ExpectedCalls $cpuTestCalls
    Assert-Calls -Arguments @{ Check = "clippy"; Vulkan = $true } -ExpectedCalls @($vulkanClippyCoreDesktop, $vulkanClippyScan)
    Assert-Calls -Arguments @{ Check = "test"; Vulkan = $true } -ExpectedCalls @(
        "test -p vrcs-core -p vrcs-desktop --locked --features vulkan",
        "test -p player-audio-scan --locked"
    )

    Assert-Calls -Arguments @{ Check = "format"; Vulkan = $true; CiVulkanOnly = $true } -ExpectedCalls @($fmtCall)
    Assert-Calls -Arguments @{ Check = "clippy"; Vulkan = $true; CiVulkanOnly = $true } -ExpectedCalls @($vulkanClippyCoreDesktop)
    Assert-Calls -Arguments @{ Check = "test"; Vulkan = $true; CiVulkanOnly = $true } -ExpectedCalls $ciVulkanTestCalls
    Assert-Calls -Arguments @{ Check = "all"; Vulkan = $true; CiVulkanOnly = $true } -ExpectedCalls (@($fmtCall, $vulkanClippyCoreDesktop) + $ciVulkanTestCalls)
    Assert-Calls -Arguments @{} -ExpectedCalls (@($fmtCall) + $cpuClippyCalls + $cpuTestCalls)
    Assert-Calls -Arguments @{ Check = "format"; Ci = $true } -ExpectedCalls @($fmtCall)
    Assert-Calls -Arguments @{ Check = "clippy"; Ci = $true } -ExpectedCalls $ciClippyCalls
    Assert-Calls -Arguments @{ Check = "test"; Ci = $true } -ExpectedCalls $ciTestCalls
    Assert-Calls -Arguments @{ Check = "all"; Ci = $true } -ExpectedCalls (@($fmtCall) + $ciClippyCalls + $ciTestCalls)

    foreach ($invalidCiArgs in @(@{ Ci = $true; Vulkan = $true }, @{ Ci = $true; CiVulkanOnly = $true })) {
        $script:cargoCalls.Clear()
        $caughtInvalidCi = $false
        try { & $checkScript @invalidCiArgs }
        catch {
            if ($_.Exception.Message -notlike "*Ci cannot be combined*") { throw }
            $caughtInvalidCi = $true
        }
        if (-not $caughtInvalidCi -or $script:cargoCalls.Count -ne 0) {
            throw "Combined -Ci and Vulkan flags must fail before running Cargo"
        }
    }

    $script:cargoCalls.Clear()
    $caughtMissingVulkan = $false
    try { & $checkScript -Check test -CiVulkanOnly }
    catch {
        if ($_.Exception.Message -notlike "*CiVulkanOnly requires -Vulkan*") { throw }
        $caughtMissingVulkan = $true
    }
    if (-not $caughtMissingVulkan -or $script:cargoCalls.Count -ne 0) {
        throw "CI Vulkan scope must reject CPU checks before running Cargo"
    }

    Push-Location $PSScriptRoot
    try {
        foreach ($failure in @("fmt", "clippy", "test")) {
            $script:cargoCalls.Clear()
            $script:failCommand = $failure
            $expectedCounts = @{ fmt = 1; clippy = 2; test = 4 }
            $locationBefore = (Get-Location).Path
            $caughtFailure = $false
            try { & $checkScript }
            catch {
                if ($_.Exception.Message -notlike "*failed with exit code 17*") { throw }
                $caughtFailure = $true
            }
            if (-not $caughtFailure -or $script:cargoCalls.Count -ne $expectedCounts[$failure]) {
                throw "A failed $failure command must stop subsequent checks"
            }
            if ((Get-Location).Path -ne $locationBefore) { throw "Checks must restore the caller's directory" }
        }

        $script:failCommand = $null
        for ($failedCall = 2; $failedCall -le 3; $failedCall++) {
            $script:cargoCalls.Clear()
            $script:failCallNumber = $failedCall
            $caughtFailure = $false
            $locationBefore = (Get-Location).Path
            try { & $checkScript -Vulkan -CiVulkanOnly }
            catch {
                if ($_.Exception.Message -notlike "*failed with exit code 17*") { throw }
                $caughtFailure = $true
            }
            if (-not $caughtFailure -or $script:cargoCalls.Count -ne $failedCall) {
                throw "A failed CI Vulkan command $failedCall must propagate its failure"
            }
            if ((Get-Location).Path -ne $locationBefore) { throw "CI checks must restore the caller's directory" }
        }

        for ($failedCall = 2; $failedCall -le 5; $failedCall++) {
            $script:cargoCalls.Clear()
            $script:failCallNumber = $failedCall
            $caughtFailure = $false
            $locationBefore = (Get-Location).Path
            try { & $checkScript -Ci }
            catch {
                if ($_.Exception.Message -notlike "*failed with exit code 17*") { throw }
                $caughtFailure = $true
            }
            if (-not $caughtFailure -or $script:cargoCalls.Count -ne $failedCall) {
                throw "A failed -Ci command $failedCall must propagate its failure"
            }
            if ((Get-Location).Path -ne $locationBefore) { throw "CI checks must restore the caller's directory" }
        }
    }
    finally {
        Pop-Location
    }
}
finally {
    $resolvedTestRoot = [System.IO.Path]::GetFullPath($testRoot)
    $tempRoot = [System.IO.Path]::GetFullPath([System.IO.Path]::GetTempPath())
    if (-not $resolvedTestRoot.StartsWith($tempRoot, [System.StringComparison]::OrdinalIgnoreCase)) { throw "Test cleanup path is outside the temporary directory" }
    Remove-Item -LiteralPath $resolvedTestRoot -Recurse -Force
}

# Failure injection must not leave a nonzero native exit code for CI's shell wrapper.
$global:LASTEXITCODE = 0
Write-Host "Rust check script tests passed"
