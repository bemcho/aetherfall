# Install Aetherfall from nothing and offer to start it, on Windows. macOS and Linux have install.sh.
#   powershell -ExecutionPolicy Bypass -File install.ps1 [-Yes] [-Into FOLDER]
#   irm https://raw.githubusercontent.com/bemcho/aetherfall/main/install.ps1 | iex
# THIS SCRIPT HAS NEVER BEEN RUN: it was written where there is no PowerShell.
# Exit codes: 0 done, 1 stopped with a reason. Ctrl+C ends it; run it again.
# -Yes installs what is missing without asking. Nothing is ever deleted without asking.
param([switch]$Yes, [string]$Into)

function Say([string]$Text) { Write-Host "install: $Text" }

function Test-Terminal {
    [Environment]::UserInteractive -and -not [Console]::IsInputRedirected
}

# True only for a yes typed by the player.
function Read-Yes([string]$Question) {
    if (-not (Test-Terminal)) { return $false }
    return (Read-Host "$Question [y/N]") -match '^(y|yes)$'
}

function Test-Checkout([string]$Folder) {
    if (-not $Folder) { return $false }
    return (Test-Path -LiteralPath (Join-Path $Folder 'tools\install_city.ps1')) -and
        (Test-Path -LiteralPath (Join-Path $Folder 'crates\aetherfall\Cargo.toml'))
}

# ---- What is missing ----

# rustup puts Rust in a folder that only new windows know about.
function Add-CargoFolder {
    if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
        $env:Path += ";$HOME\.cargo\bin"
    }
}

function Test-BuildTools {
    $vswhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
    if (-not (Test-Path -LiteralPath $vswhere)) { return $false }
    $found = & $vswhere -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
    return [bool]$found
}

function Get-WhatIsMissing {
    Add-CargoFolder
    $parts = @()
    if (-not (Get-Command git -ErrorAction SilentlyContinue)) {
        $parts += 'Git, from https://git-scm.com/download/win'
    }
    if (-not (Get-Command curl.exe -ErrorAction SilentlyContinue)) {
        $parts += 'curl, which comes with Windows 10 and later'
    }
    if (-not (Test-BuildTools)) {
        $parts += 'the C++ build tools, from https://visualstudio.microsoft.com/visual-cpp-build-tools/'
    }
    $rustIsMissing = -not (Get-Command cargo -ErrorAction SilentlyContinue)
    if (-not $parts -and -not $rustIsMissing) { return }

    Say 'Missing on this computer:'
    foreach ($part in $parts) { Write-Host "  - $part" }
    if ($rustIsMissing) { Write-Host '  - Rust, the programming language the game is written in' }
    if ($parts) { throw 'install what is listed above, then run this again.' }
    Install-Rust
}

function Install-Rust {
    if (-not $Yes -and -not (Read-Yes 'Install Rust now with rustup, its official installer (https://rustup.rs)?')) {
        throw 'install Rust from https://rustup.rs, then run this again.'
    }
    $installer = Join-Path $env:TEMP ('rustup-init.' + [guid]::NewGuid() + '.exe')
    try {
        & curl.exe --proto '=https' --tlsv1.2 -sSfL -o $installer https://win.rustup.rs/x86_64
        if ($LASTEXITCODE -ne 0) { throw 'the Rust installer could not be downloaded. Run this again.' }
        & $installer -y
        if ($LASTEXITCODE -ne 0) { throw 'Rust was not installed, see the message above.' }
    }
    finally {
        if (Test-Path -LiteralPath $installer) { Remove-Item -LiteralPath $installer -Force }
    }
    Add-CargoFolder
    if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
        throw 'Rust is installed. Open a new window and run this again.'
    }
}

# ---- A copy of the game ----

# An existing copy of the game is used as it is: never pulled, reset or changed.
function Invoke-InClone {
    $folder = $Into
    if (-not $folder) {
        $folder = Read-Host 'Where shall the game go? Press Enter for .\aetherfall'
        if (-not $folder) { $folder = '.\aetherfall' }
    }
    if (Test-Checkout $folder) {
        Say "Using the copy of the game in $folder."
    }
    else {
        Say "Getting the game into $folder."
        & git clone https://github.com/bemcho/aetherfall.git $folder
        if ($LASTEXITCODE -ne 0) {
            throw "the game could not be copied into $folder. Check the connection, or choose an empty folder with -Into."
        }
    }
    $script = Join-Path $folder 'install.ps1'
    if (-not (Test-Path -LiteralPath $script)) {
        throw "the copy in $folder is older and has no install.ps1. Run git pull there, then run install.ps1."
    }
    $options = @()
    if ($Yes) { $options += '-Yes' }
    & powershell.exe -NoProfile -ExecutionPolicy Bypass -File $script @options
    if ($LASTEXITCODE -ne 0) { throw 'the installation stopped, see the message above.' }
}

# ---- The city ----

# tools\install_city.ps1 owns the city: its folder, unpacking and checking. What it prints passes
# straight on, so that the player sees it while it works.
function Invoke-CityInstaller([string]$Root, [string[]]$Options) {
    $script = Join-Path $Root 'tools\install_city.ps1'
    & powershell.exe -NoProfile -ExecutionPolicy Bypass -File $script @Options
    if ($LASTEXITCODE -ne 0) { throw 'the city was not installed, see the message above.' }
}

function Read-ArchiveList([string]$Root) {
    $lines = Get-Content -LiteralPath (Join-Path $Root 'tools\city_archive.txt') -Encoding UTF8 |
        Where-Object { $_ -and -not $_.StartsWith('#') }
    $damaged = 'tools\city_archive.txt is damaged. Get a fresh copy of the game and run this again.'
    $values = @{}
    $files = @()
    foreach ($line in $lines) {
        $words = @($line.Trim() -split '\s+')
        if ($words.Count -eq 2 -and $words[1] -match '^\d+$') {
            $values[$words[0]] = [long]$words[1]
        }
        elseif ($words.Count -eq 3 -and $words[0] -match '^[A-Za-z0-9_][A-Za-z0-9._-]*$' -and
            $words[1] -match '^\d+$' -and $words[2].Length -eq 64) {
            $files += [pscustomobject]@{ Name = $words[0]; Size = [long]$words[1]; Sum = $words[2] }
        }
        else { throw $damaged }
    }
    if (-not $files -or -not $values['unpacked-bytes'] -or -not $values['margin-bytes']) { throw $damaged }
    return [pscustomobject]@{
        Whole  = $files[0]
        Pieces = @($files | Select-Object -Skip 1)
        Room   = $values['unpacked-bytes'] + $values['margin-bytes']
    }
}

function Get-Size([string]$Path) {
    if (Test-Path -LiteralPath $Path -PathType Leaf) { return (Get-Item -LiteralPath $Path -Force).Length }
    return 0
}

function Format-Size([long]$Bytes) {
    if ($Bytes -ge 1GB) { return '{0:N1} GB' -f ($Bytes / 1GB) }
    return '{0:N0} MB' -f [math]::Ceiling($Bytes / 1MB)
}

function Test-Fits([string]$Path, $File) {
    return (Get-Size $Path) -eq $File.Size -and
        (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash -eq $File.Sum
}

function Assert-Room([string]$Folder, [long]$Bytes) {
    $drive = New-Object System.IO.DriveInfo ([System.IO.Path]::GetPathRoot($Folder))
    if ($drive.AvailableFreeSpace -lt $Bytes) {
        throw "not enough free space for ${Folder}: the city needs $(Format-Size $Bytes), and $(Format-Size $drive.AvailableFreeSpace) are free. Make room and run this again."
    }
}

function Test-Link($Item) {
    return [bool]($Item.Attributes -band [IO.FileAttributes]::ReparsePoint)
}

# A file of the script's own that is not what the list says is of no use: it goes, and the run stops.
function Remove-BadDownload([string]$Path) {
    Remove-Item -LiteralPath $Path -Force
    throw "$Path did not arrive correctly, so it was removed. Run this again to download it."
}

function Move-IfWhole([string]$Part, [string]$Final, $File) {
    if ((Get-Size $Part) -lt $File.Size) {
        throw "the download of $($File.Name) stopped early. Run this again: it goes on where it stopped."
    }
    Say "Checking $($File.Name)."
    if (-not (Test-Fits $Part $File)) { Remove-BadDownload $Part }
    Move-Item -LiteralPath $Part -Destination $Final
}

# http is allowed for one address only: a server on this computer, as a test runs it.
function Invoke-Download([string]$Url, [string]$Part) {
    $protocol = '=https'
    if ($Url -match '^http://127\.0\.0\.1:\d+/') { $protocol = '=http' }
    $options = '--fail', '--location', '--proto', $protocol, '--continue-at', '-', '--progress-bar',
        '--write-out', '%{http_code}', '--output', $Part, $Url
    $code = & curl.exe @options
    # 33 and 36: the server cannot go on from the middle of a file.
    if ($LASTEXITCODE -eq 33 -or $LASTEXITCODE -eq 36) {
        Say 'The server cannot go on where the download stopped, so it starts again.'
        Remove-Item -LiteralPath $Part -Force
        $code = & curl.exe @options
    }
    if ($LASTEXITCODE -eq 0) { return }
    if ($code -eq '404') {
        throw "this city is not published yet ($Url was not found). If you have the archive, put it in your Downloads folder and run this again."
    }
    throw 'the download stopped. Check the connection and run this again: it goes on where it stopped.'
}

function Get-ListedFile($File, [string]$Downloads, [string]$Address) {
    $final = Join-Path $Downloads $File.Name
    if (Test-Path -LiteralPath $final) {
        if (-not (Test-Fits $final $File)) { Remove-BadDownload $final }
        return
    }
    $part = "$final.part"
    if ((Test-Path -LiteralPath $part) -and (Test-Link (Get-Item -LiteralPath $part -Force))) {
        throw "$part is a link. Remove the link and run this again."
    }
    if ((Get-Size $part) -lt $File.Size) {
        Say "Downloading $($File.Name) ($(Format-Size $File.Size))."
        Invoke-Download "$Address/$($File.Name)" $part
    }
    Move-IfWhole $part $final $File
}

function Join-Pieces($List, [string]$Downloads) {
    $final = Join-Path $Downloads $List.Whole.Name
    $output = [System.IO.File]::Create("$final.part")
    try {
        foreach ($piece in $List.Pieces) {
            $source = [System.IO.File]::OpenRead((Join-Path $Downloads $piece.Name))
            try { $source.CopyTo($output) }
            finally { $source.Dispose() }
        }
    }
    finally { $output.Dispose() }
    Move-IfWhole "$final.part" $final $List.Whole
}

function Get-BytesMissing($File, [string]$Downloads) {
    $path = Join-Path $Downloads $File.Name
    $present = Get-Size $path
    if ($present -eq 0) { $present = Get-Size "$path.part" }
    if ($present -gt $File.Size) { $present = 0 }
    return $File.Size - $present
}

# Returns a whole and checked archive, downloading it only if there is none.
function Find-Archive($List, [string]$Data, [string]$Release) {
    $downloads = Join-Path $Data 'downloads'
    # A linked folder could be the player's own Downloads, where nothing may be removed.
    if ((Test-Path -LiteralPath $downloads) -and (Test-Link (Get-Item -LiteralPath $downloads -Force))) {
        throw "$downloads is a link. Remove the link and run this again."
    }
    $whole = $List.Whole
    $archive = Join-Path $downloads $whole.Name
    if (Test-Path -LiteralPath $archive) {
        Say "Checking $archive, downloaded before."
        if (-not (Test-Fits $archive $whole)) { Remove-BadDownload $archive }
        Assert-Room $Data $List.Room
        return $archive
    }
    $own = Join-Path $HOME "Downloads\$($whole.Name)"
    if (Test-Path -LiteralPath $own) {
        Say "Checking $own."
        if (Test-Fits $own $whole) {
            Assert-Room $Data $List.Room
            return $own
        }
        Say "$own is not the city that this version needs. It stays there; the right one is downloaded."
    }
    if ($List.Pieces) {
        $needed = $List.Room + $whole.Size
        foreach ($piece in $List.Pieces) { $needed += Get-BytesMissing $piece $downloads }
    }
    else {
        $needed = $List.Room + (Get-BytesMissing $whole $downloads)
    }
    Assert-Room $Data $needed
    New-Item -ItemType Directory -Force -Path $downloads | Out-Null
    $address = $env:AETHERFALL_CITY_URL
    if (-not $address) {
        $version = $Release.Split('-')[-1]
        $address = "https://github.com/bemcho/aetherfall/releases/download/city-$version"
    }
    if ($List.Pieces) {
        foreach ($piece in $List.Pieces) { Get-ListedFile $piece $downloads $address }
        Join-Pieces $List $downloads
    }
    else {
        Get-ListedFile $whole $downloads $address
    }
    return $archive
}

function Install-City([string]$Root, $List, [string]$CityFolder) {
    if (Test-Path -LiteralPath $CityFolder) {
        Invoke-CityInstaller $Root @()
        return
    }
    $data = Split-Path -Parent $CityFolder
    $archive = Find-Archive $List $data (Split-Path -Leaf $CityFolder)
    Invoke-CityInstaller $Root @($archive)
}

# ---- The build ----

# The revision of a checkout without changes. Nothing for any other folder.
function Get-CleanRevision {
    $changes = & git status --porcelain
    if ($LASTEXITCODE -ne 0 -or $changes) { return '' }
    return & git rev-parse HEAD
}

# A stamp names the revision that was built, so that a second run builds nothing.
function Build-Game([string]$Root) {
    $program = Join-Path $Root 'target\release\aetherfall.exe'
    $stamp = Join-Path $Root 'target\release\.install-sh'
    $revision = Get-CleanRevision
    if ($revision -and (Test-Path -LiteralPath $program) -and (Test-Path -LiteralPath $stamp) -and
        (Get-Content -LiteralPath $stamp) -eq $revision) {
        Say 'The game is built already.'
        return
    }
    Say 'Building the game. The first time takes long: it downloads and compiles the engine.'
    $env:CARGO_TARGET_DIR = Join-Path $Root 'target'
    & cargo build --release -p aetherfall
    if ($LASTEXITCODE -ne 0) { throw 'the game did not build, see the message above. Then run this again.' }
    if (-not (Test-Path -LiteralPath $program)) { throw "the build ended without the program $program." }
    if ($revision) { Set-Content -LiteralPath $stamp -Value $revision }
    elseif (Test-Path -LiteralPath $stamp) { Remove-Item -LiteralPath $stamp -Force }
}

# ---- Cleaning up ----

function Test-RealFolder([string]$Path) {
    return (Test-Path -LiteralPath $Path -PathType Container) -and
        -not (Test-Link (Get-Item -LiteralPath $Path -Force))
}

# Windows PowerShell 5.1 can follow a link while it deletes a folder, so such a folder is left alone.
function Test-HoldsLink([string]$Folder) {
    foreach ($item in Get-ChildItem -LiteralPath $Folder -Force) {
        if (Test-Link $item) { return $true }
        if ($item.PSIsContainer -and (Test-HoldsLink $item.FullName)) { return $true }
    }
    return $false
}

function Get-FolderSize([string]$Folder) {
    return (Get-ChildItem -LiteralPath $Folder -Recurse -Force -File | Measure-Object -Sum Length).Sum
}

function Remove-Folder([string]$Folder) {
    if (Test-HoldsLink $Folder) {
        Say "$Folder holds a link, so it is left. Delete it by hand if you want to."
        return
    }
    Remove-Item -LiteralPath $Folder -Recurse -Force
    Say "Deleted $Folder."
}

function Remove-Downloads($List, [string]$Downloads) {
    if (-not (Test-RealFolder $Downloads)) { return }
    $listed = @($List.Whole) + @($List.Pieces)
    $files = @(foreach ($file in $listed) {
            foreach ($name in $file.Name, "$($file.Name).part") {
                $path = Join-Path $Downloads $name
                if ((Test-Path -LiteralPath $path -PathType Leaf) -and
                    -not (Test-Link (Get-Item -LiteralPath $path -Force))) { $path }
            }
        })
    if (-not $files) { return }
    Say "Downloaded files in ${Downloads}:"
    $total = 0
    foreach ($path in $files) {
        $total += Get-Size $path
        Write-Host "  - $(Split-Path -Leaf $path)"
    }
    if (-not (Read-Yes "Delete the downloaded city archive ($(Format-Size $total))? The installed city does not need it.")) { return }
    foreach ($path in $files) {
        Remove-Item -LiteralPath $path -Force
        Say "Deleted $path."
    }
}

function Remove-OldCities([string]$CityFolder) {
    $data = Split-Path -Parent $CityFolder
    $current = Split-Path -Leaf $CityFolder
    $old = Get-ChildItem -LiteralPath $data -Directory -Force | Where-Object {
        $_.Name -match '^release-[A-Za-z0-9._-]+$' -and $_.Name -ne $current -and -not (Test-Link $_)
    }
    foreach ($folder in $old) {
        $question = "Delete the older city $($folder.Name) ($(Format-Size (Get-FolderSize $folder.FullName)))? Another copy of the game may still need it."
        if ((Read-Yes $question) -and (Test-RealFolder $folder.FullName)) {
            Remove-Folder $folder.FullName
        }
    }
}

function Remove-BuildLeftovers([string]$Root) {
    $target = Join-Path $Root 'target'
    $release = Join-Path $target 'release'
    # A linked target folder may be shared with other projects.
    if (-not (Test-RealFolder $target) -or -not (Test-RealFolder $release)) { return }
    $leftovers = @(foreach ($name in 'deps', 'build', 'incremental', '.fingerprint') {
            $folder = Join-Path $release $name
            if (Test-RealFolder $folder) { $folder }
        })
    if (-not $leftovers) { return }
    $total = 0
    foreach ($folder in $leftovers) { $total += Get-FolderSize $folder }
    if (-not (Read-Yes "Delete what the build left in target\release ($(Format-Size $total))? The game keeps working, but the next update compiles everything again.")) { return }
    foreach ($folder in $leftovers) {
        if (Test-RealFolder $folder) { Remove-Folder $folder }
    }
}

# ---- Starting ----

# The program itself is started: "cargo run" would build again after the clean-up.
function Start-Game([string]$Root) {
    Say 'Aetherfall is ready. To start it later:'
    Write-Host "  cd '$($Root.Replace("'", "''"))'; `$env:BEVY_ASSET_ROOT = `$PWD; .\target\release\aetherfall.exe"
    if (-not (Read-Yes 'Start the game now?')) { return }
    $env:BEVY_ASSET_ROOT = $Root
    & (Join-Path $Root 'target\release\aetherfall.exe')
}

function Install-InCheckout([string]$Root) {
    Set-Location -LiteralPath $Root
    $cityFolder = Invoke-CityInstaller $Root @('-Target')
    $list = Read-ArchiveList $Root
    Install-City $Root $list $cityFolder
    Build-Game $Root
    if (Test-Terminal) {
        Remove-Downloads $list (Join-Path (Split-Path -Parent $cityFolder) 'downloads')
        Remove-OldCities $cityFolder
        Remove-BuildLeftovers $Root
    }
    Start-Game $Root
}

function Invoke-Install([string]$Root) {
    $ErrorActionPreference = 'Stop'
    if (-not (Test-Terminal)) {
        Say 'There is no terminal to ask in, so nothing is installed without -Yes, nothing is deleted and the game is not started.'
    }
    if ($env:PROCESSOR_ARCHITECTURE -ne 'AMD64') {
        Say "Nobody has tried the game on Windows on $env:PROCESSOR_ARCHITECTURE yet. Going on."
    }
    if (Test-Checkout $Root) {
        Get-WhatIsMissing
        Install-InCheckout $Root
        return
    }
    if (-not $Into -and -not (Test-Terminal)) {
        throw 'there is no terminal to ask where the game shall go. Run this again with -Into FOLDER.'
    }
    Get-WhatIsMissing
    Invoke-InClone
}

# The script block makes a download that was cut short a syntax error instead of a half run.
& {
    try {
        Invoke-Install $PSScriptRoot
    }
    catch {
        Write-Host "install: $_"
        # Run through "iex" there is no file, and "exit" would close the player's window.
        if ($PSCommandPath) { exit 1 }
    }
}
