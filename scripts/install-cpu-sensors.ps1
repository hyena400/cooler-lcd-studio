param([string] $FailureMessage)

$ErrorActionPreference = 'Stop'
try {
    $driverExe = Join-Path $PSScriptRoot 'PawnIO_setup.exe'
    $driverKey = 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\PawnIO'
    $installed = Get-ItemPropertyValue -LiteralPath $driverKey -Name DisplayVersion -ErrorAction SilentlyContinue
    $version = $null
    if (![version]::TryParse($installed, [ref]$version) -or $version -lt [version]'2.2.0') {
        $driver = Start-Process -FilePath $driverExe -ArgumentList '-install', '-silent' -Verb RunAs -WindowStyle Hidden -Wait -PassThru
        if ($driver.ExitCode -notin 0, 3010) { throw "PawnIO exit code: $($driver.ExitCode)" }
    }

    $msi = Join-Path $PSScriptRoot 'thermi-x64.msi'
    $sensors = Start-Process -FilePath "$env:SystemRoot\System32\msiexec.exe" -Verb RunAs -Wait -PassThru `
        -ArgumentList "/i `"$msi`" /passive /norestart SENSORSONLY=1"
    if ($sensors.ExitCode -notin 0, 3010) { throw "Thermi exit code: $($sensors.ExitCode)" }
} catch {
    Add-Type -AssemblyName System.Windows.Forms
    [void][Windows.Forms.MessageBox]::Show("$FailureMessage`n`n$($_.Exception.Message)", 'Cooler LCD Studio')
    exit 1
}
