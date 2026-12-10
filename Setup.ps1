param(
    [switch]$BuildOnly,
    [switch]$RuntimeOnly
)

$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
Set-Location -LiteralPath $PSScriptRoot

if ($BuildOnly -and $RuntimeOnly) {
    throw 'Choose either -BuildOnly or -RuntimeOnly.'
}

$bundle = Join-Path $PSScriptRoot 'dist'
$runtime = Join-Path $bundle 'runtime'
$downloads = Join-Path $PSScriptRoot '.local\downloads'
New-Item -ItemType Directory -Force $runtime, $downloads | Out-Null

function Get-VerifiedModelFile($Name, $Hash) {
    $target = Join-Path $runtime $Name
    if ((Test-Path -LiteralPath $target) -and (Get-FileHash -LiteralPath $target).Hash -eq $Hash) {
        return
    }

    Write-Host "Downloading $Name"
    $source = 'https://huggingface.co/thura2/freococo-myanmar-asr-onnx/resolve/e5041e673745d9fcd62872710820c22d8ccb9307'
    $staged = Join-Path $downloads $Name
    Invoke-WebRequest "$source/$Name" -UseBasicParsing -OutFile $staged
    if ((Get-FileHash -LiteralPath $staged).Hash -ne $Hash) {
        throw "The SHA-256 checksum for $Name did not match."
    }
    Copy-Item -LiteralPath $staged -Destination $target -Force
}

if (-not $RuntimeOnly) {
    if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
        throw 'Install 64-bit Rust from https://rustup.rs/ and the MSVC C++ Build Tools, then reopen PowerShell.'
    }
    cargo build --locked --release --target x86_64-pc-windows-msvc
    if ($LASTEXITCODE -ne 0) { throw 'Cargo build failed.' }
    Copy-Item -LiteralPath 'target\x86_64-pc-windows-msvc\release\myanmar-srt.exe' -Destination $bundle -Force
}

if (-not $BuildOnly) {
    Get-VerifiedModelFile 'freococo.onnx' '07f445eb6fd7b558e3d59accd8bdbd579f4af13ef15cd2efb8d271eca0209a3c'
    Get-VerifiedModelFile 'vocab.json' '5154e188dec1e665f0d6411f003ba91bbdf62757f45c5188f39d018e058a4e8e'

    if (-not (Test-Path -LiteralPath (Join-Path $runtime 'onnxruntime.dll'))) {
        Write-Host 'Downloading ONNX Runtime 1.22.0'
        $archive = Join-Path $downloads 'onnxruntime.zip'
        $expanded = Join-Path $downloads 'onnxruntime'
        Invoke-WebRequest 'https://github.com/microsoft/onnxruntime/releases/download/v1.22.0/onnxruntime-win-x64-1.22.0.zip' -UseBasicParsing -OutFile $archive
        Expand-Archive -LiteralPath $archive -DestinationPath $expanded -Force
        $ortFolder = Join-Path $expanded 'onnxruntime-win-x64-1.22.0'
        Get-ChildItem -LiteralPath (Join-Path $ortFolder 'lib') -Filter '*.dll' |
            Copy-Item -Destination $runtime -Force
    }

    if (-not (Test-Path -LiteralPath (Join-Path $runtime 'ffmpeg.exe'))) {
        Write-Host 'Downloading FFmpeg Essentials'
        $archive = Join-Path $downloads 'ffmpeg.zip'
        $expanded = Join-Path $downloads 'ffmpeg'
        Invoke-WebRequest 'https://www.gyan.dev/ffmpeg/builds/ffmpeg-release-essentials.zip' -UseBasicParsing -OutFile $archive
        Expand-Archive -LiteralPath $archive -DestinationPath $expanded -Force
        $ffmpeg = Get-ChildItem -LiteralPath $expanded -Filter 'ffmpeg.exe' -Recurse | Select-Object -First 1
        if (-not $ffmpeg) { throw 'FFmpeg Essentials archive did not contain ffmpeg.exe.' }
        Copy-Item -LiteralPath $ffmpeg.FullName -Destination $runtime -Force
    }
}

$executable = Join-Path $bundle 'myanmar-srt.exe'
if (Test-Path -LiteralPath $executable) {
    Write-Host "Launch $executable"
} else {
    Write-Host "Runtime is ready in $runtime. Place myanmar-srt.exe in $bundle."
}
