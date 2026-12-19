param([switch]$Uninstall,[switch]$CheckOnly)
$ErrorActionPreference='Stop'
if (!$Uninstall) {
    $manifest = Get-Content -Raw -LiteralPath "$PSScriptRoot/../Cargo.toml"
    if ($manifest -notmatch '(?m)^version\s*=\s*"(\d+\.\d+\.\d+)(?:-dev|-preview\.1)?"') {
        throw 'Cannot determine the preview version.'
    }
    $setup = Join-Path $PSScriptRoot "../out/IGMP-$($Matches[1])-Windows-x64-Setup.exe"
    if (!(Test-Path -LiteralPath $setup -PathType Leaf)) {
        throw 'Build the installer first with tools/preview.py --portable DIR --notices FILE --packages.'
    }
    if ($CheckOnly) { Get-FileHash -LiteralPath $setup; return }
    $process = Start-Process -FilePath $setup -Wait -PassThru
    if ($process.ExitCode -ne 0) { throw "Setup ended with code $($process.ExitCode)." }
    return
}

# Only remove an old, script-managed prototype. Current previews register
# their own uninstaller and live in a different directory.
$dir=Join-Path $env:LOCALAPPDATA 'Programs/IGMP'
$dest=Join-Path $dir 'igmp.exe'
$link=Join-Path ([Environment]::GetFolderPath('Programs')) 'IGMP.lnk'
$marker=Join-Path $dir '.managed-by-igmp'
if (!(Test-Path -LiteralPath $marker -PathType Leaf)) {
    Write-Output 'No legacy installation found. To remove IGMP Listening use Windows Settings > Apps.'
    return
}
if ((Get-Item -LiteralPath $dir).LinkType -or (Get-Item -LiteralPath $marker).LinkType -or
    (Get-Content -LiteralPath $marker -Raw).Trim() -cne 'IGMP') {
    throw 'Existing installation is not managed by this script.'
}
if (Test-Path -LiteralPath $link) {
    $shortcut=(New-Object -ComObject WScript.Shell).CreateShortcut($link)
    if ($shortcut.TargetPath -ne $dest) {throw 'Unrelated shortcut. No files removed.'}
}
if ($CheckOnly) {Get-Item -LiteralPath $marker;return}
if (Get-Process -Name igmp -ErrorAction SilentlyContinue | Where-Object Path -eq $dest) {throw 'Exit IGMP from the tray first.'}
foreach ($item in @($link,$dest,$marker)) {
    if (Test-Path -LiteralPath $item -PathType Leaf) {Remove-Item -LiteralPath $item}
}
