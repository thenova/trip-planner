; Builds the Trip Planner installer. Run installer\build.ps1.
#ifndef AppVersion
  #define AppVersion "0.1.0"
#endif

[Setup]
; Identifies the app to Windows, so a newer installer upgrades the old one.
AppId={{6F1B7C2A-93D4-4E5B-A8C1-2D7E5F4B9A10}
AppName=Trip Planner
AppVersion={#AppVersion}
; Per user: no administrator rights needed.
PrivilegesRequired=lowest
DefaultDirName={autopf}\Trip Planner
DisableProgramGroupPage=yes
SetupIconFile=..\assets\icon.ico
UninstallDisplayIcon={app}\trip-planner.exe
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir=..\dist
OutputBaseFilename=TripPlanner-Setup-{#AppVersion}
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
CloseApplications=yes

[Tasks]
Name: "desktopicon"; Description: "Create a desktop shortcut"; Flags: unchecked

[Files]
Source: "..\target\release\trip-planner.exe"; DestDir: "{app}"; Flags: ignoreversion

; Your plan lives in %APPDATA% and is deliberately left alone on uninstall.

[Icons]
Name: "{autoprograms}\Trip Planner"; Filename: "{app}\trip-planner.exe"
Name: "{autodesktop}\Trip Planner"; Filename: "{app}\trip-planner.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\trip-planner.exe"; Description: "Start Trip Planner"; Flags: nowait postinstall skipifsilent
