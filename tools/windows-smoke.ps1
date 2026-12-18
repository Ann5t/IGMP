param([string]$Executable='out/igmp.exe',[string]$Output='lab/quick',[switch]$Pause,[int]$GapMs=90000)
$ErrorActionPreference='Stop'
$PSNativeCommandUseErrorActionPreference=$true
Set-Location "$PSScriptRoot/.."
$dir=New-Item -ItemType Directory -Force $Output
if(Test-Path "$dir/process.csv"){throw 'Select a fresh output directory.'}
$journal="$env:LOCALAPPDATA/IGMP/dev/diagnostics"
$meter='tools/meter/target/debug/igmp-meter.exe'
if(!(Test-Path $meter)){cargo build --manifest-path tools/meter/Cargo.toml --locked}
$arg=if($Pause){"--lab $GapMs 10000"}else{'--ui-lab'}
$length=if($Pause){[int]($GapMs/1000)+17}else{26}
$a=Start-Process $Executable -ArgumentList $arg -WindowStyle Hidden -PassThru -RedirectStandardError "$dir/stderr.txt"
$m=Start-Process $meter -ArgumentList "$($a.Id) $length" -WindowStyle Hidden -PassThru -RedirectStandardOutput "$dir/meter.csv"
while(!$a.HasExited){
 Get-Process -Id $a.Id -ErrorAction SilentlyContinue|Select-Object @{n='utc';e={[datetime]::UtcNow.ToString('o')}},Id,CPU,WorkingSet64,PrivateMemorySize64,Handles|Export-Csv "$dir/process.csv" -Append
 Start-Sleep -Milliseconds 500
}
$m.WaitForExit()
if($a.ExitCode -ne 0 -or $m.ExitCode -ne 0){throw 'Playback or meter failed'}
$latest=Get-ChildItem "$journal/*-$($a.Id)-*.jsonl"|Sort-Object LastWriteTime -Descending|Select-Object -First 1
if(!$latest){throw 'Missing journal'}
Copy-Item $latest.FullName $dir
if($Pause){python -B tools/inspect_logs.py $latest.FullName --gap $GapMs --pause}else{python -B tools/inspect_logs.py $latest.FullName --gap 10000}
$rows=Import-Csv "$dir/meter.csv"
$events=Get-Content $latest.FullName |ForEach-Object { $_|ConvertFrom-Json }
$end=($events|Where-Object event -eq drained|Select-Object -First 1).utc_ms
foreach($second in @($false,$true)){
 $group=$rows|Where-Object {([long]$_.utc_ms -gt $end) -eq $second}
 $peak=($group|Measure-Object -Property peak -Maximum).Maximum
 if($second -and $Pause){if($peak -gt 0.00001){throw 'Unexpected audio after pause'}}
 elseif($peak -lt 0.001){throw 'No measured output'}
 "second=$second peak=$peak"
}
