param([Parameter(Mandatory)][string]$Serial,[string]$To='lab/android-logs')
$ErrorActionPreference='Stop'
$PSNativeCommandUseErrorActionPreference=$true
Set-Location "$PSScriptRoot/.."
New-Item -ItemType Directory -Path $To -Force|Out-Null
$files=adb -s $Serial shell run-as dev.igmp ls no_backup/diagnostics
foreach($file in $files){
    if($file -notmatch '^[0-9]+-[0-9]+(-[0-9]+)?\.jsonl$'){continue}
    # Preserve bytes even if the last line was truncated by an abrupt stop.
    adb -s $Serial exec-out run-as dev.igmp cat "no_backup/diagnostics/$file" > "$To/$file"
}
Get-ChildItem $To -Filter '*.jsonl'|Select-Object Name,Length
