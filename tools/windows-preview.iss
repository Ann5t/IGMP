; Inno Setup 6, compiled only from the verified staging directory.
[Setup]
#ifdef TestInstall
AppId=IGMP.Listening.IsolatedTest
DefaultDirName={src}\Installed
#else
AppId=IGMP.Listening.Preview
DefaultDirName={localappdata}\Programs\IGMP Listening
#endif
AppName=IGMP
AppVersion={#ProductVersion}
AppPublisher=IGMP contributors
AppPublisherURL=https://github.com/Ann5t/IGMP
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
DefaultGroupName=IGMP
DisableDirPage=yes
DisableProgramGroupPage=yes
DisableReadyPage=no
DisableReadyMemo=yes
WizardStyle=modern
ShowLanguageDialog=no
LanguageDetectionMethod=uilanguage
UninstallDisplayIcon={app}\IGMP.exe
Compression=lzma2/fast
SolidCompression=yes
AllowCancelDuringInstall=yes
CloseApplications=no
RestartApplications=no
OutputBaseFilename=IGMP-{#ProductVersion}-Windows-x64-Setup
#ifdef TestInstall
; The isolated install test never registers this copy as the user's program.
CreateUninstallRegKey=no
UsePreviousAppDir=no
UsePreviousLanguage=no
UsePreviousGroup=no
#endif

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "zhcn"; MessagesFile: "compiler:Default.isl"

[LangOptions]
zhcn.LanguageName=简体中文
zhcn.LanguageID=$0804
zhcn.DialogFontName=Microsoft YaHei UI
zhcn.DialogFontSize=9

[Messages]
zhcn.SetupAppTitle=安装
zhcn.SetupWindowTitle=安装 %1
zhcn.ButtonInstall=安装(&I)
zhcn.ButtonBack=上一步(&B)
zhcn.ButtonNext=下一步(&N)
zhcn.ButtonCancel=取消
zhcn.ButtonFinish=完成(&F)
zhcn.ButtonYes=是(&Y)
zhcn.ButtonNo=否(&N)
zhcn.ButtonOK=确定
zhcn.ExitSetupTitle=退出安装
zhcn.ExitSetupMessage=安装尚未完成。现在退出吗？
zhcn.WizardReady=准备安装
zhcn.ReadyLabel1=将为当前用户安装 [name/ver] 和两款声景的合成示例。确认后 Minecraft 默认世界会下载约 400 MiB 音频。
zhcn.ReadyLabel2b=如果旧版仍在运行，请先从托盘退出。点击「安装」继续。
zhcn.WizardInstalling=正在安装
zhcn.InstallingLabel=正在安装 [name] 和声景库，请稍候。
zhcn.StatusExtractFiles=正在复制文件…
zhcn.StatusCreateIcons=正在创建快捷方式…
zhcn.FinishedHeadingLabel=安装完成
zhcn.FinishedLabel=[name] 已安装。下次可以从开始菜单打开。
zhcn.FinishedLabelNoIcons=[name] 已安装。
zhcn.UninstallAppTitle=卸载
zhcn.UninstallAppFullTitle=卸载 %1
zhcn.ConfirmUninstall=确认卸载 %1 和随附声景吗？本机的设置、缓存和播放记录将保留。
zhcn.UninstallStatusLabel=正在卸载 %1，请稍候。
zhcn.UninstalledAll=%1 已卸载。
en.ReadyLabel1=Install [name/ver] with two synthesized demos. The default Minecraft world downloads about 400 MiB of audio after confirmation.
en.ReadyLabel2b=Exit the previous version from the system tray before installing.

[Files]
Source: "{#Stage}\IGMP.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Stage}\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Stage}\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Stage}\THIRD-PARTY.zip"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Stage}\library\blobs\*"; DestDir: "{app}\library\blobs"; Flags: ignoreversion
Source: "{#Stage}\library\catalog.json"; DestDir: "{app}\library"; Flags: ignoreversion

[Icons]
#ifdef TestInstall
Name: "{app}\IGMP Listening"; Filename: "{app}\IGMP.exe"; WorkingDir: "{app}"
#else
Name: "{userprograms}\IGMP Listening"; Filename: "{app}\IGMP.exe"; WorkingDir: "{app}"
#endif

[Run]
Filename: "{app}\IGMP.exe"; Description: "{cm:LaunchProgram,IGMP}"; Flags: postinstall nowait skipifsilent

[CustomMessages]
en.LaunchProgram=Open %1
zhcn.LaunchProgram=打开 %1
