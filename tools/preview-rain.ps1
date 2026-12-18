# Recreate the recorded meadow and shorten only the time until weather changes.
# The player gets a private profile containing a silent music file and rain only.
param([string]$Executable="$PSScriptRoot/../out/igmp.exe",
      [string]$Assets=$env:IGMP_ASSETS,
      [switch]$PrepareOnly)
$ErrorActionPreference='Stop'
$binary=(Resolve-Path -LiteralPath $Executable).Path
$base=Join-Path $env:LOCALAPPDATA 'IGMP/dev'
$roots=@($Assets,"$base/assets","$base/listen-26.4/assets","$env:APPDATA/.minecraft/assets","$env:APPDATA/PrismLauncher/assets")
$profile=Join-Path $base 'rain-preview'
$dir=Join-Path $profile 'IGMP/dev'
New-Item -ItemType Directory -Force "$dir/music" | Out-Null
$ids=Get-Content "$PSScriptRoot/../crates/core/src/pools.tsv"|Where-Object {$_ -match '^0 12 '}|ForEach-Object {($_ -split ' ')[2]}
foreach($id in $ids){
    $rel="objects/$($id.Substring(0,2))/$id"
    $dst=Join-Path "$dir/assets" $rel
    if((Test-Path -LiteralPath $dst) -and (Get-FileHash $dst -Algorithm SHA1).Hash -eq $id){continue}
    $match=$null
    foreach($root in $roots){
        if(!$root){continue}
        $file=Join-Path $root $rel
        if((Test-Path -LiteralPath $file) -and (Get-FileHash $file -Algorithm SHA1).Hash -eq $id){$match=$file;break}
    }
    if(!$match){throw "Missing rain object $id. Prepare 26.4 in IGMP first."}
    New-Item -ItemType Directory -Force (Split-Path $dst)|Out-Null
    Copy-Item -LiteralPath $match -Destination $dst
}
# No BOM: the JSON parser expects a digit or opening brace at byte zero.
$utf8=[Text.UTF8Encoding]::new($false)
[IO.File]::WriteAllText("$dir/world-v1.json",'{"time_ms":188995,"scene":4,"rain":true,"thunder":false,"rain_in":100,"thunder_in":74752,"move_in":6636,"seed":12734811451546951112,"site":14677366365929356601,"elapsed":39788995}',$utf8)
$wav=[IO.BinaryWriter]::new([IO.File]::Create("$dir/music/quiet.wav"))
try {
    $wav.Write([Text.Encoding]::ASCII.GetBytes('RIFF'))
    $wav.Write([int]96036)
    $wav.Write([Text.Encoding]::ASCII.GetBytes('WAVEfmt '))
    $wav.Write([int]16)
    $wav.Write([int16]1)
    $wav.Write([int16]1)
    $wav.Write([int]24000)
    $wav.Write([int]48000)
    $wav.Write([int16]2)
    $wav.Write([int16]16)
    $wav.Write([Text.Encoding]::ASCII.GetBytes('data'))
    $wav.Write([int]96000)
    $wav.Write([byte[]]::new(96000))
} finally {$wav.Dispose()}
if($PrepareOnly){return}
$info=New-Object Diagnostics.ProcessStartInfo
$info.FileName=$binary
$info.Arguments='--music-lab'
$info.UseShellExecute=$false
$info.EnvironmentVariables['LOCALAPPDATA']=$profile
$info.EnvironmentVariables['APPDATA']=$profile
$info.EnvironmentVariables['IGMP_ASSETS']="$dir/assets"
$player=[Diagnostics.Process]::Start($info)
$player.WaitForExit()
if($player.ExitCode -ne 0){throw "Preview exited with $($player.ExitCode)"}
