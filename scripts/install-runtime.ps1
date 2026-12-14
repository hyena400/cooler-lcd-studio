param(
    [Parameter(Mandatory = $true)] [string] $InstallDir,
    [switch] $SkipSensors
)

$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)

$runtimeDir = Join-Path $InstallDir 'cooler-lcd-runtime'
$workDir = Join-Path ([IO.Path]::GetTempPath()) "cooler-lcd-setup-$([Guid]::NewGuid().ToString('N'))"
New-Item -ItemType Directory -Path $workDir, $runtimeDir -Force | Out-Null

function Get-VerifiedDownload([string] $Url, [string] $Sha256) {
    $target = Join-Path $workDir ([IO.Path]::GetFileName(([Uri]$Url).AbsolutePath))
    Invoke-WebRequest -Uri $Url -OutFile $target -UseBasicParsing -TimeoutSec 300
    if ((Get-FileHash -LiteralPath $target -Algorithm SHA256).Hash -ne $Sha256) {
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
    Add-Type -AssemblyName System.IO.Compression.FileSystem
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
    Expand-Archive -LiteralPath $archive -DestinationPath $destination -Force
    Set-Content -LiteralPath $marker -Value '3.14.11' -Encoding Ascii
}

function Install-CpuSensors {
    if ((Get-Service -Name 'thermi-sensors' -ErrorAction SilentlyContinue) -and
        (Test-Path -LiteralPath (Join-Path $env:ProgramW6432 'thermi\thermi-cli.exe'))) { return }

    $msi = Get-VerifiedDownload 'https://github.com/claudiopi/thermi/releases/download/v0.11.0/thermi-0.11.0-x64.msi' '3453f4b4b2ff4d0c2c27d254cfd94c70e7a492658b46e583740bc8d169d92aea'
    $install = Start-Process -FilePath "$env:SystemRoot\System32\msiexec.exe" -Verb RunAs -Wait -PassThru `
        -ArgumentList "/i `"$msi`" /norestart"
    if ($install.ExitCode -notin 0, 3010) { throw "Thermi installer exit code: $($install.ExitCode)" }
}

$failures = 0
try {
    $steps = @('Install-VideoTools', 'Install-QuotaRuntime')
    if (!$SkipSensors) { $steps += 'Install-CpuSensors' }
    foreach ($step in $steps) {
        try {
            & $step
            Write-Output "$step OK"
        } catch {
            Write-Output "$step failed. $($_.Exception.Message)"
            $failures++
        }
    }
} finally {
    Remove-Item -LiteralPath $workDir -Recurse -Force -ErrorAction SilentlyContinue
}
exit $failures
