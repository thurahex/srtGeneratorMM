$ErrorActionPreference = 'Stop'

$executable = Join-Path $PSScriptRoot 'dist\myanmar-srt.exe'
if (-not (Test-Path -LiteralPath $executable -PathType Leaf)) {
    throw 'Build dist\myanmar-srt.exe with Setup.ps1 -BuildOnly first.'
}

$release = Join-Path $PSScriptRoot '.local\release'
$stage = Join-Path $release ([Guid]::NewGuid().ToString('N'))
$stageDist = Join-Path $stage 'dist'
New-Item -ItemType Directory -Path $stageDist -Force | Out-Null
Copy-Item -LiteralPath $executable -Destination $stageDist
foreach ($file in @('Setup.ps1', 'LICENSE', 'SECURITY.md')) {
    Copy-Item -LiteralPath (Join-Path $PSScriptRoot $file) -Destination $stage
}

@'
@echo off
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0Setup.ps1" -RuntimeOnly
if errorlevel 1 (
    echo.
    echo Setup did not finish. Read the error above and try again.
    pause
    exit /b 1
)
start "" "%~dp0dist\myanmar-srt.exe"
'@ | Set-Content -LiteralPath (Join-Path $stage 'Install Myanmar SRT.cmd') -Encoding Ascii

@'
Myanmar SRT for 64-bit Windows 10 or 11

1. Extract the entire ZIP to a folder you can write to.
2. Double-click Install Myanmar SRT.cmd. Setup downloads the speech model,
   ONNX Runtime, and FFmpeg, then starts the app.
3. For later use, open dist\myanmar-srt.exe. Keep dist\runtime beside it.

The first setup needs an internet connection. Transcription works offline
after setup. Gemini proofreading is optional and requires internet access
and your own Gemini API key. See SECURITY.md for details.
'@ | Set-Content -LiteralPath (Join-Path $stage 'INSTALL.txt') -Encoding Ascii

$asset = Join-Path $release 'Myanmar-SRT-Windows-x64.zip'
Compress-Archive -Path (Join-Path $stage '*') -DestinationPath $asset -Force
Write-Host "GitHub release asset: $asset"
