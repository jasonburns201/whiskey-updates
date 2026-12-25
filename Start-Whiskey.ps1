param([switch]$CheckOnly)
$ErrorActionPreference = 'Stop'
$installer = Join-Path $PSScriptRoot 'Whiskey.exe'
if (!(Test-Path -LiteralPath $installer)) {
    throw 'Download Whiskey.exe from https://github.com/jasonburns201/whiskey-updates/releases/latest/download/Whiskey.exe and put it beside this script.'
}
if ($CheckOnly) { & $installer --install-only } else { & $installer }
exit $LASTEXITCODE
