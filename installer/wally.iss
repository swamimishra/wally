#ifndef AppVersion
  #define AppVersion "0.3.0"
#endif

[Setup]
AppId={{8E9B7D12-5C3A-4E81-A9D2-7F1E2A4B6C90}
CloseApplications=force
AppName=Wally
AppVersion={#AppVersion}
AppVerName=Wally {#AppVersion}
AppPublisher=Swami Mishra
AppPublisherURL=https://github.com/swamimishra/wally
AppSupportURL=https://github.com/swamimishra/wally/issues
AppUpdatesURL=https://github.com/swamimishra/wally/releases
DefaultDirName={localappdata}\Programs\Wally
DefaultGroupName=Wally
PrivilegesRequired=lowest
DisableProgramGroupPage=yes
LicenseFile=..\LICENSE
SetupIconFile=..\assets\wally.ico
UninstallDisplayIcon={app}\wally.exe
OutputDir=..\dist
OutputBaseFilename=Wally-Setup-{#AppVersion}-x86_64
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "Create a &desktop shortcut"; GroupDescription: "Shortcuts:"
Name: "autoupdate"; Description: "Enable automatic daily wallpaper updates (logon + 9:00 AM, 0 MB idle)"; GroupDescription: "Background Updates:"
Name: "traymode"; Description: "Keep Wally in the system tray when closing the window (opt-in)"; GroupDescription: "Background Updates:"; Flags: unchecked

[Files]
Source: "..\target\release\wally.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\README.md"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\Wally"; Filename: "{app}\wally.exe"
Name: "{group}\Uninstall Wally"; Filename: "{uninstallexe}"
Name: "{autodesktop}\Wally"; Filename: "{app}\wally.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\wally.exe"; Parameters: "--install-task"; Tasks: autoupdate; Flags: runhidden waituntilterminated
Filename: "{app}\wally.exe"; Parameters: "--enable-tray=true"; Tasks: traymode; Flags: runhidden waituntilterminated
Filename: "{app}\wally.exe"; Description: "Launch Wally now"; Flags: nowait postinstall skipifsilent

[UninstallRun]
Filename: "{app}\wally.exe"; Parameters: "--uninstall-task"; Flags: runhidden waituntilterminated; RunOnceId: "WallyUninstallTask"

[Code]
procedure StopRunningWally();
var
  ResultCode: Integer;
begin
  Exec(ExpandConstant('{sys}\taskkill.exe'), '/F /IM wally.exe /T', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
  Sleep(250);
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  OldUninstall: String;
  ResultCode: Integer;
begin
  StopRunningWally();
  if RegQueryStringValue(HKCU, 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{8E9B7D12-5C3A-4E81-A9D2-7F1E2A4B6C90}_is1', 'UninstallString', OldUninstall) then
  begin
    OldUninstall := RemoveQuotes(OldUninstall);
    if FileExists(OldUninstall) then
    begin
      Exec(OldUninstall, '/VERYSILENT /NORESTART /SUPPRESSMSGBOXES', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
      Sleep(250);
    end;
  end;
  Result := '';
end;

function InitializeUninstall(): Boolean;
begin
  StopRunningWally();
  Result := True;
end;
