; Build with scripts/Build-Windows.ps1 -Zip -Installer.
#ifndef PayloadDir
  #error PayloadDir is required
#endif
#ifndef AppVersion
  #define AppVersion "5.12.0"
#endif
#define ProductId "dev.lumabrowse.desktop"

[Setup]
AppId={code:SetupId}
CreateUninstallRegKey=not IsIsolatedDrill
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
Compression=lzma2/ultra64
LZMAUseSeparateProcess=yes
SolidCompression=yes
CloseApplications=yes
RestartApplications=no
; AppId is resolved at runtime, after language and privilege selection.
UsePreviousLanguage=no
UsePreviousPrivileges=no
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
{ Only the isolated upgrade drill suppresses registration. Keep the normal
  installation and the registration test on the original product identity. }
function IsIsolatedDrill: Boolean;
begin
  Result := WizardSilent and (GetEnv('LUMA_INSTALL_TEST') = '1') and
    (GetEnv('LUMA_INSTALL_DRILL') = '1');
end;

function SetupId(Param: String): String;
begin
  Result := '{#ProductId}';
  if IsIsolatedDrill then Result := Result + '.isolated';
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  Result := '';
  if (GetEnv('LUMA_INSTALL_DRILL') = '1') and
     (not IsIsolatedDrill or (CompareText(ExpandConstant('{app}'), GetEnv('LUMA_INSTALL_TARGET')) <> 0)) then
    Result := 'Invalid isolated installation target';
end;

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