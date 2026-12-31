# Install Aetherfall from nothing and offer to start it, on Windows. macOS and Linux have install.sh.
#   powershell -ExecutionPolicy Bypass -File install.ps1 [-Yes] [-Portable] [-Into FOLDER]
#   irm https://raw.githubusercontent.com/bemcho/aetherfall/main/install.ps1 | iex
# -Portable skips CPU-specific tuning, for another computer of the same architecture.
# Exit codes: 0 done, 1 stopped with a reason. Ctrl+C ends it; run it again.
# -Yes installs missing tools without asking. Nothing is ever deleted without asking.
param([switch]$Yes, [string]$Into, [switch]$Portable)

# Colours are for a person at a console. A log and NO_COLOR (https://no-color.org) get the same words
# plain. Red is only for errors and for what deletes.
function Test-Colours {
    return -not $env:NO_COLOR -and -not [Console]::IsOutputRedirected
}

function In-Colour([string]$Colour, [string]$Text) {
    return [pscustomobject]@{ Colour = $Colour; Text = $Text }
}

# Writes strings and In-Colour parts after each other, without ending the line.
function Write-Parts([object[]]$Parts) {
    foreach ($part in $Parts) {
        if ($part -is [string]) { Write-Host $part -NoNewline }
        elseif (Test-Colours) { Write-Host $part.Text -NoNewline -ForegroundColor $part.Colour }
        else { Write-Host $part.Text -NoNewline }
    }
}

function Write-Line([object[]]$Parts) {
    Write-Parts $Parts
    Write-Host ''
}

function Say { Write-Line (@((In-Colour Cyan 'install:'), ' ') + $args) }

function Say-Done([string]$Text) { Say (In-Colour Green $Text) }

function Say-Warning { Write-Line (@((In-Colour Yellow 'install:'), ' ') + $args) }

function Say-Error([string]$Text) {
    # Every second piece is one of these words.
    $pieces = $Text -split '\b(deleted?|removed?)\b'
    $parts = for ($i = 0; $i -lt $pieces.Count; $i++) {
        if ($i % 2) { In-Colour Red $pieces[$i] } else { $pieces[$i] }
    }
    Write-Line (@((In-Colour Red 'install:'), ' ') + $parts)
}

function Test-Terminal {
    [Environment]::UserInteractive -and -not [Console]::IsInputRedirected
}

# Keys pressed while the script was busy would answer the next question. False where the window
# cannot throw them away.
function Clear-TypedKeys {
    try {
        $Host.UI.RawUI.FlushInputBuffer()
        return $true
    }
    catch { return $false }
}

# Shows a yes or no question. True only for a yes typed by the player.
function Read-Answer([object[]]$Question) {
    Write-Parts ($Question + @(' ', (In-Colour Cyan '[y/N]'), ': '))
    return (Read-Host) -match '^(y|yes)$'
}

function Read-Yes([string]$Question) {
    if (-not (Test-Terminal)) { return $false }
    if (-not (Clear-TypedKeys)) { Say-Warning 'Keys pressed before this question may answer it.' }
    return Read-Answer $Question
}

# Nothing is deleted for a yes that may have been typed before the question was there.
function Read-YesToDelete([object[]]$Question) {
    if (-not (Test-Terminal)) { return $false }
    if (-not (Clear-TypedKeys)) {
        Say-Warning 'Left where it is: this window cannot clear the keys that were pressed earlier.'
        return $false
    }
    return Read-Answer $Question
}

# PowerShell understands a leading ~ but Git does not.
function Expand-Home([string]$Folder) {
    if ($Folder -match '^~([\\/]|$)') { return $HOME + $Folder.Substring(1) }
    return $Folder
}

# Keep build and launch settings local to the command, even when it fails.
function Invoke-WithEnvironment([hashtable]$Variables, [scriptblock]$Action) {
    $before = @{}
    try {
        foreach ($name in $Variables.Keys) {
            $before[$name] = [Environment]::GetEnvironmentVariable($name)
            [Environment]::SetEnvironmentVariable($name, $Variables[$name])
        }
        & $Action
    }
    finally {
        foreach ($name in $before.Keys) {
            if ($null -eq $before[$name]) { Remove-Item -LiteralPath "Env:$name" -ErrorAction SilentlyContinue }
            else { [Environment]::SetEnvironmentVariable($name, $before[$name]) }
        }
    }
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
        $cargoHome = $env:CARGO_HOME
        if (-not $cargoHome) { $cargoHome = Join-Path $HOME '.cargo' }
        $env:Path += ";$(Join-Path $cargoHome 'bin')"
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
        $parts += 'the C++ build tools, from https://visualstudio.microsoft.com/visual-cpp-build-tools/ (tick "Desktop development with C++")'
    }
    $rustIsMissing = -not (Get-Command cargo -ErrorAction SilentlyContinue)
    if (-not $parts -and -not $rustIsMissing) { return }

    Say-Warning 'Missing on this computer:'
    foreach ($part in $parts) { Write-Line '  ', (In-Colour Yellow '-'), " $part" }
    if ($rustIsMissing) { Write-Line '  ', (In-Colour Yellow '-'), ' Rust, the programming language the game is written in' }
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
        if ($LASTEXITCODE -ne 0) { throw 'Rust was not installed, see the message above. Then run this again.' }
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
        if (-not (Clear-TypedKeys)) { Say-Warning 'Keys pressed before this question may answer it.' }
        Write-Parts 'Where shall the game go? Press Enter for ', (In-Colour Cyan '.\aetherfall'), ': '
        $folder = Read-Host
        if (-not $folder) { $folder = '.\aetherfall' }
    }
    $folder = Expand-Home $folder
    if (Test-Checkout $folder) {
        Say 'Using the copy of the game in ' (In-Colour White $folder) '.'
    }
    else {
        Say 'Getting the game into ' (In-Colour White $folder) '.'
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
    if ($Portable) { $options += '-Portable' }
    & powershell.exe -NoProfile -ExecutionPolicy Bypass -File $script @options
    if ($LASTEXITCODE -ne 0) { throw 'the installation stopped, see the message above. Then run this again.' }
}

# ---- The city ----

# tools\install_city.ps1 owns the city: its folder, unpacking and checking. What it prints passes
# straight on, so that the player sees it while it works.
function Invoke-CityInstaller([string]$Root, [string[]]$Options) {
    $script = Join-Path $Root 'tools\install_city.ps1'
    & powershell.exe -NoProfile -ExecutionPolicy Bypass -File $script @Options
    if ($LASTEXITCODE -ne 0) { throw 'the city was not installed, see the message above. Then run this again.' }
}

function Read-ArchiveList([string]$Root) {
    $lines = Get-Content -LiteralPath (Join-Path $Root 'tools\city_archive.txt') -Encoding UTF8 |
        Where-Object { $_ -and -not $_.StartsWith('#') }
    $damaged = 'tools\city_archive.txt is damaged. Get a fresh copy of the game and run this again.'
    $values = @{}
    $files = @()
    foreach ($line in $lines) {
        $words = @($line.Trim() -split '\s+')
        # tools\install_city.ps1 reads and checks the base.
        if ($words.Count -eq 2 -and $words[0] -eq 'base-release') { continue }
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
        Margin = $values['margin-bytes']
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

function Get-FreeBytes([string]$Folder) {
    return (New-Object System.IO.DriveInfo ([System.IO.Path]::GetPathRoot($Folder))).AvailableFreeSpace
}

function Assert-Room([string]$Folder, [long]$Bytes) {
    $free = Get-FreeBytes $Folder
    if ($free -lt $Bytes) {
        throw "not enough free space for ${Folder}: the city needs $(Format-Size $Bytes), and $(Format-Size $free) are free. Make room and run this again."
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

# Through a link the script would write, or delete, in a place that is not its own.
function Assert-NotLink([string]$Path) {
    if ((Test-Path -LiteralPath $Path) -and (Test-Link (Get-Item -LiteralPath $Path -Force))) {
        throw "$Path is a link. Remove the link and run this again."
    }
}

# After an answer that the server sent to its end. Going on from a file that is too short would
# end the same way every time, so it goes.
function Remove-IfShort([string]$Part, $File) {
    if ((Get-Size $Part) -ge $File.Size) { return }
    if (Test-Path -LiteralPath $Part) { Remove-Item -LiteralPath $Part -Force }
    throw "the published $($File.Name) does not fit this version of the game: it is shorter than its list says. What arrived was removed. Get a fresh copy of the game and run this again."
}

function Move-IfWhole([string]$Part, [string]$Final, $File) {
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
        Say-Warning 'The server cannot go on where the download stopped, so it starts again.'
        Remove-Item -LiteralPath $Part -Force
        $code = & curl.exe @options
    }
    if ($LASTEXITCODE -eq 0) { return }
    if ($LASTEXITCODE -eq 23) {
        throw 'the download could not be written: the disk is probably full. Make room and run this again: it goes on where it stopped.'
    }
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
    Assert-NotLink $part
    if ((Get-Size $part) -lt $File.Size) {
        Say 'Downloading ' (In-Colour White $File.Name) ' (' (In-Colour Yellow (Format-Size $File.Size)) ').'
        Invoke-Download "$Address/$($File.Name)" $part
        Remove-IfShort $part $File
    }
    Move-IfWhole $part $final $File
}

function Join-Pieces($List, [string]$Downloads) {
    $final = Join-Path $Downloads $List.Whole.Name
    Assert-NotLink "$final.part"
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

# How much of the whole city is not here yet, in its pieces if it has any.
function Get-WholeBytesMissing($List, [string]$Downloads) {
    $missing = [long]0
    foreach ($file in $(if ($List.Pieces) { $List.Pieces } else { $List.Whole })) {
        $missing += Get-BytesMissing $file $Downloads
    }
    return $missing
}

# The player's own copy of a listed file, or nothing.
function Find-OwnCopy($File) {
    $own = Join-Path $HOME "Downloads\$($File.Name)"
    if (-not (Test-Path -LiteralPath $own)) { return }
    Say "Checking $own."
    if (Test-Fits $own $File) { return $own }
    Say-Warning "$own is not the file that this version needs. It stays there; the right one is downloaded."
}

function Get-CityAddress([string]$Release) {
    if ($env:AETHERFALL_CITY_URL) { return $env:AETHERFALL_CITY_URL }
    return "https://github.com/bemcho/aetherfall/releases/download/city-$($Release.Split('-')[-1])"
}

# Returns a whole and checked archive that is here already, or nothing.
function Find-Archive($List, [string]$Data) {
    $downloads = Join-Path $Data 'downloads'
    $whole = $List.Whole
    $archive = Join-Path $downloads $whole.Name
    if (Test-Path -LiteralPath $archive) {
        Say "Checking $archive, downloaded before."
        if (-not (Test-Fits $archive $whole)) { Remove-BadDownload $archive }
        Assert-Room $Data $List.Room
        return $archive
    }
    $own = Find-OwnCopy $whole
    if ($own) { Assert-Room $Data $List.Room }
    return $own
}

# Downloads what is missing of the whole archive and returns it.
function Get-Archive($List, [string]$Data, [string]$Release) {
    $downloads = Join-Path $Data 'downloads'
    $whole = $List.Whole
    $needed = $List.Room + (Get-WholeBytesMissing $List $downloads)
    # The pieces and the joined archive lie side by side until the player deletes them.
    if ($List.Pieces) { $needed += $whole.Size }
    Assert-Room $Data $needed
    New-Item -ItemType Directory -Force -Path $downloads | Out-Null
    $address = Get-CityAddress $Release
    if ($List.Pieces) {
        foreach ($piece in $List.Pieces) { Get-ListedFile $piece $downloads $address }
        Join-Pieces $List $downloads
    }
    else {
        Get-ListedFile $whole $downloads $address
    }
    return Join-Path $downloads $whole.Name
}

# The listed update from an installed city that needs the smallest download. Nothing if there is
# none, or if a city without it, which needs $OtherBytes, takes no more than that.
function Select-Update([string]$Root, [string]$Downloads, [long]$OtherBytes) {
    $update = & (Join-Path $Root 'tools\install_city.ps1') -Updates |
        Sort-Object { Get-BytesMissing $_ $Downloads } | Select-Object -First 1
    if ($update -and (Get-BytesMissing $update $Downloads) -lt $OtherBytes) {
        return $update
    }
}

# Returns a checked update, downloading it only if it is not here. Nothing if it cannot be had. A
# download that only stopped ends the run instead: going on with it is less than the whole city.
function Get-UpdateArchive($Update, [long]$Room, [string]$Data, [string]$Release) {
    $downloads = Join-Path $Data 'downloads'
    $final = Join-Path $downloads $Update.Name
    if ((Test-Path -LiteralPath $final) -and -not (Test-Fits $final $Update)) {
        Say-Warning "$final is damaged, so it is downloaded again."
        Remove-Item -LiteralPath $final -Force
    }
    if (-not (Test-Path -LiteralPath $final)) {
        $own = Find-OwnCopy $Update
        if ($own) {
            Assert-Room $Data $Room
            return $own
        }
    }
    Assert-Room $Data ($Room + (Get-BytesMissing $Update $downloads))
    New-Item -ItemType Directory -Force -Path $downloads | Out-Null
    try { Get-ListedFile $Update $downloads (Get-CityAddress $Release) }
    catch {
        if (Test-Path -LiteralPath "$final.part") { throw }
        Say-Warning $_.Exception.Message
        return
    }
    return $final
}

# Ends with the city in place, or says why the update is of no use.
function Install-Update([string]$Root, $Update, [long]$Room, [string]$CityFolder) {
    Say (In-Colour White $Update.From) ' is installed, so only what changed since then is needed.'
    $archive = Get-UpdateArchive $Update $Room (Split-Path -Parent $CityFolder) (Split-Path -Leaf $CityFolder)
    if ($archive) {
        try {
            Invoke-CityInstaller $Root @($archive)
            return
        }
        catch { Say-Warning 'The update could not be applied, see the message above.' }
    }
    Say "The whole city is installed instead. $($Update.From) stays as it is."
}

function Get-UnpackedBytes([string]$Archive) {
    Add-Type -AssemblyName System.IO.Compression, System.IO.Compression.FileSystem
    $zip = [IO.Compression.ZipFile]::OpenRead($Archive)
    try { return [long]($zip.Entries | Measure-Object -Sum Length).Sum }
    finally { $zip.Dispose() }
}

# For a city without a whole archive of its own: the listed archive is an earlier city, the base,
# and an update leads from there. A player who has the base needs only the update.
function Install-FromBase([string]$Root, $List, $Base, [string]$CityFolder) {
    $data = Split-Path -Parent $CityFolder
    $downloads = Join-Path $data 'downloads'
    $step = $Base.Update
    $bytes = (Get-WholeBytesMissing $List $downloads) + (Get-BytesMissing $step $downloads)
    $other = Select-Update $Root $downloads $bytes
    if ($other -and $other.From -ne $Base.Release) {
        Install-Update $Root $other $List.Room $CityFolder
        if (Test-Path -LiteralPath $CityFolder) { return }
    }
    # The small download comes first: without it the large one is of no use.
    $update = Get-UpdateArchive $step $List.Room $data (Split-Path -Leaf $CityFolder)
    if (-not $update) {
        throw "the city cannot be installed without $($step.Name), see the message above. Try again later."
    }
    if (Test-RealFolder (Join-Path $data $Base.Release)) {
        Say (In-Colour White $Base.Release) ' is installed, so only what changed since then is needed.'
        try {
            Invoke-CityInstaller $Root @($update)
            return
        }
        catch { Say-Warning "The update could not be applied, see the message above. $($Base.Release) stays as it is." }
    }
    Say "The whole $($Base.Release) is needed to make the city from it."
    # The base is unpacked beside the update, and its files move from there into the new city.
    $whole = [pscustomobject]@{
        Whole  = $List.Whole
        Pieces = $List.Pieces
        Room   = $Base.UnpackedBytes + (Get-UnpackedBytes $update) + $List.Margin
    }
    $archive = Find-Archive $whole $data
    if (-not $archive) { $archive = Get-Archive $whole $data $Base.Release }
    Invoke-CityInstaller $Root @('-Archive', $update, '-BaseArchive', $archive)
}

function Install-City([string]$Root, $List, [string]$CityFolder) {
    if (Test-Path -LiteralPath $CityFolder) {
        Invoke-CityInstaller $Root @()
        return
    }
    $data = Split-Path -Parent $CityFolder
    $downloads = Join-Path $data 'downloads'
    # A linked folder could be the player's own Downloads, where nothing may be removed.
    Assert-NotLink $downloads
    $base = & (Join-Path $Root 'tools\install_city.ps1') -Base
    if ($base) {
        Install-FromBase $Root $List $base $CityFolder
        return
    }
    $archive = Find-Archive $List $data
    if (-not $archive) {
        $update = Select-Update $Root $downloads (Get-WholeBytesMissing $List $downloads)
        if ($update) {
            Install-Update $Root $update $List.Room $CityFolder
            if (Test-Path -LiteralPath $CityFolder) { return }
        }
        $archive = Get-Archive $List $data (Split-Path -Leaf $CityFolder)
    }
    Invoke-CityInstaller $Root @($archive)
}

# ---- The build ----

# The revision of a checkout without changes. Nothing for any other folder.
function Get-CleanRevision {
    $changes = & git status --porcelain
    if ($LASTEXITCODE -ne 0 -or $changes) { return '' }
    return & git rev-parse HEAD
}

function Say-RoomForTheBuild([string]$Root) {
    # A network folder has no drive to ask, and that must not stop the build.
    try { Say 'Free space where the game is built: ' (In-Colour Yellow (Format-Size (Get-FreeBytes $Root))) '. A first build needs several GB.' }
    catch { Say 'A first build needs several GB of free space.' }
}

function Get-BuildJobs {
    if ($env:CARGO_BUILD_JOBS) { return $env:CARGO_BUILD_JOBS }
    try {
        # FreePhysicalMemory is in KiB. Aim for 2 GiB per compiler and keep two
        # jobs on a multicore machine unless the caller chooses otherwise.
        $free = (Get-CimInstance Win32_OperatingSystem -ErrorAction Stop).FreePhysicalMemory
        if ($free -gt 0) {
            $jobs = [int][Math]::Floor($free / 2MB) - 1
            return [Math]::Min([Environment]::ProcessorCount, [Math]::Max(2, $jobs))
        }
    } catch { return $null }
}

function Get-BuildIdentity {
    $compiler = $cpuName = $features = ''
    $units = if ($env:CARGO_PROFILE_RELEASE_CODEGEN_UNITS) { $env:CARGO_PROFILE_RELEASE_CODEGEN_UNITS } else { '8' }
    $mode = 'portable'
    try {
        $compiler = (& rustc -vV 2>$null) -join "`n"
        if ($LASTEXITCODE -ne 0) { $compiler = '' }
        if ((Test-Path Env:RUSTFLAGS) -or (Test-Path Env:CARGO_ENCODED_RUSTFLAGS) -or
            (Test-Path Env:CARGO_BUILD_RUSTFLAGS)) {
            $mode = 'custom'
        }
        elseif (!$Portable -and $compiler) {
            $features = (& rustc -Ctarget-cpu=native --print cfg 2>$null) -join "`n"
            if ($LASTEXITCODE -eq 0 -and $features) {
                $cpuName = & rustc --print target-cpus 2>$null | Where-Object { $_ -match '^\s*native\s' }
                if ($LASTEXITCODE -eq 0 -and $cpuName) { $mode = 'native' }
            }
        }
    } catch { $mode = 'portable' }
    $inputs = @($mode, $compiler, $cpuName, $features, $units, '--all-features',
                $env:RUSTFLAGS, $env:CARGO_ENCODED_RUSTFLAGS, $env:CARGO_BUILD_RUSTFLAGS) -join "`n"
    $sha = [Security.Cryptography.SHA256]::Create()
    try { $key = [BitConverter]::ToString($sha.ComputeHash([Text.Encoding]::UTF8.GetBytes($inputs))).Replace('-', '') }
    finally { $sha.Dispose() }
    return @{ Mode = $mode; Key = $key; Compiler = $compiler; Units = $units }
}

function Build-Game([string]$Root) {
    if ($env:CARGO_BUILD_TARGET) {
        throw 'Clear CARGO_BUILD_TARGET to install for this computer. Use cargo build for a different target.'
    }
    $program = Join-Path $Root 'target\release\aetherfall.exe'
    $stamp = Join-Path $Root 'target\release\.install-sh'
    $plan = Get-BuildIdentity
    $revision = if ($plan.Compiler) { Get-CleanRevision } else { '' }
    $id = "$revision $($plan.Key)"
    if ($revision -and (Test-Path -LiteralPath $program) -and (Test-Path -LiteralPath $stamp) -and
        "$(Get-Content -LiteralPath $stamp -Raw)".Trim() -eq "$id $((Get-FileHash -LiteralPath $program).Hash)") {
        Say-Done "The game is built already. CPU $($plan.Mode)."
        return
    }
    Say-RoomForTheBuild $Root
    Say 'Building the game. The first time takes long: it downloads and compiles the engine.'
    $target = Join-Path $Root 'target'
    $variables = @{ CARGO_TARGET_DIR = $target; CARGO_BUILD_BUILD_DIR = $target }
    if ($plan.Mode -eq 'native') {
        # Cargo's own cache must notice a different CPU even though "native" stays the same.
        $variables.CARGO_BUILD_RUSTFLAGS = "-Ctarget-cpu=native -Cmetadata=af$($plan.Key)"
    }
    $jobs = Get-BuildJobs
    if ($jobs) { $variables.CARGO_BUILD_JOBS = "$jobs" }
    else { $jobs = 'automatic' }
    $variables.CARGO_PROFILE_RELEASE_CODEGEN_UNITS = $plan.Units
    Say "Release build: CPU $($plan.Mode), compiler jobs $jobs, codegen units $($plan.Units)."
    Invoke-WithEnvironment $variables {
        & cargo build --release -p aetherfall --all-features
        if ($LASTEXITCODE -ne 0) {
            throw 'the game did not build, see the message above. A full disk can cause this. For a CPU compatibility problem try -Portable. Then run this again.'
        }
    }
    if (-not (Test-Path -LiteralPath $program)) {
        throw "the build ended without the program $program. If you have set a build target for Cargo (build.target or CARGO_BUILD_TARGET), remove it and run this again."
    }
    if ($revision) { Set-Content -LiteralPath $stamp -Value "$id $((Get-FileHash -LiteralPath $program).Hash)" }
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
        Say-Warning "$Folder holds a link, so it is left. " (In-Colour Red 'Delete') ' it by hand if you want to.'
        return
    }
    Remove-Item -LiteralPath $Folder -Recurse -Force
    Say (In-Colour Red 'Deleted') " $Folder."
}

function Remove-Downloads($List, [string]$Downloads) {
    if (-not (Test-RealFolder $Downloads)) { return }
    # City archives of this version and of others, whole or unfinished, and the listed pieces.
    $pieces = @(foreach ($piece in $List.Pieces) { $piece.Name; "$($piece.Name).part" })
    $files = @(Get-ChildItem -LiteralPath $Downloads -File -Force | Where-Object {
            ($_.Name -match '^aetherfall-city-[A-Za-z0-9._-]*\.zip(\.part)?$' -or $pieces -contains $_.Name) -and
                -not (Test-Link $_)
        })
    if (-not $files) { return }
    Say 'Downloaded files in ' (In-Colour White $Downloads) ':'
    $total = 0
    foreach ($file in $files) {
        $total += $file.Length
        Write-Line '  ', (In-Colour Red '-'), " $($file.Name)"
    }
    $question = (In-Colour Red 'Delete'), ' these downloaded city files (', (In-Colour Yellow (Format-Size $total)),
        ')? The installed city does not need them.'
    if (-not (Read-YesToDelete $question)) { return }
    foreach ($file in $files) {
        Remove-Item -LiteralPath $file.FullName -Force
        Say (In-Colour Red 'Deleted') " $($file.FullName)."
    }
}

# A folder of the kind that the script installs.
function Test-CityFolder([string]$Folder) {
    return (Test-RealFolder (Join-Path $Folder 'city')) -and (Test-RealFolder (Join-Path $Folder 'gardens'))
}

function Remove-OtherCities([string]$CityFolder) {
    $current = Get-Item -LiteralPath $CityFolder -Force
    # Behind a link the city in use is a folder with another name, so none is offered then.
    if (Test-Link $current) { return }
    $others = Get-ChildItem -LiteralPath (Split-Path -Parent $CityFolder) -Directory -Force | Where-Object {
        $_.Name -match '^release-[A-Za-z0-9._-]+$' -and $_.Name -ne $current.Name -and
            -not (Test-Link $_) -and (Test-CityFolder $_.FullName)
    }
    foreach ($folder in $others) {
        $question = (In-Colour Red 'Delete'), ' another city version, ', (In-Colour White $folder.Name), ' (',
            (In-Colour Yellow (Format-Size (Get-FolderSize $folder.FullName))),
            ')? Another copy of the game may still need it.'
        if ((Read-YesToDelete $question) -and (Test-RealFolder $folder.FullName)) {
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
    $question = (In-Colour Red 'Delete'), ' what the build left in ', (In-Colour White 'target\release'), ' (',
        (In-Colour Yellow (Format-Size $total)),
        ')? The game keeps working, but the next update compiles everything again.'
    if (-not (Read-YesToDelete $question)) { return }
    foreach ($folder in $leftovers) {
        if (Test-RealFolder $folder) { Remove-Folder $folder }
    }
}

# ---- The Start menu and the desktop ----

# Empty where this computer has no such folder.
function Get-FolderOfTheUser([string]$Name) {
    return [Environment]::GetFolderPath($Name)
}

function Write-Shortcut([string]$Root, [string]$Folder) {
    $shortcut = (New-Object -ComObject WScript.Shell).CreateShortcut((Join-Path $Folder 'Aetherfall.lnk'))
    $shortcut.TargetPath = Join-Path $env:SystemRoot 'System32\WindowsPowerShell\v1.0\powershell.exe'
    $shortcut.Arguments = "-NoProfile -ExecutionPolicy Bypass -File `"$(Join-Path $Root 'aether.ps1')`""
    $shortcut.WorkingDirectory = $Root
    $shortcut.IconLocation = Join-Path $Root 'assets\icon\aetherfall.ico'
    $minimized = 7
    $shortcut.WindowStyle = $minimized
    $shortcut.Save()
}

function Add-Shortcuts([string]$Root) {
    $places = [ordered]@{ Programs = 'in the Start menu'; Desktop = 'on the desktop' }
    foreach ($name in $places.Keys) {
        $folder = Get-FolderOfTheUser $name
        if (-not $folder) { continue }
        try {
            Write-Shortcut $Root $folder
            Say-Done "Aetherfall is $($places[$name])."
        }
        catch { Say-Warning "The shortcut $($places[$name]) could not be written. aether.ps1 starts the game too. $($_.Exception.Message)" }
    }
}

# ---- Starting ----

function Start-Game([string]$Root) {
    Say-Done 'Aetherfall is ready. To start it later:'
    $script = Join-Path $Root 'aether.ps1'
    Write-Line (In-Colour Cyan "  powershell -ExecutionPolicy Bypass -File '$($script.Replace("'", "''"))'")
    if (-not (Read-Yes 'Start the game now?')) { return }
    & $script
    if ($LASTEXITCODE -ne 0) { throw 'the game stopped with an error, see its messages above.' }
}

# A git pull while this script runs can make the source need another city than the one installed.
function Assert-SameCity([string]$Root, [string]$CityFolder) {
    $needed = & (Join-Path $Root 'tools\install_city.ps1') -Target
    if ($needed -ne $CityFolder) {
        throw "the copy of the game changed while this ran: it now needs the city $(Split-Path -Leaf $needed), not $(Split-Path -Leaf $CityFolder). Run this again."
    }
}

function Install-InCheckout([string]$Root) {
    Push-Location -LiteralPath $Root
    try {
        # Run here and not in another PowerShell: its printed text can lose letters of a user name.
        $cityFolder = & (Join-Path $Root 'tools\install_city.ps1') -Target
        $list = Read-ArchiveList $Root
        Install-City $Root $list $cityFolder
        Assert-SameCity $Root $cityFolder
        Build-Game $Root
        Assert-SameCity $Root $cityFolder
        Add-Shortcuts $Root
        if (Test-Terminal) {
            Remove-Downloads $list (Join-Path (Split-Path -Parent $cityFolder) 'downloads')
            Remove-OtherCities $cityFolder
            Remove-BuildLeftovers $Root
        }
        Start-Game $Root
    }
    finally { Pop-Location }
}

function Write-IntoIgnored([string]$Root) {
    if (-not $Into) { return }
    $named = Resolve-Path -LiteralPath (Expand-Home $Into) -ErrorAction SilentlyContinue
    if ($named -and $named.ProviderPath.TrimEnd('\') -eq $Root.TrimEnd('\')) { return }
    Say-Warning "-Into counts only outside a copy of the game. Using $Root."
}

function Invoke-Install([string]$Root) {
    $ErrorActionPreference = 'Stop'
    if (-not (Test-Terminal)) {
        Say-Warning 'There is no terminal to ask in. The city and the game are installed all the same, but tools only with -Yes. Nothing is deleted and the game is not started.'
    }
    if ($env:PROCESSOR_ARCHITECTURE -ne 'AMD64') {
        Say-Warning "Nobody has tried the game on Windows on $env:PROCESSOR_ARCHITECTURE yet. Going on."
    }
    if (Test-Checkout $Root) {
        Write-IntoIgnored $Root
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
        Say-Error "$_"
        # Run through "iex" there is no file, and "exit" would close the player's window.
        if ($PSCommandPath) { exit 1 }
    }
}
