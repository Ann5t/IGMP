param([ValidateRange(4,7200)][int]$Seconds=165,[string]$Exe="out/igmp-s10.exe")
$ErrorActionPreference="Stop"
$root=Join-Path $PSScriptRoot ".."
$log=Join-Path $root ("lab/s10-"+[guid]::NewGuid())
New-Item -ItemType Directory -Path $log -Force|Out-Null
$old=$env:LOCALAPPDATA
$duration=$env:IGMP_REMIX_SECONDS
try {
 $env:LOCALAPPDATA=$log
 $env:IGMP_REMIX_SECONDS="$Seconds"
 $p=Start-Process -FilePath (Join-Path $root $Exe) -ArgumentList @("--remix-lab","--offline") -PassThru -WindowStyle Hidden -RedirectStandardError "$log/run.log"
} finally {$env:LOCALAPPDATA=$old;$env:IGMP_REMIX_SECONDS=$duration}
$timer=[Diagnostics.Stopwatch]::StartNew()
while(!$p.WaitForExit(2000)){
 $p.Refresh()
 if($timer.Elapsed.TotalSeconds -gt $Seconds+50){throw "Timeout for test process $($p.Id)"}
 [pscustomobject]@{s=$timer.Elapsed.TotalSeconds;cpu=$p.TotalProcessorTime.TotalSeconds;mb=$p.WorkingSet64/1MB}|Export-Csv -Append -NoTypeInformation "$log/stats.csv"
}
$report=Get-Content "$log/run.log" -Raw
if($p.ExitCode -ne 0 -or $report -notmatch 't=4 phase=7 remix=true' -or $report -notmatch 't=6 phase=4 remix=true' -or $report -notmatch 't=8 phase=7 remix=true' -or $report -notmatch 't=16 phase=[17] remix=false' -or $report -notmatch "t=$($Seconds+16) phase=7 remix=true"){throw "Check $log/run.log"}
$rows=Import-Csv "$log/stats.csv"|Where-Object {[double]$_.s -ge 19}
if($rows.Count -gt 1){
 $cpu=100*([double]$rows[-1].cpu-[double]$rows[0].cpu)/([double]$rows[-1].s-[double]$rows[0].s)
 "CPU percent per core {0:N3}. Average MiB {1:N2}" -f $cpu,($rows|Measure-Object mb -Average).Average
}
$log
