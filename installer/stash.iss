; Stash Windows installer (Inno Setup 6)
;
; Build from the repository root after `cargo build --release -p stash-app`:
;   "C:\Program Files (x86)\Inno Setup 6\ISCC.exe" /DAppVersion=1.0.1 installer\stash.iss

#ifndef AppVersion
  #define AppVersion "1.0.1"
#endif

#define AppName "Stash"
#define AppExeName "stash.exe"
#define AppPublisher "Stash contributors"
#define AppURL "https://github.com/devDocs404/Stash"

[Setup]
AppId={{5F1F854A-7DB3-4C6F-8A8C-B5FB13D9C651}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher={#AppPublisher}
AppPublisherURL={#AppURL}
AppSupportURL={#AppURL}/issues
AppUpdatesURL={#AppURL}/releases
DefaultDirName={autopf}\{#AppName}
DefaultGroupName={#AppName}
DisableProgramGroupPage=yes
DisableWelcomePage=no
LicenseFile=..\LICENSE
PrivilegesRequired=admin
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.19041
OutputDir=..\dist
OutputBaseFilename=Stash-Setup-v{#AppVersion}
SetupIconFile=..\assets\icon\stash.ico
WizardImageFile=..\assets\icon\wizard-large.png
WizardSmallImageFile=..\assets\icon\png\stash-256.png
UninstallDisplayIcon={app}\{#AppExeName}
UninstallDisplayName={#AppName}
WizardStyle=modern
Compression=lzma2/max
SolidCompression=yes
CloseApplications=no
RestartApplications=no
VersionInfoVersion={#AppVersion}.0
VersionInfoCompany={#AppPublisher}
VersionInfoDescription={#AppName} Setup
VersionInfoProductName={#AppName}
VersionInfoProductVersion={#AppVersion}

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "..\target\release\{#AppExeName}"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE-MIT"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE-APACHE"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\{#AppName}"; Filename: "{app}\{#AppExeName}"; IconFilename: "{app}\{#AppExeName}"; Comment: "Instant keyboard-first scratchpad"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExeName}"; IconFilename: "{app}\{#AppExeName}"; Comment: "Instant keyboard-first scratchpad"; Tasks: desktopicon

[Registry]
; Let Win+R / Windows Search resolve "stash" to the installed executable.
Root: HKLM; Subkey: "SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\{#AppExeName}"; ValueType: string; ValueName: ""; ValueData: "{app}\{#AppExeName}"; Flags: uninsdeletekey
Root: HKLM; Subkey: "SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\{#AppExeName}"; ValueType: string; ValueName: "Path"; ValueData: "{app}"; Flags: uninsdeletekey

[Run]
Filename: "{app}\{#AppExeName}"; Parameters: "--quit"; Flags: runhidden; StatusMsg: "Closing any running Stash instance..."
Filename: "{app}\{#AppExeName}"; Description: "{cm:LaunchProgram,{#AppName}}"; Flags: nowait postinstall skipifsilent

[Code]
var
  RemoveUserData: Boolean;

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  ResultCode: Integer;
  AppExe: String;
begin
  Result := '';
  AppExe := ExpandConstant('{app}\{#AppExeName}');
  // Stop an existing 1.0.1 install gracefully so it can flush a draft.
  if FileExists(AppExe) then
    Exec(AppExe, '--quit', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
  // Fall back to terminating a 1.0.0 or portable copy; Stash keeps a
  // crash-recovery draft and autosaves while typing.
  Exec(ExpandConstant('{sys}\taskkill.exe'), '/IM {#AppExeName} /F', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
  Sleep(150);
end;

function InitializeUninstall(): Boolean;
var
  Answer: Integer;
begin
  if UninstallSilent then
    RemoveUserData := False
  else
  begin
    Answer := MsgBox(
      'Do you also want to delete your Stash notes, settings and logs?' + #13#10 + #13#10 +
      'Your notes are stored in:' + #13#10 + ExpandConstant('{userappdata}\Stash') + #13#10 + #13#10 +
      'Choose No to keep your data for a future installation. Choose Yes to permanently delete it.',
      mbConfirmation, MB_YESNO or MB_DEFBUTTON2);
    RemoveUserData := Answer = IDYES;
  end;
  Result := True;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  ResultCode: Integer;
  AppExe: String;
begin
  if CurUninstallStep = usUninstall then
  begin
    // Ask Stash to flush and exit, then remove any stubborn copy.
    AppExe := ExpandConstant('{app}\{#AppExeName}');
    if FileExists(AppExe) then
      Exec(AppExe, '--quit', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
    Exec(ExpandConstant('{sys}\taskkill.exe'), '/IM {#AppExeName} /F', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
    RegDeleteValue(HKEY_CURRENT_USER, 'Software\Microsoft\Windows\CurrentVersion\Run', 'Stash');
  end
  else if CurUninstallStep = usPostUninstall then
  begin
    if RemoveUserData then
    begin
      DelTree(ExpandConstant('{userappdata}\Stash'), True, True, True);
      DelTree(ExpandConstant('{localappdata}\Stash'), True, True, True);
    end;
  end;
end;
