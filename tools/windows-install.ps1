param([switch]$Uninstall,[switch]$CheckOnly)
$ErrorActionPreference='Stop'
$dir=Join-Path $env:LOCALAPPDATA 'Programs/IGMP'
$dest=Join-Path $dir 'igmp.exe'
$link=Join-Path ([Environment]::GetFolderPath('Programs')) 'IGMP.lnk'
$source=Join-Path $PSScriptRoot '../out/igmp.exe'
$marker=Join-Path $dir '.managed-by-igmp'
if ((Test-Path -LiteralPath $dest) -or (Test-Path -LiteralPath $link)) {
    if (!(Test-Path -LiteralPath $marker)) {throw 'Existing installation is not managed by this script.'}
}
if ($CheckOnly) {Get-FileHash -LiteralPath $source;return}
if (Get-Process igmp -ErrorAction SilentlyContinue | Where-Object Path -eq $dest) {throw 'Exit IGMP from the tray first.'}
if ($Uninstall) {
    if (!(Test-Path -LiteralPath $marker)) {return}
    foreach ($item in @($link,$dest,$marker)) {
        if (Test-Path -LiteralPath $item) {Remove-Item -LiteralPath $item -Force}
    }
    return
}
New-Item -ItemType Directory -Force -Path $dir | Out-Null
Copy-Item -LiteralPath $source -Destination $dest -Force
Set-Content -LiteralPath $marker -Value 'IGMP'
$shortcut=(New-Object -ComObject WScript.Shell).CreateShortcut($link)
$shortcut.TargetPath=$dest
$shortcut.WorkingDirectory=$dir
$shortcut.Save()
