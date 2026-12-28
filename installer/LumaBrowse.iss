; Build with scripts/Build-Windows.ps1 -Zip -Installer.
#ifndef PayloadDir
  #error PayloadDir is required
#endif
#ifndef AppVersion
  #error AppVersion is required
#endif
#define ProductId "dev.lumabrowse.desktop"

[Setup]
AppId={#ProductId}
AppName=lulu浏览器
AppVersion={#AppVersion}
AppPublisher=lulu浏览器
AppPublisherURL=https://github.com/Ararataki-number-one/LumaBrowse
AppUpdatesURL=https://github.com/Ararataki-number-one/LumaBrowse/releases
DefaultDirName={autopf}\LumaBrowse
DefaultGroupName=lulu浏览器
DisableDirPage=no
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
WizardStyle=modern
Compression=lzma2
SolidCompression=yes
CloseApplications=yes
RestartApplications=no
UsePreviousTasks=yes
UsePreviousAppDir=yes
UninstallDisplayName=lulu浏览器
UninstallDisplayIcon={app}\LumaBrowse.exe
SetupIconFile=..\src-tauri\icons\icon.ico
VersionInfoVersion={#AppVersion}.0
VersionInfoProductName=lulu浏览器
VersionInfoProductVersion={#AppVersion}
OutputBaseFilename=LumaBrowse-v{#AppVersion}-Windows-x64-Setup

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"
Name: "zhCN"; MessagesFile: "compiler:Default.isl,ChineseSimplified.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"

[InstallDelete]
Type: files; Name: "{code:ShellFolder|desktop}\LumaBrowse.lnk"
Type: files; Name: "{code:ShellFolder|group}\LumaBrowse.lnk"

[Files]
; Only deploy the portable release allowlist. Inno owns just these files.
Source: "{#PayloadDir}\LumaBrowse.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#PayloadDir}\lumactl.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#PayloadDir}\WebView2Loader.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#PayloadDir}\LICENSE.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#PayloadDir}\SHA256SUMS.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#PayloadDir}\licenses\*"; DestDir: "{app}\licenses"; Flags: ignoreversion recursesubdirs

[Icons]
Name: "{code:ShellFolder|group}\lulu浏览器"; Filename: "{app}\LumaBrowse.exe"; WorkingDir: "{app}"; IconFilename: "{app}\LumaBrowse.exe"; AppUserModelID: "{#ProductId}"
Name: "{code:ShellFolder|desktop}\lulu浏览器"; Filename: "{app}\LumaBrowse.exe"; WorkingDir: "{app}"; IconFilename: "{app}\LumaBrowse.exe"; AppUserModelID: "{#ProductId}"; Tasks: desktopicon

[Run]
Filename: "{app}\LumaBrowse.exe"; Description: "{cm:LaunchProgram,lulu浏览器}"; WorkingDir: "{app}"; Flags: nowait postinstall skipifsilent runasoriginaluser

[Code]
function ShellFolder(Kind: String): String;
begin
  { Silent integration tests never resolve a live desktop or Start menu.
    The override is confined to the test installation, not a caller-supplied path. }
  if WizardSilent and (GetEnv('LUMA_INSTALL_TEST') = '1') then
    Result := ExpandConstant('{app}\test-shell\') + Kind
  else if Kind = 'desktop' then
    Result := ExpandConstant('{autodesktop}')
  else
    Result := ExpandConstant('{group}');
end;