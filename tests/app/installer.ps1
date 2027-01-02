# Installs the app, opens it as tests/app/window.ps1 does, installs it again while it is open,
# then uninstalls it:
#
#     tests/app/installer.ps1 <installer.exe> <picture.png>

param(
    [Parameter(Mandatory)] [string] $Installer,
    [Parameter(Mandatory)] [string] $Picture
)

$ErrorActionPreference = 'Stop'

$folder = Join-Path $env:LOCALAPPDATA 'Programs/BathynomOS'
$app = Join-Path $folder 'bathynomos-companion.exe'
$shortcut = Join-Path $env:APPDATA 'Microsoft/Windows/Start Menu/Programs/BathynomOS.lnk'
$entry = 'HKCU:/Software/Microsoft/Windows/CurrentVersion/Uninstall/BathynomOS'

function Wait-Until([scriptblock] $Condition, [string] $Otherwise) {
    $end = (Get-Date).AddSeconds(60)
    while (-not (& $Condition)) {
        if ((Get-Date) -gt $end) { throw $Otherwise }
        Start-Sleep -Milliseconds 500
    }
}

function Install {
    $process = Start-Process -FilePath (Resolve-Path $Installer) -ArgumentList '/S' -PassThru -Wait
    if ($process.ExitCode -ne 0) { throw "the installer ended with $($process.ExitCode)" }
    foreach ($path in $app, $shortcut, $entry) {
        if (-not (Test-Path $path)) { throw "$path is missing" }
    }
}

Install
& (Join-Path $PSScriptRoot 'window.ps1') $app $Picture

$open = Start-Process -FilePath $app -PassThru
Wait-Until { $open.Refresh(); $open.MainWindowHandle -ne 0 } 'the app has no window'
$left = New-Item -ItemType File (Join-Path $folder 'left.dll')
Install
if (-not $open.HasExited) { throw 'the app is still open' }
if (Test-Path $left) { throw 'a file of the version before is still there' }

Start-Process -FilePath (Join-Path $folder 'uninstall.exe') -ArgumentList '/S'
# It goes on in a copy of itself.
Wait-Until { -not (Test-Path $entry) } 'the app is still installed'
foreach ($path in $folder, "$folder.old", $shortcut) {
    if (Test-Path $path) { throw "$path is still there" }
}
if (-not (Test-Path (Join-Path $env:LOCALAPPDATA 'BathynomOS'))) { throw 'the settings are gone' }
