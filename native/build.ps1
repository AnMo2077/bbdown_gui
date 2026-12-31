[CmdletBinding()]
param(
    [string]$Toolchain = "stable-gnu",
    [switch]$SkipTests,
    [switch]$TestOnly,
    [switch]$Portable
)

$ErrorActionPreference = "Stop"

$cargoBin = Join-Path $env:USERPROFILE ".cargo\bin"
if (Test-Path $cargoBin) {
    $env:PATH = "$cargoBin;$env:PATH"
}

# This GPUI Kit setup uses MinGW plus Windows SDK fxc.exe for D3D11 shaders.
# Pass -Toolchain stable-msvc when Visual Studio Build Tools are installed.
if ($Toolchain -eq "stable-gnu") {
    if ($env:MINGW_BIN) {
        $mingwBin = $env:MINGW_BIN
    } else {
        $mingwBin = Join-Path $env:USERPROFILE "dev\mingw\mingw64\bin"
    }
    if (Test-Path $mingwBin) {
        $env:PATH = "$mingwBin;$env:PATH"
    }
    if (-not $env:GPUI_FXC_PATH) {
        $fxc = Join-Path $env:USERPROFILE "dev\rustup\fxc.exe"
        if (Test-Path $fxc) {
            $env:GPUI_FXC_PATH = $fxc
        }
    }
}

# MinGW dlltool can have trouble with non-ASCII output paths.
if (-not $env:CARGO_TARGET_DIR) {
    $env:CARGO_TARGET_DIR = Join-Path $env:USERPROFILE "dev\bili-gpui-target"
}

Write-Host "Toolchain: $Toolchain"
Write-Host "Target:    $env:CARGO_TARGET_DIR"
Write-Host "Portable:  $Portable"

if ($Portable) {
    $requiredFiles = @(
        "BBDown.exe", "ffmpeg.exe", "aria2c.exe", "curl.exe",
        "curl-ca-bundle.crt", "libcurl-x64.dll",
        "avcodec-61.dll", "avdevice-61.dll", "avfilter-10.dll",
        "avformat-61.dll", "avutil-59.dll", "postproc-58.dll",
        "swresample-5.dll", "swscale-8.dll"
    )
    $repositoryRoot = Split-Path -Parent $PSScriptRoot
    $missing = $requiredFiles | Where-Object {
        -not (Test-Path -LiteralPath (Join-Path $repositoryRoot $_))
    }
    if ($missing) {
        throw "Portable build is missing: $($missing -join ', '). Run scripts\\fetch-binaries.ps1 first."
    }
}

Push-Location $PSScriptRoot
try {
    if (-not $SkipTests) {
        & cargo "+$Toolchain" test --bin BiliDownloader
        if ($LASTEXITCODE -ne 0) {
            throw "Rust unit tests failed"
        }
    }

    if ($TestOnly) {
        return
    }

    $buildArgs = @("+$Toolchain", "build", "--release")
    if ($Portable) {
        $buildArgs += @("--features", "portable")
    }
    & cargo @buildArgs
    if ($LASTEXITCODE -ne 0) {
        throw "Release build failed"
    }

    $releaseExe = Join-Path $env:CARGO_TARGET_DIR "release\BiliDownloader.exe"
    if (-not (Test-Path $releaseExe)) {
        throw "Build artifact not found: $releaseExe"
    }

    $dist = Join-Path $PSScriptRoot "dist"
    New-Item -ItemType Directory -Force -Path $dist | Out-Null
    $outputName = if ($Portable) { "BiliDownloader-portable.exe" } else { "BiliDownloader.exe" }
    $outputPath = Join-Path $dist $outputName
    Copy-Item $releaseExe $outputPath -Force
    Write-Host "Built: $outputPath"
}
finally {
    Pop-Location
}
