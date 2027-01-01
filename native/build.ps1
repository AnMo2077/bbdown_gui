[CmdletBinding()]
param(
    [string]$Toolchain = "stable-gnu",
    [switch]$SkipTests,
    [switch]$TestOnly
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

$requiredFiles = @(
    "BBDown.exe", "ffmpeg.exe", "aria2c.exe", "curl.exe", "curl-ca-bundle.crt"
)
$repositoryRoot = Split-Path -Parent $PSScriptRoot
$missing = $requiredFiles | Where-Object {
    -not (Test-Path -LiteralPath (Join-Path $repositoryRoot $_))
}
if (@(Get-ChildItem -LiteralPath $repositoryRoot -Filter "*.dll" -File).Count -eq 0) {
    $missing += "*.dll"
}
if ($missing) {
    throw "Portable build is missing: $($missing -join ', '). Run scripts\fetch-binaries.ps1 first."
}
$dllNames = @(Get-ChildItem -LiteralPath $repositoryRoot -Filter "*.dll" -File | Sort-Object -Property Name | ForEach-Object { $_.Name })
$assetNames = @($requiredFiles) + @($dllNames)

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
    $buildArgs += @("--features", "portable")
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
    $outputPath = Join-Path $dist "BiliDownloader-portable.exe"
    $temporaryOutput = "$outputPath.tmp"
    Copy-Item -LiteralPath $releaseExe -Destination $temporaryOutput -Force

    # Append bundled tools as a PE overlay instead of mapping them from the exe image.
    # Warm starts then map only the small launcher and avoid loading ~330 MB of tools.
    $stream = [System.IO.File]::Open(
        $temporaryOutput,
        [System.IO.FileMode]::Open,
        [System.IO.FileAccess]::Write,
        [System.IO.FileShare]::None
    )
    try {
        $stream.Seek(0, [System.IO.SeekOrigin]::End) | Out-Null
        [int64]$totalBytes = 0
        foreach ($name in $assetNames) {
            $source = Join-Path $repositoryRoot $name
            if (-not (Test-Path -LiteralPath $source -PathType Leaf)) {
                throw "Portable build asset is missing: $name"
            }
            $inputStream = [System.IO.File]::OpenRead($source)
            try {
                $inputStream.CopyTo($stream, 1048576)
                $totalBytes += $inputStream.Length
            }
            finally {
                $inputStream.Dispose()
            }
        }
        $magic = [System.Text.Encoding]::ASCII.GetBytes("BDBUNDL1")
        $stream.Write($magic, 0, $magic.Length)
        $sizeBytes = [BitConverter]::GetBytes([int64]$totalBytes)
        $stream.Write($sizeBytes, 0, $sizeBytes.Length)
        $stream.Flush()
    }
    finally {
        $stream.Dispose()
    }
    Move-Item -LiteralPath $temporaryOutput -Destination $outputPath -Force
    $outputSize = (Get-Item -LiteralPath $outputPath).Length
    Write-Host "Built: $outputPath ($outputSize bytes, bundled assets: $totalBytes bytes)"
}
finally {
    Pop-Location
}
