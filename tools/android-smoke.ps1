# Only use this on a dedicated test emulator: it operates power and media keys.
param([Parameter(Mandatory)][string]$Serial,[string]$Output='lab/android-smoke')
$ErrorActionPreference='Stop'
$PSNativeCommandUseErrorActionPreference=$true
Set-Location "$PSScriptRoot/.."
function Invoke-TestDevice { adb -s $Serial @args }
if((Invoke-TestDevice shell getprop ro.kernel.qemu).Trim() -ne '1'){throw 'Only run against an emulator'}
$null=New-Item -ItemType Directory -Force $Output
function Read-Playback {
    $name=Invoke-TestDevice shell run-as dev.igmp ls no_backup/diagnostics |Where-Object {$_ -like '*.jsonl'} |Sort-Object -Descending|Select-Object -First 1
    if(!$name){throw 'No journal'}
    $script:path="no_backup/diagnostics/$name"
    $script:fileName=$name
    Invoke-TestDevice shell run-as dev.igmp cat $script:path|ForEach-Object {$_|ConvertFrom-Json}
}
Invoke-TestDevice shell input keyevent KEYCODE_WAKEUP
Invoke-TestDevice shell wm dismiss-keyguard
Invoke-TestDevice shell am start -W -n dev.igmp/.Main -a dev.igmp.LAB --el gap 10000
Start-Sleep -Seconds 3
adb -s $Serial exec-out screencap -p > "$Output/playing.png"
Invoke-TestDevice shell input keyevent KEYCODE_HOME
Invoke-TestDevice shell input keyevent KEYCODE_SLEEP
Start-Sleep -Seconds 5
$rows=Read-Playback
if(!($rows.event -contains 'gap_deadline')){throw 'Did not enter gap'}
Invoke-TestDevice shell cmd media_session dispatch pause
Start-Sleep -Seconds 11
$rows=Read-Playback
if(!($rows.event -contains 'pause') -or ($rows |Where-Object {$_.event -eq 'request' -and $_.value -eq 2})){throw 'Pause was not honored'}
Invoke-TestDevice shell cmd media_session dispatch play
Start-Sleep -Seconds 17
$rows=Read-Playback
$rows|Format-Table elapsed_ms,event,value
adb -s $Serial exec-out run-as dev.igmp cat $script:path > "$Output/$script:fileName"
python -B tools/inspect_logs.py "$Output/$script:fileName"
if((($rows|Where-Object event -eq first_head).value -join ',') -ne '1,2' -or $rows[-1].event -ne 'exit' -or $rows[-1].value -ne 5){throw 'Resume did not complete'}
$delta=($rows|Where-Object event -eq late_ms).value
if($null -eq $delta -or [math]::Abs($delta) -gt 1000){throw 'Resume timing failed'}
"Resume verified, observed delay $delta ms"
