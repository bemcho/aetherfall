# Install the city files that come as a separate archive into the game's data folder, on Windows.
# macOS and Linux have tools/install_city.sh.
#   powershell -ExecutionPolicy Bypass -File tools\install_city.ps1 [ARCHIVE]
# Without ARCHIVE it takes the one that this version of the game needs from the Downloads folder.
# ARCHIVE may also be a small update that tools\city_updates.txt lists. It holds only what differs
# from an earlier city, and the rest is copied from that city, which must be installed.
# With -Target it only prints the folder that this version's city belongs in, and with -Updates it
# only returns the updates that fit an installed city. install.ps1 asks it that way.
param([string]$Archive, [switch]$Target, [switch]$Updates)
$ErrorActionPreference = 'Stop'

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

function Stop-DamagedUpdate([string]$Reason) {
    throw "the update is damaged ($Reason). Nothing was installed."
}

# Unpacks an update and returns the names of its files, seen from the release's folder.
function Expand-Update([string]$Path, [string]$Folder, [string]$Release) {
    Add-Type -AssemblyName System.IO.Compression, System.IO.Compression.FileSystem
    $zip = [IO.Compression.ZipFile]::OpenRead($Path)
    try {
        foreach ($entry in $zip.Entries) {
            $top, $name = $entry.FullName -split '/', 2
            $isFolder = $entry.FullName.EndsWith('/')
            $isLink = (($entry.ExternalAttributes -shr 16) -band 0xF000) -eq 0xA000
            if ($top -cne $Release -or $isLink -or
                -not (Test-SafeName $entry.FullName.TrimEnd('/'))) { Stop-DamagedUpdate $entry.FullName }
            $file = Join-Path $Folder $entry.FullName
            if ($isFolder) {
                [IO.Directory]::CreateDirectory($file) | Out-Null
                continue
            }
            if (Test-Path -LiteralPath $file) { Stop-DamagedUpdate "$name is in it twice" }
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

# Copies the files that did not change. The earlier city is only read.
function Copy-FromEarlier([string]$Earlier, [string]$City, [hashtable]$Sums, [string[]]$Names) {
    # All are looked for before the first is copied: a missing one stops at once.
    foreach ($name in $Names) {
        if (-not (Test-RealFile $Earlier $name)) {
            throw "$Earlier has no usable $name, which this update needs. Install the whole city instead."
        }
    }
    foreach ($name in $Names) {
        $file = Join-Path $City $name
        [IO.Directory]::CreateDirectory((Split-Path -Parent $file)) | Out-Null
        Copy-Item -LiteralPath (Join-Path $Earlier $name) -Destination $file
        # The copy is checked, not the original: it is what the game will read.
        if (-not (Test-FileSum $file $Sums[$name])) {
            throw "$Earlier has a changed $name, which this update needs. Install the whole city instead."
        }
    }
}

function Expand-FromUpdate([string]$Path, $Update, [string]$Data, [string]$Folder, [string]$Release) {
    $earlier = Join-Path $Data $Update.From
    if (-not (Test-RealFolder $earlier)) {
        throw "this update needs $($Update.From) in $Data. Install the whole city instead."
    }
    Write-Host "install-city: checking $Path"
    if ((Get-Item -LiteralPath $Path).Length -ne $Update.Size -or
        -not (Test-FileSum $Path $Update.Sum)) {
        throw "$Path is not the update that tools\city_updates.txt lists. Download it again."
    }
    Write-Host "install-city: unpacking the update from $($Update.From)"
    $shipped = @{}
    foreach ($name in Expand-Update $Path $Folder $Release) { $shipped[$name] = $true }
    Write-Host "install-city: copying what did not change from $earlier and checking every file"
    $city = Join-Path $Folder $Release
    $sums = Read-CitySums $city
    Assert-UpdateContents $city $sums $shipped
    Copy-FromEarlier $earlier $city $sums @($sums.Keys | Where-Object { -not $shipped.ContainsKey($_) } | Sort-Object)
}

# ---- A whole city ----

function Expand-Whole([string]$Path, [string]$Folder, [string]$Release) {
    Write-Host "install-city: unpacking $Path"
    Expand-Archive -LiteralPath $Path -DestinationPath $Folder
    $folders = @(Get-ChildItem -LiteralPath $Folder -Force)
    if ($folders.Count -ne 1 -or $folders[0].Name -ne $Release) {
        throw "$Path does not hold $Release, the city that this version of the game needs"
    }
    Write-Host 'install-city: checking every file'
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
if ($Updates) {
    Read-Updates $updateList $release | Where-Object { Test-RealFolder (Join-Path $data $_.From) }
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
$Archive = (Resolve-Path -LiteralPath $Archive).ProviderPath
$update = Read-Updates $updateList $release | Where-Object { $_.Name -eq (Split-Path -Leaf $Archive) }

New-Item -ItemType Directory -Force -Path $data | Out-Null
# Unpacked beside its final place, so that the last step is one rename.
$unpacked = Join-Path $data ('.install-city.' + [guid]::NewGuid())
try {
    if ($update) { Expand-FromUpdate $Archive $update $data $unpacked $release }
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
Write-Host "install-city: installed in $cityFolder"
