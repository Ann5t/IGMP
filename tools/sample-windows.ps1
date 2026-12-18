# Working-set metadata for one player. Never reads the audio buffer.
param([Parameter(Mandatory)][int]$ProcessId,[ValidateRange(5,3600)][int]$Interval=15,
      [string]$Output="lab/process-$ProcessId.csv")
$ErrorActionPreference='Stop'
$p=Get-Process -Id $ProcessId
if($p.ProcessName -ne 'igmp'){throw 'Expected the IGMP player'}
if(Test-Path -LiteralPath $Output){throw 'Choose a fresh sample file'}
$parent=Split-Path $Output
if($parent){New-Item -ItemType Directory -Force $parent|Out-Null}
if(!('IgmpResident' -as [type])){
Add-Type @"
using System;
using System.Runtime.InteropServices;
public static class IgmpResident {
 [DllImport("psapi.dll",SetLastError=true)]
 static extern bool QueryWorkingSet(IntPtr process, [Out] UIntPtr[] pages, int bytes);
 static UIntPtr[] pages = new UIntPtr[32768];
 public static long PrivateBytes(IntPtr process) {
    for(int attempt=0;attempt<4;attempt++){
      if(QueryWorkingSet(process,pages,pages.Length*IntPtr.Size)){
        long count=0;
        int n=checked((int)pages[0].ToUInt64());
        for(int i=1;i<=n;i++) if((pages[i].ToUInt64() & 256UL)==0) count++;
        return count*Environment.SystemPageSize;
      }
      if(Marshal.GetLastWin32Error()!=24 || pages.Length>=262144)break;
      Array.Resize(ref pages,pages.Length*2);
    }
    return -1;
 }
}
"@
}
$watch=[Diagnostics.Stopwatch]::StartNew()
$last=$p.TotalProcessorTime.TotalMilliseconds
$previous=0
while(!$p.WaitForExit(1000*$Interval)){
    $p.Refresh()
    if($p.HasExited){break}
    $now=$watch.ElapsedMilliseconds
    $cpu=$p.TotalProcessorTime.TotalMilliseconds
    $resident=[IgmpResident]::PrivateBytes($p.Handle)
    [pscustomobject]@{
        time=(Get-Date -Format o)
        core_pct=[math]::Round(100*($cpu-$last)/($now-$previous),3)
        ws_mb=[math]::Round($p.WorkingSet64/1MB,2)
        private_mb=[math]::Round($p.PrivateMemorySize64/1MB,2)
        resident_private_mb=if($resident -ge 0){[math]::Round($resident/1MB,2)}
        handles=$p.HandleCount
        threads=$p.Threads.Count
        responsive=$p.Responding
    }|Export-Csv $Output -Append
    $previous=$now
    $last=$cpu
}
