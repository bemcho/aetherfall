# Install the city files that come as a separate archive into the game's data folder, on Windows.
# macOS and Linux have tools/install_city.sh.
#   powershell -ExecutionPolicy Bypass -File tools\install_city.ps1 [ARCHIVE]
# Without ARCHIVE it takes the one that this version of the game needs from the Downloads folder.
# ARCHIVE may also be a small update that tools\city_updates.txt lists. It holds only what differs
# from an earlier city, and the rest is copied from that city, which must be installed.
# With -BaseArchive that earlier city comes from its own whole archive instead, the one that
# tools\city_archive.txt lists as the base. It is not installed: only what the new city needs stays.
# With -Target it only prints the folder that this version's city belongs in, with -Updates it only
# returns the updates that fit an installed city, and with -Base it only returns the listed base, if
# there is one. install.ps1 asks it that way.
param([string]$Archive, [string]$BaseArchive, [switch]$Target, [switch]$Updates, [switch]$Base)
$ErrorActionPreference = 'Stop'

# As in install.ps1: colours for a person at a console, the same words plain for a log and NO_COLOR.
function Write-InColour([string]$Text, [string]$Colour) {
    if ($env:NO_COLOR -or [Console]::IsOutputRedirected) { Write-Host $Text -NoNewline }
    else { Write-Host $Text -NoNewline -ForegroundColor $Colour }
}

function Say([string]$Text) {
    Write-InColour 'install-city:' Cyan
    Write-Host " $Text"
}

function Say-Done([string]$Text, [string]$Folder) {
    Write-InColour 'install-city:' Cyan
    Write-InColour " $Text" Green
    Write-Host " $Folder"
}

# Without these the player has no figure to walk with.
$walkerFiles = 'walk/figures/Tidewarden-Bevy.glb', 'walk/figures/m04-moves.glb'

function Test-WalkerListed([hashtable]$Listed) {
    return -not ($walkerFiles | Where-Object { -not $Listed.ContainsKey($_) })
}

function Test-Sums([string]$Folder) {
    $listed = @{}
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
            $listed["$part/$name"] = $expected
        }
    }
    return Test-WalkerListed $listed
}

# ---- Updates from an earlier city ----

# The updates to one release: FROM TO NAME SIZE SHA256 on each line. No list means no updates.
function Read-Updates([string]$List, [string]$Release) {
    if (-not (Test-Path -LiteralPath $List)) { return }
    $damaged = 'tools\city_updates.txt is damaged. Get a fresh copy of the game and run this again.'
    $seen = @{}
    foreach ($line in Get-Content -LiteralPath $List -Encoding UTF8) {
        $line = $line.Trim()
        if (-not $line -or $line.StartsWith('#')) { continue }
        $from, $to, $name, $size, $sum = $words = $line -split ' +'
        $bytes = [long]0
        if ($words.Count -ne 5 -or $from -notmatch '^release-[A-Za-z0-9._-]+$' -or
            $to -notmatch '^release-[A-Za-z0-9._-]+$' -or $from -eq $to -or
            # The clean-up in install.ps1 finds downloads by this kind of name.
            $name -notmatch '^aetherfall-city-[A-Za-z0-9._-]+\.zip$' -or
            $size -notmatch '^[0-9]+$' -or -not [long]::TryParse($size, [ref]$bytes) -or
            $sum -cnotmatch '^[0-9a-f]{64}$' -or $seen["$from $to"] -or $seen[$name]) { throw $damaged }
        $seen["$from $to"] = $seen[$name] = $true
        if ($to -eq $Release) {
            [pscustomobject]@{ From = $from; Name = $name; Size = $bytes; Sum = $sum }
        }
    }
}

# The earlier city whose whole archive this version uses, with the update from it. Nothing if the
# listed archive is this version's own city.
function Read-Base([string]$List, [object[]]$Steps) {
    if (-not (Test-Path -LiteralPath $List)) { return }
    $lines = @(Get-Content -LiteralPath $List -Encoding UTF8 | ForEach-Object { $_.Trim() })
    $named = @($lines -match '^base-(release|unpacked-bytes)(\s|$)')
    if (-not $named) { return }
    $damaged = 'tools\city_archive.txt is damaged. Get a fresh copy of the game and run this again.'
    $releases = @($named -match '^base-release\s+release-[A-Za-z0-9._-]+$')
    $sizes = @($named -match '^base-unpacked-bytes\s+0*[1-9][0-9]{0,17}$')
    $files = @($lines -match '^[A-Za-z0-9_][A-Za-z0-9._-]*\s+[0-9]{1,18}\s+[0-9A-Fa-f]{64}$')
    if ($named.Count -ne 2 -or $releases.Count -ne 1 -or $sizes.Count -ne 1 -or -not $files) { throw $damaged }
    $release = ($releases[0] -split '\s+')[1]
    $step = $Steps | Where-Object { $_.From -eq $release }
    if (-not $step) {
        throw "tools\city_updates.txt is damaged: it has no update from $release. Get a fresh copy of the game and run this again."
    }
    # The first file is the whole archive, the others are its pieces.
    $name, $size, $sum = $files[0] -split '\s+'
    if ($name -ne "aetherfall-city-$($release.Split('-')[-1]).zip") { throw $damaged }
    return [pscustomobject]@{
        Release       = $release
        UnpackedBytes = [long]($sizes[0] -split '\s+')[1]
        Name          = $name
        Size          = [long]$size
        Sum           = $sum
        Update        = $step
    }
}

function Test-Link($Item) {
    return [bool]($Item.Attributes -band [IO.FileAttributes]::ReparsePoint)
}

function Test-RealFolder([string]$Path) {
    return (Test-Path -LiteralPath $Path -PathType Container) -and
        -not (Test-Link (Get-Item -LiteralPath $Path -Force))
}

# True for a file that is reached from the folder without any link on the way.
function Test-RealFile([string]$Folder, [string]$Name) {
    $path = $Folder
    foreach ($step in $Name.Split('/')) {
        $path = Join-Path $path $step
        $item = Get-Item -LiteralPath $path -Force -ErrorAction SilentlyContinue
        if (-not $item -or (Test-Link $item)) { return $false }
    }
    return -not $item.PSIsContainer
}

# A name with forward slashes that stays in its folder and that Windows takes as it is written.
function Test-SafeName([string]$Name) {
    foreach ($step in $Name.Split('/')) {
        if ($step -notmatch '^[^\\:*?"<>|\x00-\x1f]*[^\\:*?"<>|\x00-\x1f. ]\z' -or
            $step -match '^(con|prn|aux|nul|com[0-9]|lpt[0-9])(\.|\z)') { return $false }
    }
    return $true
}

function Stop-Damaged([string]$Kind, [string]$Reason) {
    throw "the $Kind is damaged ($Reason). Nothing was installed."
}

function Stop-DamagedUpdate([string]$Reason) {
    Stop-Damaged 'update' $Reason
}

# Unpacks an archive of one release and returns the names of its files, seen from the release's
# folder. $Kind names the archive in a refusal.
function Expand-Release([string]$Path, [string]$Folder, [string]$Release, [string]$Kind) {
    Add-Type -AssemblyName System.IO.Compression, System.IO.Compression.FileSystem
    $zip = [IO.Compression.ZipFile]::OpenRead($Path)
    try {
        foreach ($entry in $zip.Entries) {
            $top, $name = $entry.FullName -split '/', 2
            $isFolder = $entry.FullName.EndsWith('/')
            $isLink = (($entry.ExternalAttributes -shr 16) -band 0xF000) -eq 0xA000
            if ($top -cne $Release -or $isLink -or
                -not (Test-SafeName $entry.FullName.TrimEnd('/'))) { Stop-Damaged $Kind $entry.FullName }
            $file = Join-Path $Folder $entry.FullName
            if ($isFolder) {
                [IO.Directory]::CreateDirectory($file) | Out-Null
                continue
            }
            if (Test-Path -LiteralPath $file) { Stop-Damaged $Kind "$name is in it twice" }
            [IO.Directory]::CreateDirectory((Split-Path -Parent $file)) | Out-Null
            [IO.Compression.ZipFileExtensions]::ExtractToFile($entry, $file)
            $name
        }
    }
    finally { $zip.Dispose() }
}

# The sum of every file that the lists in an unpacked update name.
function Read-CitySums([string]$City) {
    $sums = @{}
    foreach ($part in 'city', 'gardens', 'greenhouse', 'walk') {
        $list = Join-Path $City "$part/SHA256SUMS"
        if (-not (Test-Path -LiteralPath $list -PathType Leaf)) { Stop-DamagedUpdate "no $part/SHA256SUMS" }
        foreach ($line in Get-Content -LiteralPath $list -Encoding UTF8) {
            if ($line -cnotmatch '^([0-9a-f]{64})  (.+)$') { Stop-DamagedUpdate "a line of $part/SHA256SUMS" }
            $sum = $Matches[1]
            $name = "$part/$($Matches[2])"
            if (-not (Test-SafeName $name) -or $sums.ContainsKey($name)) { Stop-DamagedUpdate $name }
            $sums[$name] = $sum
        }
    }
    return $sums
}

function Test-FileSum([string]$Path, [string]$Sum) {
    return (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash -eq $Sum
}

# An update holds the seal, the four lists and files that those lists name, each with its sum.
function Assert-UpdateContents([string]$City, [hashtable]$Sums, [hashtable]$Shipped) {
    if (-not $Shipped.ContainsKey('SEAL.json')) { Stop-DamagedUpdate 'no SEAL.json' }
    if (-not (Test-WalkerListed $Sums)) { Stop-DamagedUpdate 'no figure to walk with' }
    foreach ($name in $Shipped.Keys) {
        if ($name -match '^(SEAL\.json|(city|gardens|greenhouse|walk)/SHA256SUMS)$') { continue }
        if (-not $Sums.ContainsKey($name)) { Stop-DamagedUpdate "$name is in no list" }
        if (-not (Test-FileSum (Join-Path $City $name) $Sums[$name])) { Stop-DamagedUpdate $name }
    }
}

# Brings the files that did not change. $Take is Copy-Item for an installed city, which is only
# read, and Move-Item for one that was unpacked for this.
function Add-FromEarlier([string]$Earlier, [string]$City, [hashtable]$Sums, [string[]]$Names, [string]$Take) {
    # All are looked for before the first is taken: a missing one stops at once.
    foreach ($name in $Names) {
        if (-not (Test-RealFile $Earlier $name)) {
            throw "$Earlier has no usable $name, which this update needs. Install the whole city instead."
        }
    }
    foreach ($name in $Names) {
        $file = Join-Path $City $name
        [IO.Directory]::CreateDirectory((Split-Path -Parent $file)) | Out-Null
        & $Take -LiteralPath (Join-Path $Earlier $name) -Destination $file
        # The file in its new place is checked, not the original: it is what the game will read.
        if (-not (Test-FileSum $file $Sums[$name])) {
            throw "$Earlier has a changed $name, which this update needs. Install the whole city instead."
        }
    }
}

function Test-Listed([string]$Path, $File) {
    return (Get-Item -LiteralPath $Path).Length -eq $File.Size -and (Test-FileSum $Path $File.Sum)
}

function Assert-ListedUpdate([string]$Path, $Update) {
    Say "checking $Path"
    if (-not (Test-Listed $Path $Update)) {
        throw "$Path is not the update that tools\city_updates.txt lists. Download it again."
    }
}

function Expand-FromUpdate([string]$Path, [string]$Earlier, [string]$Folder, [string]$Release, [string]$Take) {
    Say 'unpacking the update'
    $shipped = @{}
    foreach ($name in Expand-Release $Path $Folder $Release 'update') { $shipped[$name] = $true }
    Say 'adding what did not change and checking every file'
    $city = Join-Path $Folder $Release
    $sums = Read-CitySums $city
    Assert-UpdateContents $city $sums $shipped
    $unchanged = @($sums.Keys | Where-Object { -not $shipped.ContainsKey($_) } | Sort-Object)
    Add-FromEarlier $Earlier $city $sums $unchanged $Take
}

function Expand-FromInstalled([string]$Path, $Update, [string]$Data, [string]$Folder, [string]$Release) {
    $earlier = Join-Path $Data $Update.From
    if (-not (Test-RealFolder $earlier)) {
        throw "this update needs $($Update.From) in $Data. Install the whole city instead."
    }
    Assert-ListedUpdate $Path $Update
    Expand-FromUpdate $Path $earlier $Folder $Release 'Copy-Item'
}

function Expand-FromBase([string]$Path, [string]$BasePath, $Listed, [string]$Folder, [string]$Release) {
    Assert-ListedUpdate $Path $Listed.Update
    Say "checking $BasePath"
    if (-not (Test-Listed $BasePath $Listed)) {
        throw "$BasePath is not the archive of $($Listed.Release) that tools\city_archive.txt lists. Download it again."
    }
    Say "unpacking $($Listed.Release)"
    Expand-Release $BasePath $Folder $Listed.Release 'base archive' | Out-Null
    Expand-FromUpdate $Path (Join-Path $Folder $Listed.Release) $Folder $Release 'Move-Item'
}

# ---- A whole city ----

function Expand-Whole([string]$Path, [string]$Folder, [string]$Release) {
    Say "unpacking $Path"
    Expand-Archive -LiteralPath $Path -DestinationPath $Folder
    $folders = @(Get-ChildItem -LiteralPath $Folder -Force)
    if ($folders.Count -ne 1 -or $folders[0].Name -ne $Release) {
        throw "$Path does not hold $Release, the city that this version of the game needs"
    }
    Say 'checking every file'
    if (-not (Test-Sums (Join-Path $Folder $Release))) {
        throw 'the archive is damaged: download it again'
    }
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
$updateList = Join-Path $PSScriptRoot 'city_updates.txt'
$archiveList = Join-Path $PSScriptRoot 'city_archive.txt'
if ($Updates) {
    Read-Updates $updateList $release | Where-Object { Test-RealFolder (Join-Path $data $_.From) }
    exit 0
}
if ($Base) {
    Read-Base $archiveList @(Read-Updates $updateList $release)
    exit 0
}
if (-not $Archive) {
    $Archive = Join-Path $HOME "Downloads\aetherfall-city-$($release.Split('-')[-1]).zip"
}

if (Test-Path -LiteralPath $cityFolder) {
    if (-not (Test-Sums $cityFolder)) {
        throw "$cityFolder is incomplete or changed. Move it away and run this again."
    }
    Say-Done 'already installed and complete:' $cityFolder
    exit 0
}
if (-not (Test-Path -LiteralPath $Archive)) { throw "no archive at $Archive" }
$Archive = (Resolve-Path -LiteralPath $Archive).ProviderPath
$steps = @(Read-Updates $updateList $release)
$update = $steps | Where-Object { $_.Name -eq (Split-Path -Leaf $Archive) }
if ($BaseArchive) {
    # Not named $base: PowerShell ignores case, so that would be the -Base switch.
    $listedBase = Read-Base $archiveList $steps
    if (-not $update -or -not $listedBase -or $update.From -ne $listedBase.Release) {
        throw '-BaseArchive goes with the update from the base city that tools\city_archive.txt names.'
    }
    if (-not (Test-Path -LiteralPath $BaseArchive)) { throw "no archive at $BaseArchive" }
    $BaseArchive = (Resolve-Path -LiteralPath $BaseArchive).ProviderPath
}

New-Item -ItemType Directory -Force -Path $data | Out-Null
# Unpacked beside its final place, so that the last step is one rename.
$unpacked = Join-Path $data ('.install-city.' + [guid]::NewGuid())
try {
    if ($BaseArchive) { Expand-FromBase $Archive $BaseArchive $listedBase $unpacked $release }
    elseif ($update) { Expand-FromInstalled $Archive $update $data $unpacked $release }
    else { Expand-Whole $Archive $unpacked $release }
    # Move-Item would put the city inside a folder that appeared meanwhile.
    if (Test-Path -LiteralPath $cityFolder) {
        throw "$cityFolder appeared while this run was unpacking. Run this again: it checks that city."
    }
    Move-Item -LiteralPath (Join-Path $unpacked $release) -Destination $cityFolder
}
finally {
    if (Test-Path -LiteralPath $unpacked) { Remove-Item -LiteralPath $unpacked -Recurse -Force }
}
Say-Done 'installed in' $cityFolder
