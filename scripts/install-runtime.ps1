param(
    [string] $OutputDir = (Join-Path $PSScriptRoot '../src-tauri/target/installer-payload')
)

$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$env:PSModulePath = "$PSHOME\Modules;$env:PSModulePath"
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)

$runtimeDir = $OutputDir
$workDir = Join-Path $PSScriptRoot '../src-tauri/target/installer-cache'
New-Item -ItemType Directory -Path $workDir, $runtimeDir -Force | Out-Null
Add-Type -AssemblyName System.IO.Compression.FileSystem

function Test-ArchiveHash([string] $Path, [string] $Expected) {
    $stream = [IO.File]::OpenRead((Resolve-Path -LiteralPath $Path).Path)
    $sha256 = [Security.Cryptography.SHA256]::Create()
    try {
        return ([BitConverter]::ToString($sha256.ComputeHash($stream)).Replace('-', '') -eq $Expected)
    } finally {
        $sha256.Dispose()
        $stream.Dispose()
    }
}

function Get-VerifiedDownload([string] $Url, [string] $Sha256) {
    $target = Join-Path $workDir ([IO.Path]::GetFileName(([Uri]$Url).AbsolutePath))
    if ((Test-Path -LiteralPath $target) -and (Test-ArchiveHash $target $Sha256)) {
        return $target
    }
    Invoke-WebRequest -Uri $Url -OutFile $target -UseBasicParsing -TimeoutSec 300
    if (!(Test-ArchiveHash $target $Sha256)) {
        throw "SHA-256 mismatch for $([IO.Path]::GetFileName($target))"
    }
    return $target
}

function Install-VideoTools {
    $destination = Join-Path $runtimeDir 'ffmpeg'
    $marker = Join-Path $destination 'version.txt'
    if ((Test-Path -LiteralPath $marker) -and (Get-Content -LiteralPath $marker) -eq '9.1' -and
        (Test-Path -LiteralPath (Join-Path $destination 'ffmpeg.exe')) -and
        (Test-Path -LiteralPath (Join-Path $destination 'ffprobe.exe'))) { return }

    $archive = Get-VerifiedDownload 'https://github.com/GyanD/codexffmpeg/releases/download/9.1/ffmpeg-9.1-essentials_build.zip' 'b9bbbb3acece000cbeec994f856649354e52c773807841e78908374b24d658fd'
    $zip = [IO.Compression.ZipFile]::OpenRead($archive)
    try {
        New-Item -ItemType Directory -Path $destination -Force | Out-Null
        foreach ($file in 'bin/ffmpeg.exe', 'bin/ffprobe.exe', 'LICENSE') {
            $entry = $zip.GetEntry("ffmpeg-9.1-essentials_build/$file")
            if ($null -eq $entry) { throw "Missing FFmpeg file: $file" }
            [IO.Compression.ZipFileExtensions]::ExtractToFile($entry, (Join-Path $destination $entry.Name), $true)
        }
        Set-Content -LiteralPath $marker -Value '9.1' -Encoding Ascii
    } finally {
        $zip.Dispose()
    }
}

function Install-QuotaRuntime {
    $destination = Join-Path $runtimeDir 'python'
    $marker = Join-Path $destination 'version.txt'
    if ((Test-Path -LiteralPath $marker) -and (Get-Content -LiteralPath $marker) -eq '3.14.11' -and
        (Test-Path -LiteralPath (Join-Path $destination 'python.exe'))) { return }

    $archive = Get-VerifiedDownload 'https://www.python.org/ftp/python/3.14.11/python-3.14.11-embed-amd64.zip' '52b9775fe08eb7344068fb2ea161482cd78fdccbbe921603271cd60aaaec5964'
    New-Item -ItemType Directory -Path $destination -Force | Out-Null
    $zip = [IO.Compression.ZipFile]::OpenRead((Resolve-Path -LiteralPath $archive).Path)
    try {
        foreach ($entry in $zip.Entries) {
            if ($entry.Name -ne $entry.FullName) { throw "Unexpected Python archive entry: $($entry.FullName)" }
            [IO.Compression.ZipFileExtensions]::ExtractToFile($entry, (Join-Path $destination $entry.Name), $true)
        }
    } finally {
        $zip.Dispose()
    }
    Set-Content -LiteralPath $marker -Value '3.14.11' -Encoding Ascii
}

function Install-CpuSensors {
    $msi = Get-VerifiedDownload 'https://github.com/claudiopi/thermi/releases/download/v0.11.0/thermi-0.11.0-x64.msi' '3453f4b4b2ff4d0c2c27d254cfd94c70e7a492658b46e583740bc8d169d92aea'
    Copy-Item -LiteralPath $msi -Destination (Join-Path $runtimeDir 'thermi-x64.msi') -Force
    $driver = Get-VerifiedDownload 'https://github.com/namazso/PawnIO.Setup/releases/download/2.2.0/PawnIO_setup.exe' '1f519a22e47187f70a1379a48ca604981c4fcf694f4e65b734aaa74a9fba3032'
    Copy-Item -LiteralPath $driver -Destination (Join-Path $runtimeDir 'PawnIO_setup.exe') -Force
}

Install-VideoTools
Install-QuotaRuntime
Install-CpuSensors
