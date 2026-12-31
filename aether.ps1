# Start the game that install.ps1 has built, without building again. macOS and Linux have aether.sh.
#   powershell -ExecutionPolicy Bypass -File aether.ps1 [OPTIONS OF THE GAME]
$ErrorActionPreference = 'Stop'

# The installer's note begins with the version it has built. There is none after a build of changed
# files, and a copy without git has no version to compare.
function Test-FromAnotherVersion {
    if (-not (Get-Command git -ErrorAction SilentlyContinue) -or -not (Test-Path -LiteralPath '.git')) { return $false }
    $wanted = & git rev-parse HEAD 2>$null
    if ($LASTEXITCODE -ne 0) { return $false }
    $stamp = 'target\release\.install-sh'
    $built = if (Test-Path -LiteralPath $stamp) { "$(Get-Content -LiteralPath $stamp -Raw)".Split(' ')[0] }
    return $built -and $built -ne $wanted
}

$program = Join-Path $PSScriptRoot 'target\release\aetherfall.exe'
if (-not (Test-Path -LiteralPath $program)) {
    [Console]::Error.WriteLine('aether: the game is not built yet. Run install.ps1 first.')
    exit 1
}
$assetRootBefore = $env:BEVY_ASSET_ROOT
Push-Location -LiteralPath $PSScriptRoot
try {
    if (Test-FromAnotherVersion) {
        Write-Warning 'the built game may be from another version than the files here. install.ps1 brings it up to date.'
    }
    $env:BEVY_ASSET_ROOT = $PSScriptRoot
    & $program @args
}
finally {
    $env:BEVY_ASSET_ROOT = $assetRootBefore
    Pop-Location
}
exit $LASTEXITCODE
