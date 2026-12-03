; Setup wizard for Quill. Built with Inno Setup 6.3 or newer:
;
;   ISCC /DAppVersion=0.5.0 /DExePath=..\app\target\release\quill.exe installer\quill.iss
;
; installer\build.ps1 does this with the version from app\Cargo.toml.
;
; The wizard asks whether to install for this user only (no administrator
; rights needed) or for everyone. It adds a Start menu entry, optionally a
; desktop icon, optionally opens .quill and .pen files with Quill, and optionally
; puts the folder on PATH so AI clients can run `quill mcp`.
; The AppId must never change: it is how an update finds the old install.
; The app had another name before. An update finds the old install by its
; AppId, installs into the Quill folder and removes only the old install's own
; files (its program and the uninstaller files) from the old folder, and the
; folder itself only if it is then empty. It also removes the old PATH entry,
; the old registry names and the old shortcuts. Those lines are marked as
; transition code.

#define AppName "Quill"
#define AppFolder "Quill"
; The three old names below carry their marker on the line above: the preprocessor takes no comment after a #define.
; The name the shortcuts had before the app was renamed; an update removes them.
; Transition (old name): remove in the cleanup release.
#define OldName "Pencraft"
; The program under its old name too, so a command line found through PATH keeps working.
; Transition (old name): remove in the cleanup release.
#define OldExe "pencraft.exe"
; The ending of the old design files, which Quill still opens.
; Transition (old name): remove in the cleanup release.
#define OldExt "pencraft"
#define AppExe "quill.exe"
#define Publisher "Quill"
#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif
#ifndef ExePath
  #define ExePath "..\app\target\release\quill.exe"
#endif

[Setup]
AppId={{CB9CA395-8DE1-4D17-BAC5-AFF90EBE0DC9}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher={#Publisher}
DefaultDirName={autopf}\{#AppFolder}
; An update installs where the app already is. InitializeWizard changes the
; folder an install of the old name is in to the Quill folder beside it.
UsePreviousAppDir=yes
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir=..\app\target\installer
OutputBaseFilename=quill-{#AppVersion}-setup
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
; The icon of the setup program itself. quill.exe carries the same one
; (app\build.rs), which is what the shortcuts and design files show.
SetupIconFile=quill.ico
ChangesEnvironment=yes
ChangesAssociations=yes
; A running Quill is closed before its file is replaced, and started again.
CloseApplications=yes
UninstallDisplayName={#AppName}
UninstallDisplayIcon={app}\{#AppExe}

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "associate"; Description: "Open .quill, .pen and older design files with {#AppName}"
Name: "addtopath"; Description: "Add to PATH, so AI clients can run quill mcp"
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; Flags: unchecked

[InstallDelete]
; Transition (old name): remove in the cleanup release. The shortcuts an install made under the old name; the ones under [Icons]
; take their place, so only "Quill" is left after an update.
Type: files; Name: "{autoprograms}\{#OldName}.lnk"
Type: files; Name: "{autodesktop}\{#OldName}.lnk"
; Transition (old name): remove in the cleanup release. What the old install put in its folder: the program and the uninstaller files, nothing else.
; It is only known when InitializeWizard found the install in a folder of the old name.
Type: files; Name: "{code:OldFolder}\{#OldExe}"; Check: HasOldFolder
Type: files; Name: "{code:OldFolder}\unins*.exe"; Check: HasOldFolder
Type: files; Name: "{code:OldFolder}\unins*.dat"; Check: HasOldFolder
Type: files; Name: "{code:OldFolder}\unins*.msg"; Check: HasOldFolder
; Transition (old name): remove in the cleanup release. The folder itself goes only when it is empty: whatever else is in it belongs to the user.
Type: dirifempty; Name: "{code:OldFolder}"; Check: HasOldFolder

[Files]
Source: "{#ExePath}"; DestDir: "{app}"; DestName: "{#AppExe}"; Flags: ignoreversion
Source: "{#ExePath}"; DestDir: "{app}"; DestName: "{#OldExe}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\{#AppExe}"; Comment: "Canvas design editor for .quill and .pen files"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExe}"; Tasks: desktopicon

[Registry]
; HKA is the machine's registry for an install for everyone, the user's own otherwise.
Root: HKA; Subkey: "Software\Classes\.pen\OpenWithProgids"; ValueType: string; ValueName: "Quill.Design"; ValueData: ""; Flags: uninsdeletevalue; Tasks: associate
Root: HKA; Subkey: "Software\Classes\.quill\OpenWithProgids"; ValueType: string; ValueName: "Quill.Design"; ValueData: ""; Flags: uninsdeletevalue; Tasks: associate
; .quill is Quill's own ending, so Quill is what opens it: without this the Explorer shows such a file with a
; blank sheet for an icon and asks what to open it with. .pen is only offered ("Open with"), because it
; belongs to other programs too. The ending of the old design files, which Quill still opens, is offered the same way.
; Transition (old name): remove in the cleanup release.
Root: HKA; Subkey: "Software\Classes\.{#OldExt}\OpenWithProgids"; ValueType: string; ValueName: "Quill.Design"; ValueData: ""; Flags: uninsdeletevalue; Tasks: associate
Root: HKA; Subkey: "Software\Classes\.quill"; ValueType: string; ValueName: ""; ValueData: "Quill.Design"; Flags: uninsdeletevalue; Tasks: associate
Root: HKA; Subkey: "Software\Classes\Quill.Design"; ValueType: string; ValueName: ""; ValueData: "Quill design"; Flags: uninsdeletekey; Tasks: associate
Root: HKA; Subkey: "Software\Classes\Quill.Design\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\{#AppExe},0"; Tasks: associate
Root: HKA; Subkey: "Software\Classes\Quill.Design\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\{#AppExe}"" ""%1"""; Tasks: associate
; Transition (old name): remove in the cleanup release. What an install of the old name left behind: its file type values and its registry key.
Root: HKA; Subkey: "Software\Classes\.pen\OpenWithProgids"; ValueType: none; ValueName: "{#OldName}.Design"; Flags: deletevalue
Root: HKA; Subkey: "Software\Classes\.{#OldExt}\OpenWithProgids"; ValueType: none; ValueName: "{#OldName}.Design"; Flags: deletevalue
Root: HKA; Subkey: "Software\Classes\.quill\OpenWithProgids"; ValueType: none; ValueName: "{#OldName}.Design"; Flags: deletevalue
Root: HKA; Subkey: "Software\Classes\{#OldName}.Design"; ValueType: none; Flags: deletekey
Root: HKCU; Subkey: "Software\{#OldName}"; ValueType: none; Flags: deletekey

[Run]
Filename: "{app}\{#AppExe}"; Description: "Start {#AppName}"; Flags: nowait postinstall skipifsilent
; An update Quill started itself (app\src\update\install.rs) runs without
; pages. /WAITPID=<process> has it wait for that Quill to quit first, and
; /RELAUNCH asks for the app to come back, as the user who started the setup
; and not as the administrator an install for everyone runs as.
Filename: "{app}\{#AppExe}"; Flags: nowait runasoriginaluser; Check: RelaunchAsked

[Code]
// Whether the command line has /RELAUNCH.
function RelaunchAsked: Boolean;
var
  I: Integer;
begin
  Result := False;
  for I := 1 to ParamCount do
    if CompareText(ParamStr(I), '/RELAUNCH') = 0 then
      Result := True;
end;

function OpenProcess(Access: DWORD; Inherit: BOOL; Process: DWORD): THandle;
  external 'OpenProcess@kernel32.dll stdcall';
function WaitForSingleObject(Handle: THandle; Milliseconds: DWORD): DWORD;
  external 'WaitForSingleObject@kernel32.dll stdcall';
function CloseHandle(Handle: THandle): BOOL;
  external 'CloseHandle@kernel32.dll stdcall';

// The process number given with /WAITPID=, or 0.
function WaitFor: Integer;
var
  I: Integer;
  P: String;
begin
  Result := 0;
  for I := 1 to ParamCount do
  begin
    P := ParamStr(I);
    if CompareText(Copy(P, 1, 9), '/WAITPID=') = 0 then
      Result := StrToIntDef(Copy(P, 10, Length(P)), 0);
  end;
end;

// The Quill that started an update is quitting while Setup starts. Its
// file cannot be replaced before it is gone, and a silent Setup that finds
// it running gives up, so wait for it: half a minute at most.
function InitializeSetup: Boolean;
var
  Process: Integer;
  Handle: THandle;
begin
  Result := True;
  Process := WaitFor;
  if Process <= 0 then
    exit;
  // SYNCHRONIZE: the right to wait for the process, nothing more.
  Handle := OpenProcess($00100000, False, Process);
  if Handle = 0 then
    exit;
  WaitForSingleObject(Handle, 30000);
  CloseHandle(Handle);
end;

// The folder an install of the old name is in, or ''. // Transition (old name): remove in the cleanup release.
var
  OldDir: String; // Transition (old name): remove in the cleanup release.

function HasOldFolder: Boolean; // Transition (old name): remove in the cleanup release.
begin
  Result := OldDir <> '';
end;

function OldFolder(Param: String): String; // Transition (old name): remove in the cleanup release.
begin
  Result := OldDir;
end;

// An install of the old name is in a folder of that name. The folder the
// wizard installs into becomes the Quill folder beside it, and the old one is
// remembered, to be deleted and taken out of PATH. This runs for a silent
// update too. Any other folder is kept as it is.
procedure InitializeWizard; // Transition (old name): remove in the cleanup release.
var
  Dir: String;
begin
  Dir := RemoveBackslashUnlessRoot(WizardForm.DirEdit.Text);
  if CompareText(ExtractFileName(Dir), '{#OldName}') = 0 then
  begin
    OldDir := Dir;
    WizardForm.DirEdit.Text := AddBackslash(ExtractFileDir(Dir)) + '{#AppFolder}';
  end;
end;

// PATH lives in the machine environment for an install for everyone, and
// in the user's own environment otherwise.

function PathRoot: Integer;
begin
  if IsAdminInstallMode then
    Result := HKEY_LOCAL_MACHINE
  else
    Result := HKEY_CURRENT_USER;
end;

function PathKey: String;
begin
#ifdef TestPathKey
  // Test builds edit a value under this key instead of the real PATH.
  Result := '{#TestPathKey}';
#else
  if IsAdminInstallMode then
    Result := 'SYSTEM\CurrentControlSet\Control\Session Manager\Environment'
  else
    Result := 'Environment';
#endif
end;

// Position of Dir as a whole entry of the semicolon-separated Paths, or 0.
function PathPos(Paths, Dir: String): Integer;
begin
  Result := Pos(';' + Uppercase(Dir) + ';', ';' + Uppercase(Paths) + ';');
end;

procedure AddToPath(Dir: String);
var
  Paths: String;
begin
  if not RegQueryStringValue(PathRoot, PathKey, 'Path', Paths) then
  begin
    // A PATH that exists but cannot be read is left alone: writing now
    // would replace it with this one folder.
    if RegValueExists(PathRoot, PathKey, 'Path') then
      exit;
    Paths := '';
  end;
  if PathPos(Paths, Dir) > 0 then
    exit;
  if (Paths <> '') and (Paths[Length(Paths)] <> ';') then
    Paths := Paths + ';';
  RegWriteExpandStringValue(PathRoot, PathKey, 'Path', Paths + Dir);
end;

procedure RemoveFromPath(Dir: String);
var
  Paths: String;
  P: Integer;
begin
  if not RegQueryStringValue(PathRoot, PathKey, 'Path', Paths) then
    exit;
  P := PathPos(Paths, Dir);
  if P = 0 then
    exit;
  // P counts in the string with a ';' put in front, so it is where the
  // entry starts in Paths itself. Take the entry and one separator out.
  Delete(Paths, P, Length(Dir) + 1);
  if (Paths <> '') and (Paths[Length(Paths)] = ';') then
    Delete(Paths, Length(Paths), 1);
  RegWriteExpandStringValue(PathRoot, PathKey, 'Path', Paths);
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if (CurStep = ssPostInstall) and WizardIsTaskSelected('addtopath') then
  begin
    AddToPath(ExpandConstant('{app}'));
    // The old folder is gone by now (see [InstallDelete]): take it out of PATH.
    if OldDir <> '' then
      RemoveFromPath(OldDir); // Transition (old name): remove in the cleanup release.
  end;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usPostUninstall then
    RemoveFromPath(ExpandConstant('{app}'));
end;
