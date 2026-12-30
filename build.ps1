param(
    [switch]$Install,
    [string]$GameDir = ""
)

$ErrorActionPreference = "Stop"
$RepoRoot = $PSScriptRoot
Set-Location $RepoRoot

Write-Host "=== Building SUPER-HEXAGON-OVERDRIVE (32-bit version.dll) ===" -ForegroundColor Cyan
cargo +1.85.0-i686-pc-windows-gnu build --release

$Dll = Join-Path $RepoRoot "target\release\version.dll"
if (-not (Test-Path $Dll)) {
    throw "Build succeeded but $Dll not found!"
}

$Info = Get-Item $Dll
Write-Host ("Built: {0} ({1:N0} bytes)" -f $Info.FullName, $Info.Length) -ForegroundColor Green

if ($Install) {
    if ([string]::IsNullOrWhiteSpace($GameDir)) {
        $Candidates = @(
            "C:\Program Files (x86)\Steam\steamapps\common\Super Hexagon",
            "C:\Program Files\Steam\steamapps\common\Super Hexagon",
            "D:\SteamLibrary\steamapps\common\Super Hexagon",
            "C:\Gry\Steam\steamapps\common\Super Hexagon"
        )
        foreach ($c in $Candidates) {
            if (Test-Path (Join-Path $c "SuperHexagon.exe")) {
                $GameDir = $c
                break
            }
        }
    }
    if ([string]::IsNullOrWhiteSpace($GameDir) -or -not (Test-Path $GameDir)) {
        throw "Super Hexagon folder not found. Pass -GameDir '<path to Super Hexagon>'."
    }
    Copy-Item -Force $Dll (Join-Path $GameDir "version.dll")
    Write-Host "Installed version.dll into $GameDir" -ForegroundColor Green
}
