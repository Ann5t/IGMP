param(
    [Parameter(Mandatory)][string]$Serial,
    [string]$To='lab/android-logs',
    [int]$Port=5037,
    [switch]$Lab,
    [switch]$Legacy
)
$ErrorActionPreference='Stop'
$arguments=@('--serial',$Serial,'--to',$To,'--port',$Port)
if ($Lab) { $arguments+='--lab' }
if ($Legacy) { $arguments+='--legacy' }
Push-Location -LiteralPath "$PSScriptRoot/.."
try {
    python -B tools/android_logs.py @arguments
    if ($LASTEXITCODE) { throw 'Could not read Android diagnostics' }
} finally {
    Pop-Location
}
