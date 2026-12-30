# Install the city files that come as a separate archive into the game's data folder, on Windows.
# macOS and Linux have tools/install_city.sh.
#   powershell -ExecutionPolicy Bypass -File tools\install_city.ps1 [ARCHIVE]
# Without ARCHIVE it takes the one that this version of the game needs from the Downloads folder.
# With -Target it only prints the folder that this version's city belongs in. install.ps1 asks it
# that way.
param([string]$Archive, [switch]$Target)
$ErrorActionPreference = 'Stop'

function Test-Sums([string]$Folder) {
    $walker = $false
    $moves = $false
    foreach ($part in 'city', 'gardens', 'greenhouse', 'walk') {
        $sums = Join-Path $Folder "$part\SHA256SUMS"
        if (-not (Test-Path -LiteralPath $sums)) {
            if ($part -eq 'greenhouse') { continue }
            return $false
        }
        foreach ($line in Get-Content -LiteralPath $sums -Encoding UTF8) {
            $expected, $name = $line -split '  ', 2
            $file = Join-Path (Join-Path $Folder $part) $name
            if (-not (Test-Path -LiteralPath $file)) { return $false }
            if ((Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash -ne $expected) { return $false }
            if ($part -eq 'walk') {
                if ($name -eq 'figures/Tidewarden-Bevy.glb') { $walker = $true }
                if ($name -eq 'figures/m04-moves.glb') { $moves = $true }
            }
        }
    }
    return ($walker -and $moves)
}

$root = Split-Path -Parent $PSScriptRoot
$source = Get-Content -Raw -LiteralPath (Join-Path $root 'crates\aetherfall\src\home\art\city.rs')
$pin = [regex]::Match($source, 'folder_in_data: "(release-[A-Za-z0-9._-]+)/city"')
if (-not $pin.Success) { throw 'cannot read which city this version of the game needs' }
$release = $pin.Groups[1].Value
$data = Join-Path $env:APPDATA 'aetherfall'
# Not named $target: PowerShell ignores case, so that would be the -Target switch.
$cityFolder = Join-Path $data $release
if ($Target) {
    Write-Output $cityFolder
    exit 0
}
if (-not $Archive) {
    $Archive = Join-Path $HOME "Downloads\aetherfall-city-$($release.Split('-')[-1]).zip"
}

if (Test-Path -LiteralPath $cityFolder) {
    if (-not (Test-Sums $cityFolder)) {
        throw "$cityFolder is incomplete or changed. Move it away and run this again."
    }
    Write-Host "install-city: already installed and complete: $cityFolder"
    exit 0
}
if (-not (Test-Path -LiteralPath $Archive)) { throw "no archive at $Archive" }

New-Item -ItemType Directory -Force -Path $data | Out-Null
# Unpacked beside its final place, so that the last step is one rename.
$unpacked = Join-Path $data ('.install-city.' + [guid]::NewGuid())
try {
    Write-Host "install-city: unpacking $Archive"
    Expand-Archive -LiteralPath $Archive -DestinationPath $unpacked
    $folders = @(Get-ChildItem -LiteralPath $unpacked -Force)
    if ($folders.Count -ne 1 -or $folders[0].Name -ne $release) {
        throw "$Archive does not hold $release, the city that this version of the game needs"
    }
    Write-Host 'install-city: checking every file'
    if (-not (Test-Sums (Join-Path $unpacked $release))) {
        throw 'the archive is damaged: download it again'
    }
    # Move-Item would put the city inside a folder that appeared meanwhile.
    if (Test-Path -LiteralPath $cityFolder) {
        throw "$cityFolder appeared while this run was unpacking. Run this again: it checks that city."
    }
    Move-Item -LiteralPath (Join-Path $unpacked $release) -Destination $cityFolder
}
finally {
    if (Test-Path -LiteralPath $unpacked) { Remove-Item -LiteralPath $unpacked -Recurse -Force }
}
Write-Host "install-city: installed in $cityFolder"
