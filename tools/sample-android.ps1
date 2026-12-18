# Read-only monitoring. Never changes screen state, battery simulation or audio routes.
param([Parameter(Mandatory)][string]$Serial,
      [ValidateRange(1,100000)][int]$Count=21,
      [ValidateRange(5,3600)][int]$Interval=60,
      [string]$Output='lab/android.csv')
$ErrorActionPreference='Stop'
if(Test-Path -LiteralPath $Output){throw 'Choose a fresh sample file'}
$parent=Split-Path $Output
if($parent){New-Item -ItemType Directory -Force $parent|Out-Null}
function Read-IgmpDevice {
    $result=adb -s $Serial shell @args
    if($LASTEXITCODE){throw "Device query failed: $($args[0])"}
    $result
}
$hz=[int](Read-IgmpDevice getconf CLK_TCK)
if($hz -le 0){throw 'Invalid CLK_TCK'}
$virtual=(Read-IgmpDevice getprop ro.kernel.qemu) -eq '1'
$firstProc=$null
for($i=0;$i -lt $Count;$i++){
    $proc=Read-IgmpDevice pidof dev.igmp
    if($proc -notmatch '^\d+$'){throw 'Expected one IGMP process'}
    if(!$firstProc){$firstProc=$proc}
    if($firstProc -ne $proc){throw 'Player restarted. Keep this run separate.'}
    $stat=(Read-IgmpDevice run-as dev.igmp cat "/proc/$proc/stat") -split '\s+'
    $power=(Read-IgmpDevice dumpsys power|Select-String 'mWakefulness='|Select-Object -First 1).Line.Trim()
    $fg=[bool](Read-IgmpDevice dumpsys activity services dev.igmp|Select-String 'isForeground=true')
    $battery=(Read-IgmpDevice dumpsys battery) -join " "
    $m=[regex]::Match($battery,'Charge counter:\s+(\d+)')
    $plugged=$battery -match '(AC|USB|Wireless|Dock) powered: true'
    $mem=(Read-IgmpDevice dumpsys meminfo dev.igmp) -join ' '
    if($mem -notmatch 'TOTAL PSS:\s+(\d+)\s+TOTAL RSS:\s+(\d+)'){throw 'Missing memory counters'}
    [pscustomobject]@{
        utc=[datetime]::UtcNow.ToString('o')
        proc=$proc
        ticks=[int64]$stat[13]+[int64]$stat[14]
        hz=$hz
        pss_kib=$Matches[1]
        rss_kib=$Matches[2]
        state=$power
        foreground=$fg
        emulator=[bool]$virtual
        plugged=$plugged
        charge_counter=if(!$virtual -and $m.Success){$m.Groups[1].Value}
    }|Export-Csv $Output -Append
    if($i+1 -lt $Count){Start-Sleep -Seconds $Interval}
}
