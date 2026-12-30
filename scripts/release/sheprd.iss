; Per-user Windows installer for Sheprd, compiled by
; `windows-installer.py build`, which passes the defines below. It installs the
; release zip's tree unchanged: sheprd.exe, a console program because it is
; also the command line terminals and agents run, sheprd-launcher.exe,
; which starts it without a console window, sheprd-acp.exe, which the app starts
; chats with, sheprd-remote-control.exe, the remote control daemon the app runs as
; a scheduled task, sheprd-automate.exe, the automation daemon, sheprd-notify.exe,
; which posts notifications while the app is closed, sheprd-nearby.exe, the
; Bluetooth helper for nearby pairing and presence, and the licenses.
; Closing applications before replacing files also ends running chats, whose
; agents' sessions can be resumed, and Remote control, which Setup starts
; again. It never installs, starts, or stops the Herdr daemon: a running
; herdr-core.exe is moved aside and keeps running, and uninstalling keeps
; settings and Herdr sessions.
; The directory and shortcut match site/install.ps1, so either replaces the other.

#ifndef Version
  #error Pass /DVersion=YYYYMMDD.COUNTER
#endif
#ifndef Target
  #error Pass /DTarget=TARGET_TRIPLE
#endif
#ifndef Architecture
  #error Pass /DArchitecture=x64compatible or arm64
#endif
#ifndef SourceDir
  #error Pass /DSourceDir=the extracted zip root
#endif
#ifndef OutputDir
  #error Pass /DOutputDir=DIRECTORY
#endif
; Optional: the release workflow passes /DSignTool=NAME with a matching
; /SNAME=COMMAND, and ISCC then Authenticode-signs the uninstaller and Setup.exe.
; Local and pull request builds pass neither and stay unsigned.

#define AppName "Sheprd"
#define StartupName "Herdr UI"
#define AppExe "sheprd.exe"
#define Launcher "sheprd-launcher.exe"
; The automation daemon the app finds beside its executable.
#define Automate "sheprd-automate.exe"
#define Notify "sheprd-notify.exe"
; The logon task sheprd-notify installs itself as (its service.rs TASK).
#define NotifyTask "Sheprd Notifications"
#define RemoteControl "sheprd-remote-control.exe"
; The logon task the app installs Remote control as (its service.rs TASK).
#define RemoteControlTask "Herdr UI Remote Control"
#define Core "herdr-core.exe"
; The app's AppUserModelID (sheprd_updater::APP_ID), which each window carries with
; relaunch properties naming the launcher (src/taskbar.rs). Shortcuts carry it
; too, so a pinned shortcut and the window share one taskbar button.
#define AppUserModelID "so.pen.herdr-gpui"
#define Icons "..\..\assets\icons"

[Setup]
; Never change: Windows finds an existing installation by it.
AppId={{7FA70894-4FC0-4923-BDCB-B05F7475610A}
AppName={#AppName}
AppVersion={#Version}
AppVerName={#AppName} {#Version}
; winget matches the deployed publisher as well as the permanent AppId.
AppPublisher=Herdr UI
AppPublisherURL=https://sheprd.org
AppSupportURL=https://github.com/sheprd-labs/sheprd/issues
; The deployed bridge only updates this directory.
DefaultDirName={localappdata}\Programs\Herdr UI
DisableDirPage=yes
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed={#Architecture}
ArchitecturesInstallIn64BitMode={#Architecture}
; Broadcasts the PATH change so new terminals see it without signing out.
ChangesEnvironment=yes
; A running app is closed before its files are replaced; Herdr sessions live
; in the daemon and keep running. Restart Manager cannot close herdr-core.exe,
; which has no window and must not end, and with /SUPPRESSMSGBOXES its failure
; aborted every update (#1308), so Setup moves the running one aside instead
; (MoveCoreAside).
CloseApplications=yes
CloseApplicationsFilterExcludes={#Core}
RestartApplications=no
OutputDir={#OutputDir}
OutputBaseFilename=Sheprd-{#Version}-{#Target}-setup
Compression=lzma2/max
SolidCompression=yes
; Parallelize LZMA2 across runner cores in a 64-bit helper process so packaging
; does not serialize inside 32-bit ISCC.exe.
LZMAUseSeparateProcess=yes
CompressionThreads=auto
LZMANumBlockThreads=4
WizardStyle=modern
; Sheprd's icon in place of Inno's stock box: the setup file's own icon, the
; corner image on every page, and, centered rather than stretched, the welcome
; and finish pages' panel. Each list runs from 100% to 250% DPI.
SetupIconFile={#Icons}\Sheprd.ico
WizardSmallImageFile={#Icons}\windows\wizard-small-55.png,{#Icons}\windows\wizard-small-69.png,{#Icons}\windows\wizard-small-83.png,{#Icons}\windows\wizard-small-110.png,{#Icons}\windows\wizard-small-138.png
WizardImageFile={#Icons}\windows\wizard-128.png,{#Icons}\windows\wizard-160.png,{#Icons}\windows\wizard-192.png,{#Icons}\windows\wizard-256.png
WizardImageStretch=no
UninstallDisplayName={#AppName}
UninstallDisplayIcon={app}\{#AppExe}
SetupLogging=yes
#ifdef SignTool
SignTool={#SignTool}
SignedUninstaller=yes
#endif
; Asks only when no language below matches Windows' display language.
ShowLanguageDialog=auto

; Each language takes Inno Setup's own translation of the wizard, then this
; installer's text from installer\<tag>.isl, named for the app's language tag
; (docs/i18n.md). Text the installer writes into the registry is in the
; language Setup ran in.
[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl,installer\en-US.isl"
Name: "korean"; MessagesFile: "compiler:Languages\Korean.isl,installer\ko.isl"
Name: "russian"; MessagesFile: "compiler:Languages\Russian.isl,installer\ru.isl"

[Tasks]
Name: "addtopath"; Description: "{cm:AddToPath}"
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#SourceDir}\{#AppExe}"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\{#Launcher}"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\sheprd-acp.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\sheprd-remote-control.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\{#Automate}"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\sheprd-notify.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\sheprd-nearby.exe"; DestDir: "{app}"; Flags: ignoreversion
; Real compatibility copies keep saved shortcuts and service commands usable.
Source: "{#SourceDir}\herdr-gpui.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\herdr-gpui-launcher.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\herdr-acp.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\herdr-remote-control.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\herdr-automate.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\herdr-nearby.exe"; DestDir: "{app}"; Flags: ignoreversion
; herdr-core keeps running Herdr 2 terminals after the app closes, and Setup
; never stops it: a running one is moved aside first (MoveCoreAside).
Source: "{#SourceDir}\herdr-core.exe"; DestDir: "{app}"; Flags: ignoreversion uninsrestartdelete
Source: "{#SourceDir}\licenses\*"; DestDir: "{app}\licenses"; Flags: ignoreversion

; Uninstall removes only directories Setup created. Over an install.ps1 copy
; these already existed, and would otherwise be left behind empty.
[UninstallDelete]
; Cores an update moved aside; one still running stays until a later update.
Type: files; Name: "{app}\herdr-core-*.old"
Type: dirifempty; Name: "{app}\licenses"
Type: dirifempty; Name: "{app}"
; A pre-Setup install may have supplied the desktop shortcut we renamed.
Type: files; Name: "{userdesktop}\{#AppName}.lnk"

; herdr-gpui:// links, for this user only: jump list entries, notification
; clicks, and links from other apps start the launcher with the link as its
; only argument; it passes the link to sheprd.exe, which hands it to the
; running app. Removed on uninstall. The app also registers its
; AppUserModelID for notifications on first use; that key goes too.
[Registry]
Root: HKCU; Subkey: "Software\Classes\sheprd"; ValueType: string; ValueName: ""; ValueData: "URL:{cm:LinkName,{#AppName}}"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\sheprd"; ValueType: string; ValueName: "URL Protocol"; ValueData: ""
Root: HKCU; Subkey: "Software\Classes\sheprd\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: """{app}\{#AppExe}"",0"
Root: HKCU; Subkey: "Software\Classes\sheprd\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\{#Launcher}"" ""%1"""
Root: HKCU; Subkey: "Software\Classes\herdr-gpui"; ValueType: string; ValueName: ""; ValueData: "URL:{cm:LinkName,{#AppName}}"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\herdr-gpui"; ValueType: string; ValueName: "URL Protocol"; ValueData: ""
Root: HKCU; Subkey: "Software\Classes\herdr-gpui\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: """{app}\{#AppExe}"",0"
Root: HKCU; Subkey: "Software\Classes\herdr-gpui\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\{#Launcher}"" ""%1"""
Root: HKCU; Subkey: "Software\Classes\AppUserModelId\{#AppUserModelID}"; Flags: uninsdeletekey dontcreatekey
; Settings > General > Launch at login writes a Run value naming the launcher,
; and Task Manager's Startup apps may mark it off. Setup creates neither; both
; go on uninstall, so Windows is not left starting a missing program.
; Never rename these on upgrade: StartupApproved holds the user's disabled state.
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueName: "{#StartupName}"; Flags: uninsdeletevalue dontcreatekey
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run"; ValueName: "{#StartupName}"; Flags: uninsdeletevalue dontcreatekey

; "Open in Sheprd" on a folder, and on the background inside one, for this
; user only. The launcher runs `sheprd open`, which opens the folder as
; Open Project does and starts the app first when it is not running; running
; sheprd.exe directly would flash a console window on every click.
; Windows 11 lists these under "Show more options": its compact menu only shows
; commands of packaged apps. Removed on uninstall.
Root: HKCU; Subkey: "Software\Classes\Directory\shell\HerdrUI"; ValueType: string; ValueName: ""; ValueData: "{cm:OpenIn,{#AppName}}"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\Directory\shell\HerdrUI"; ValueType: string; ValueName: "Icon"; ValueData: """{app}\{#AppExe}"",0"
Root: HKCU; Subkey: "Software\Classes\Directory\shell\HerdrUI\command"; ValueType: string; ValueName: ""; ValueData: """{app}\{#Launcher}"" open ""%V"""
Root: HKCU; Subkey: "Software\Classes\Directory\Background\shell\HerdrUI"; ValueType: string; ValueName: ""; ValueData: "{cm:OpenIn,{#AppName}}"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\Directory\Background\shell\HerdrUI"; ValueType: string; ValueName: "Icon"; ValueData: """{app}\{#AppExe}"",0"
Root: HKCU; Subkey: "Software\Classes\Directory\Background\shell\HerdrUI\command"; ValueType: string; ValueName: ""; ValueData: """{app}\{#Launcher}"" open ""%V"""

; Shortcuts open the launcher, so the app starts without a console window.
[Icons]
Name: "{userprograms}\{#AppName}"; Filename: "{app}\{#Launcher}"; WorkingDir: "{app}"; IconFilename: "{app}\{#AppExe}"; AppUserModelID: "{#AppUserModelID}"
Name: "{userdesktop}\{#AppName}"; Filename: "{app}\{#Launcher}"; WorkingDir: "{app}"; IconFilename: "{app}\{#AppExe}"; AppUserModelID: "{#AppUserModelID}"; Tasks: desktopicon

[Run]
Filename: "{app}\{#Launcher}"; Description: "{cm:LaunchProgram,{#AppName}}"; Flags: nowait postinstall skipifsilent
; The app's in-app update runs Setup silently with /RELAUNCH=1 and quits; this
; starts the updated app, through the launcher, once its files are in place.
Filename: "{app}\{#Launcher}"; WorkingDir: "{app}"; Flags: nowait; Check: RelaunchRequested
; The automation daemon Setup stopped to replace it, now the new copy.
Filename: "{app}\{#Automate}"; Parameters: "start"; WorkingDir: "{app}"; Flags: runhidden nowait; Check: AutomateStopped
; The notification service Setup ended to replace it, now the new copy.
Filename: "{sys}\schtasks.exe"; Parameters: "/Run /TN ""{#NotifyTask}"""; Flags: runhidden nowait; Check: NotifyEnded
; Remote control, likewise.
Filename: "{sys}\schtasks.exe"; Parameters: "/Run /TN ""{#RemoteControlTask}"""; Flags: runhidden nowait; Check: RemoteControlEnded

[Code]
const
  EnvironmentKey = 'Environment';

var
  StoppedAutomate: Boolean;
  EndedNotify: Boolean;
  EndedRemoteControl: Boolean;
  { Where MoveCoreAside put the running core, or ''. }
  MovedCore: String;
  Installed: Boolean;

{ Set by the app's own updater, which has quit for the install. }
function RelaunchRequested(): Boolean;
begin
  Result := ExpandConstant('{param:RELAUNCH|0}') = '1';
end;

function UserPath(): String;
begin
  if not RegQueryStringValue(HKCU, EnvironmentKey, 'Path', Result) then
    Result := '';
end;

{ Path without Entry. Entries compare without case or a trailing backslash. }
function WithoutEntry(Path, Entry: String): String;
var
  Rest, Part: String;
  Separator: Integer;
begin
  Result := '';
  Rest := Path;
  while Rest <> '' do
  begin
    Separator := Pos(';', Rest);
    if Separator = 0 then
    begin
      Part := Rest;
      Rest := '';
    end
    else
    begin
      Part := Copy(Rest, 1, Separator - 1);
      Delete(Rest, 1, Separator);
    end;
    if (Part <> '') and (CompareText(RemoveBackslashUnlessRoot(Part), RemoveBackslashUnlessRoot(Entry)) <> 0) then
    begin
      if Result <> '' then
        Result := Result + ';';
      Result := Result + Part;
    end;
  end;
end;

{ The user PATH without this installation's entries. Pre-release builds of this
  installer put the bin subdirectory there instead, so that goes too. }
function PathWithoutApp(): String;
begin
  Result := WithoutEntry(WithoutEntry(UserPath(), ExpandConstant('{app}')), ExpandConstant('{app}\bin'));
end;

procedure SetUserPath(Path: String);
begin
  if Path <> UserPath() then
    RegWriteExpandStringValue(HKCU, EnvironmentKey, 'Path', Path);
end;

{ Only rename shortcuts owned by this installation. A legacy desktop shortcut
  survives even when a fresh Setup run did not select the desktop task. }
procedure RenameLegacyShortcut(Folder: String);
var
  OldPath, NewPath, Target, Name: String;
  Shell, Link: Variant;
begin
  OldPath := Folder + '\Herdr UI.lnk';
  NewPath := Folder + '\{#AppName}.lnk';
  if not FileExists(OldPath) then
    exit;
  try
    Shell := CreateOleObject('WScript.Shell');
    Link := Shell.CreateShortcut(OldPath);
    Target := Link.TargetPath;
    Name := ExtractFileName(Target);
    if (CompareText(RemoveBackslashUnlessRoot(ExtractFilePath(Target)), ExpandConstant('{app}')) <> 0) or
       ((CompareText(Name, 'herdr-gpui.exe') <> 0) and
        (CompareText(Name, 'herdr-gpui-launcher.exe') <> 0) and
        (CompareText(Name, '{#AppExe}') <> 0) and (CompareText(Name, '{#Launcher}') <> 0)) then
      exit;
    if FileExists(NewPath) or FileCopy(OldPath, NewPath, True) then
      DeleteFile(OldPath);
  except
    Log('Could not rename the legacy shortcut: ' + GetExceptionMessage);
  end;
end;

procedure CurStepChanged(CurStep: TSetupStep);
var
  Path: String;
begin
  if CurStep <> ssPostInstall then
    exit;
  Installed := True;
  Path := PathWithoutApp();
  if WizardIsTaskSelected('addtopath') then
  begin
    if Path <> '' then
      Path := Path + ';';
    Path := Path + ExpandConstant('{app}');
  end;
  SetUserPath(Path);
  RenameLegacyShortcut(ExpandConstant('{userprograms}'));
  RenameLegacyShortcut(ExpandConstant('{userdesktop}'));
end;

{ Whether sheprd-automate.exe runs from Path. WQL strings escape backslashes
  and quotes, and compare without case. }
function AutomateRunsFrom(Path: String): Boolean;
var
  Locator, Service, Found: Variant;
begin
  StringChangeEx(Path, '\', '\\', True);
  StringChangeEx(Path, '''', '\''', True);
  try
    Locator := CreateOleObject('WbemScripting.SWbemLocator');
    Service := Locator.ConnectServer('.', 'root\CIMV2');
    Found := Service.ExecQuery('SELECT ProcessId FROM Win32_Process WHERE ExecutablePath = ''' + Path + '''');
    Result := Found.Count > 0;
  except
    Log('Could not list running automation daemons: ' + GetExceptionMessage);
    Result := False;
  end;
end;

{ The automation daemon the app starts keeps running after it quits, and
  Windows will not replace or delete its executable while it runs. Restart
  Manager would end it mid-run, or fail to, so ask the installed copy to stop
  once its runs finish and wait for it to exit. A daemon started from anywhere
  else is left alone. Returns an error message, or '' once it is not running. }
function StopAutomateAt(Exe: String): String;
var
  Code, Waited: Integer;
begin
  Result := '';
  if not FileExists(Exe) or not AutomateRunsFrom(Exe) then
    exit;
  if not Exec(Exe, 'shutdown', ExpandConstant('{app}'), SW_HIDE, ewWaitUntilTerminated, Code) or (Code <> 0) then
  begin
    Result := FmtMessage(CustomMessage('AutomateDidNotStop'), [Exe]);
    exit;
  end;
  Waited := 0;
  while AutomateRunsFrom(Exe) do
  begin
    if Waited >= 30000 then
    begin
      Result := FmtMessage(CustomMessage('AutomateStillRunning'), [Exe]);
      exit;
    end;
    Sleep(200);
    Waited := Waited + 200;
  end;
  StoppedAutomate := True;
end;

function StopAutomate(): String;
begin
  Result := StopAutomateAt(ExpandConstant('{app}\herdr-automate.exe'));
  if Result = '' then
    Result := StopAutomateAt(ExpandConstant('{app}\{#Automate}'));
end;

{ sheprd-notify posts notifications while the app is closed, from a logon
  task the app sets up. Windows will not replace its executable while it
  runs, so Setup ends the task first and starts it again once the new copy
  is in place; uninstalling removes the task, which would otherwise start a
  deleted program at every sign-in. Nothing to do where the app never set it
  up. }
function NotifyTaskExists(): Boolean;
var
  Code: Integer;
begin
  Result := Exec(ExpandConstant('{sys}\schtasks.exe'), '/Query /TN "{#NotifyTask}"', '',
    SW_HIDE, ewWaitUntilTerminated, Code) and (Code = 0);
end;

{ Ends every process running the executable at Path, found by its exact
  path, never by name: a copy from another installation is left alone.
  sheprd-notify keeps nothing worth a clean shutdown. Ending its task stops
  it where the task started it; this also covers a copy the task does not
  own, as in a session that cannot end it. }
procedure EndProcessesAt(Path: String);
var
  Locator, Service, Found, Process: Variant;
  Query: String;
  I, Waited: Integer;
begin
  Query := Path;
  StringChangeEx(Query, '\', '\\', True);
  StringChangeEx(Query, '''', '\''', True);
  try
    Locator := CreateOleObject('WbemScripting.SWbemLocator');
    Service := Locator.ConnectServer('.', 'root\CIMV2');
    Found := Service.ExecQuery('SELECT * FROM Win32_Process WHERE ExecutablePath = ''' + Query + '''');
    for I := 0 to Found.Count - 1 do
    begin
      Process := Found.ItemIndex(I);
      Process.Terminate(0);
    end;
  except
    Log('Could not end ' + Path + ': ' + GetExceptionMessage);
  end;
  Waited := 0;
  while AutomateRunsFrom(Path) and (Waited < 10000) do
  begin
    Sleep(200);
    Waited := Waited + 200;
  end;
end;

procedure EndNotify();
var
  Code: Integer;
begin
  if NotifyTaskExists() and Exec(ExpandConstant('{sys}\schtasks.exe'), '/End /TN "{#NotifyTask}"', '',
    SW_HIDE, ewWaitUntilTerminated, Code) and (Code = 0) then
    EndedNotify := True;
  EndProcessesAt(ExpandConstant('{app}\{#Notify}'));
end;

procedure RemoveNotify();
var
  Code: Integer;
  Exe: String;
begin
  Exe := ExpandConstant('{app}\{#Notify}');
  if FileExists(Exe) then
    Exec(Exe, 'uninstall-service', ExpandConstant('{app}'), SW_HIDE, ewWaitUntilTerminated, Code)
  else if NotifyTaskExists() then
    Exec(ExpandConstant('{sys}\schtasks.exe'), '/Delete /TN "{#NotifyTask}" /F', '',
      SW_HIDE, ewWaitUntilTerminated, Code);
  EndProcessesAt(Exe);
end;

function NotifyEnded(): Boolean;
begin
  Result := EndedNotify;
end;

{ Remote control runs from a logon task with no window, so Restart Manager
  cannot close it and a silent update aborted. Ended like sheprd-notify, and
  started again once the new copy is in place. }
procedure EndRemoteControl();
var
  Code: Integer;
begin
  if Exec(ExpandConstant('{sys}\schtasks.exe'), '/Query /TN "{#RemoteControlTask}"', '',
      SW_HIDE, ewWaitUntilTerminated, Code) and (Code = 0) and
    Exec(ExpandConstant('{sys}\schtasks.exe'), '/End /TN "{#RemoteControlTask}"', '',
      SW_HIDE, ewWaitUntilTerminated, Code) and (Code = 0) then
    EndedRemoteControl := True;
  EndProcessesAt(ExpandConstant('{app}\{#RemoteControl}'));
  EndProcessesAt(ExpandConstant('{app}\herdr-remote-control.exe'));
end;

function RemoteControlEnded(): Boolean;
begin
  Result := EndedRemoteControl;
end;

{ Windows will not overwrite a running executable, but it does rename one.
  The core running from the app directory holds the user's terminals, so
  rather than end it, Setup renames it to a unique herdr-core-*.old beside
  it, where it keeps running, and the new copy goes in its place. Cores
  moved aside by earlier updates are deleted once they have exited. Returns
  an error message, or an empty string. }
function MoveCoreAside(): String;
var
  CorePath, Aside: String;
  Found: TFindRec;
begin
  Result := '';
  if FindFirst(ExpandConstant('{app}\herdr-core-*.old'), Found) then
  try
    repeat
      DeleteFile(ExpandConstant('{app}\') + Found.Name);
    until not FindNext(Found);
  finally
    FindClose(Found);
  end;
  CorePath := ExpandConstant('{app}\{#Core}');
  if not FileExists(CorePath) or not AutomateRunsFrom(CorePath) then
    exit;
  Aside := ExpandConstant('{app}\herdr-core-') + GetDateTimeString('yyyymmddhhnnsszzz', #0, #0) + '.old';
  if RenameFile(CorePath, Aside) then
  begin
    Log('Moved the running ' + CorePath + ' to ' + Aside);
    MovedCore := Aside;
  end
  else
    Result := FmtMessage(CustomMessage('CoreNotMoved'), [CorePath]);
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  EndNotify();
  EndRemoteControl();
  Result := StopAutomate();
  if Result = '' then
    Result := MoveCoreAside();
end;

{ A failed or cancelled install rolls back its own files, but not the core
  moved aside or the helpers PrepareToInstall stopped, which [Run] only
  starts after a successful install, so put the core back and start the
  helpers again on the old copies. The in-app updater quit for this install:
  start the app again either way rather than leave it closed. }
procedure DeinitializeSetup();
var
  CorePath: String;
  Code: Integer;
begin
  if Installed then
    exit;
  try
    CorePath := ExpandConstant('{app}\{#Core}');
    if (MovedCore <> '') and not FileExists(CorePath) and RenameFile(MovedCore, CorePath) then
      Log('Restored ' + CorePath);
    if EndedRemoteControl then
      Exec(ExpandConstant('{sys}\schtasks.exe'), '/Run /TN "{#RemoteControlTask}"', '', SW_HIDE, ewNoWait, Code);
    if EndedNotify then
      Exec(ExpandConstant('{sys}\schtasks.exe'), '/Run /TN "{#NotifyTask}"', '', SW_HIDE, ewNoWait, Code);
    if StoppedAutomate and FileExists(ExpandConstant('{app}\{#Automate}')) then
      Exec(ExpandConstant('{app}\{#Automate}'), 'start', ExpandConstant('{app}'), SW_HIDE, ewNoWait, Code);
    if RelaunchRequested() and FileExists(ExpandConstant('{app}\{#Launcher}')) then
      Exec(ExpandConstant('{app}\{#Launcher}'), '', ExpandConstant('{app}'), SW_SHOWNORMAL, ewNoWait, Code);
  except
    Log('Could not recover from the failed install: ' + GetExceptionMessage);
  end;
end;

function AutomateStopped(): Boolean;
begin
  Result := StoppedAutomate;
end;

function InitializeUninstall(): Boolean;
var
  Problem: String;
begin
  Problem := StopAutomate();
  Result := Problem = '';
  if not Result then
    SuppressibleMsgBox(Problem, mbError, MB_OK, IDOK)
  else
    RemoveNotify();
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usPostUninstall then
    SetUserPath(PathWithoutApp());
end;
