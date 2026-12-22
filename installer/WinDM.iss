; WinDM Inno Setup 6.6+ Script
; Local usage: ISCC.exe /DAppVersion=0.1.0 installer\WinDM.iss

#ifndef AppName
  #define AppName "WinDM"
#endif

#ifndef AppVersion
  #define AppVersion "0.1.0"
#endif

#ifndef AppPublisher
  #define AppPublisher "WinDM Contributors"
#endif

#ifndef AppExeName
  #define AppExeName "windm.exe"
#endif

#ifndef ExePath
  #define ExePath "..\target\release\windm.exe"
#endif

#ifndef OutputDir
  #define OutputDir "..\dist"
#endif

[Setup]
AppId={{C3F82E4A-91B7-46D2-A510-7D4C8B9E2F15}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher={#AppPublisher}
DefaultDirName={autopf}\{#AppName}
DefaultGroupName={#AppName}
AllowNoIcons=yes
LicenseFile=..\LICENSE
OutputDir={#OutputDir}
OutputBaseFilename={#AppName}-Setup-{#AppVersion}-windows-x64
SetupIconFile=..\crates\windm-app\assets\windm.ico
UninstallDisplayIcon={app}\{#AppExeName}
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=commandline
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
DisableProgramGroupPage=yes
AppMutex=Local\WinDM_SingleInstance
CloseApplications=yes
RestartApplications=no

[Languages]
Name: "chinesesimplified"; MessagesFile: ".\ChineseSimplified.isl"
Name: "chinesetraditional"; MessagesFile: ".\ChineseTraditional.isl"
Name: "english"; MessagesFile: "compiler:Default.isl"
Name: "japanese"; MessagesFile: "compiler:Languages\Japanese.isl"
Name: "korean"; MessagesFile: "compiler:Languages\Korean.isl"

[CustomMessages]
chinesesimplified.CleanUserDataPrompt=是否同时删除用户配置、下载记录数据库（windm.db）及种子缓存？%n%n路径：%LOCALAPPDATA%\WinDM
chinesetraditional.CleanUserDataPrompt=是否同時刪除使用者設定、下載紀錄資料庫（windm.db）及種子快取？%n%n路徑：%LOCALAPPDATA%\WinDM
english.CleanUserDataPrompt=Do you also want to remove user settings, download history (windm.db), and cached torrent metadata?%n%nPath: %LOCALAPPDATA%\WinDM
japanese.CleanUserDataPrompt=ユーザー設定、ダウンロード履歴データベース（windm.db）、およびキャッシュされたトレント情報も削除しますか？%n%nパス：%LOCALAPPDATA%\WinDM
korean.CleanUserDataPrompt=사용자 설정, 다운로드 기록 데이터베이스(windm.db) 및 캐시된 토렌트 메타데이터도 함께 삭제하시겠습니까?%n%n경로: %LOCALAPPDATA%\WinDM

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"

[Files]
Source: "{#ExePath}"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\README.md"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\{#AppExeName}"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExeName}"; Tasks: desktopicon

[Run]
Filename: "{app}\{#AppExeName}"; Description: "{cm:LaunchProgram,{#StringChange(AppName, '&', '&&')}}"; Flags: nowait postinstall skipifsilent

[Code]
procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  DataDir: string;
begin
  if CurUninstallStep = usPostUninstall then
  begin
    DataDir := ExpandConstant('{localappdata}\WinDM');
    if DirExists(DataDir) and (not UninstallSilent) then
    begin
      if MsgBox(CustomMessage('CleanUserDataPrompt'), mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES then
        DelTree(DataDir, True, True, True);
    end;
  end;
end;
