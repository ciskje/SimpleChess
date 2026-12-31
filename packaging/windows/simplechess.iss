; SimpleChess Windows installer (Inno Setup 6/7, per-user variant).
; Based on the windows-setup skill per-user template (inno-per-user.iss):
; no admin elevation (PrivilegesRequired=lowest, installs into
; %LOCALAPPDATA%\SimpleChess), matching the app's own data location
; (%APPDATA%\SimpleChess for settings/logs/state). No [Code] section:
; SimpleChess is a native Rust binary (no .NET/desktop runtime check),
; and its payload is the single release exe (no recursesubdirs).
;
; PayloadExe defaults to the SSD-scratch cargo target of this machine
; (AGENTS.md: CARGO_TARGET_DIR on local SSD, never on the NAS) for
; convenience, but the path is overridable from the ISCC command line:
;   iscc /DPayloadExe="C:\path\release\simplechess.exe" simplechess.iss
;
; Build (from this directory):  iscc simplechess.iss
; Output: ..\..\dist\SimpleChess-0.17.0.416-windows-x86_64-setup.exe

#define AppVersion "0.17.0"
#ifndef PayloadExe
#define PayloadExe "C:\Temp\opencode\simplechess-target\release\simplechess.exe"
#endif

[Setup]
AppId={{08d0bc1e-caa3-4296-beb9-0531fe5dc6e1}
AppName=SimpleChess
AppVersion={#AppVersion}
AppPublisher=SimpleChess
DefaultDirName={localappdata}\SimpleChess
DefaultGroupName=SimpleChess
PrivilegesRequired=lowest
OutputDir=..\..\dist
OutputBaseFilename=SimpleChess-0.17.0.416-windows-x86_64-setup
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
VersionInfoVersion=0.17.0.0
VersionInfoProductName=SimpleChess
VersionInfoDescription=SimpleChess setup
SetupIconFile=simplechess.ico
UninstallDisplayIcon={app}\simplechess.ico

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "Create a &desktop shortcut"; GroupDescription: "Additional shortcuts:"; Flags: unchecked

[Files]
Source: "{#PayloadExe}"; DestDir: "{app}"; DestName: "simplechess.exe"; Flags: ignoreversion
Source: "simplechess.ico"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\SimpleChess"; Filename: "{app}\simplechess.exe"; IconFilename: "{app}\simplechess.ico"
Name: "{autodesktop}\SimpleChess"; Filename: "{app}\simplechess.exe"; IconFilename: "{app}\simplechess.ico"; Tasks: desktopicon

[Run]
Filename: "{app}\simplechess.exe"; Description: "Launch SimpleChess"; Flags: nowait postinstall skipifsilent
