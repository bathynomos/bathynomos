# Puts the app for Windows in a folder that does not exist yet, with the parts of Qt and of the
# compiler's runtime that it uses:
#
#     tools/app/windows.ps1 <folder with the programs> <folder>
#
# qmake and windeployqt, in PATH, say where Qt is.

param(
    [Parameter(Mandatory)] [string] $Built,
    [Parameter(Mandatory)] [string] $Folder
)

$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true

New-Item -ItemType Directory $Folder | Out-Null
foreach ($program in 'bathynomos-companion', 'bathynomos-prepare-disc') {
    Copy-Item (Join-Path $Built "$program.exe") $Folder
}

# Windows has Direct3D and its compiler. The texts of Qt are not shown.
$pages = Join-Path $PSScriptRoot '../../app/bathynomos-companion/qml'
windeployqt --release --no-translations --no-compiler-runtime --no-opengl-sw `
    --no-system-d3d-compiler --no-system-dxc-compiler --qmldir $pages `
    (Join-Path $Folder 'bathynomos-companion.exe')

$vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio/Installer/vswhere.exe'
$runtimes = & $vswhere -latest -find 'VC/Redist/MSVC/*/x64/Microsoft.VC*.CRT'
Copy-Item (Join-Path (@($runtimes)[-1]) '*.dll') $Folder

$lists = New-Item -ItemType Directory (Join-Path $Folder 'licenses/qt')
$qt = qmake -query QT_INSTALL_PREFIX
foreach ($module in 'qtbase', 'qtdeclarative', 'qtsvg') {
    $list = Get-ChildItem (Join-Path $qt 'sbom') | Where-Object Name -Match "^$module-[\d.]+\.spdx$"
    Copy-Item $list.FullName (Join-Path $lists "$module.spdx")
}
