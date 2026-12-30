; TJCleaner — Inno Setup installer script
; Build (preferred, passes absolute paths — used by .github/workflows/release.yml):
;   ISCC.exe /DAppVersion=0.1.0 /DSrcDir=C:\path\to\repo\target\x86_64-pc-windows-msvc\release ^
;            /O<repo>\dist /FTJCleaner-v0.1.0-windows-x64-setup packaging\windows\TJCleaner.iss
; Defaults below assume a plain `cargo build --release` from the repo root
; (binaries in target\release) if /DSrcDir is not given.

#ifndef AppVersion
  #define AppVersion "0.1.0"
#endif
#ifndef SrcDir
  #define SrcDir "..\..\\target\\release"
#endif

#define MyAppName "TJCleaner"
#define MyAppPublisher "TJCleaner contributors"
#define MyAppExeName "tjcleaner-gui.exe"
#define MyAppDesc "TJCleaner — all-in-one PC maintenance suite (1-Click cleaner, registry/startup managers, privacy eraser, disk tools)"

[Setup]
; NOTE: AppId is a fixed GUID identifying this application (do not change).
AppId={{CFF4F93E-DE83-4307-B861-D8A3C7A1E74D}
AppName={#MyAppName}
AppVersion={#AppVersion}
AppPublisher={#MyAppPublisher}
AppPublisherURL=https://github.com/TanveerForge/TJCleaner
AppSupportURL=https://github.com/TanveerForge/TJCleaner/issues
AppUpdatesURL=https://github.com/TanveerForge/TJCleaner/releases
DefaultDirName={autopf}\TJCleaner
DefaultGroupName=TJCleaner
DisableProgramGroupPage=yes
LicenseFile=..\..\LICENSE
InfoBeforeFile=..\..\packaging\PORTABLE.txt
OutputDir=..\..\dist
OutputBaseFilename=TJCleaner-setup
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
; Per-user friendly install (no admin needed); change to admin if desired.
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesInstallIn64BitMode=x64compatible
UninstallDisplayName=TJCleaner
UninstallDisplayIcon={app}\{#MyAppExeName}

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: checkedonce

[Files]
Source: "{#SrcDir}\{#MyAppExeName}"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SrcDir}\tjcleaner.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "launch-gui.bat"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\README.md"; DestDir: "{app}"; Flags: ignoreversion isreadme
Source: "..\..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\TJCleaner"; Filename: "{app}\{#MyAppExeName}"; Comment: "{#MyAppDesc}"
Name: "{group}\TJCleaner CLI (console)"; Filename: "{app}\tjcleaner.exe"; Comment: "TJCleaner command-line tool"
Name: "{group}\Uninstall TJCleaner"; Filename: "{uninstallexe}"
Name: "{autodesktop}\TJCleaner"; Filename: "{app}\{#MyAppExeName}"; Comment: "{#MyAppDesc}"; Tasks: desktopicon

[Run]
Filename: "{app}\{#MyAppExeName}"; Description: "{cm:LaunchProgram,TJCleaner}"; Flags: nowait postinstall skipifsilent
