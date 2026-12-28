# Creates Dockie.lnk on the Desktop and in the Start Menu.
# Usage (from the repository root, after `cargo build --release`):
#   powershell -ExecutionPolicy Bypass -File scripts\install-shortcut.ps1
param(
    [switch]$DesktopOnly
)

$ErrorActionPreference = 'Stop'

$repo = Split-Path -Parent $PSScriptRoot
$exe = Join-Path $repo 'target\release\dockie.exe'
if (-not (Test-Path -LiteralPath $exe)) {
    throw "Cannot find $exe. Build it first: cargo build --release"
}
$icon = Join-Path $repo 'assets\dockie.ico'
$shell = New-Object -ComObject WScript.Shell

function New-DockieShortcut([string]$path) {
    $dir = Split-Path -Parent $path
    if (-not (Test-Path -LiteralPath $dir)) {
        New-Item -ItemType Directory -Path $dir -Force | Out-Null
    }
    $shortcut = $shell.CreateShortcut($path)
    $shortcut.TargetPath = $exe
    $shortcut.WorkingDirectory = $repo
    $shortcut.Description = 'Dockie — легкий браузер на Servo'
    if (Test-Path -LiteralPath $icon) {
        $shortcut.IconLocation = "$icon,0"
    }
    $shortcut.Save()
    Write-Output "Created $path"
}

$desktop = [Environment]::GetFolderPath('Desktop')
New-DockieShortcut (Join-Path $desktop 'Dockie.lnk')

if (-not $DesktopOnly) {
    $programs = [Environment]::GetFolderPath('Programs')
    New-DockieShortcut (Join-Path $programs 'Dockie.lnk')
}
