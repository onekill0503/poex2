; Build: iscc /DAppVersion=0.1.0 packaging\poex2.iss   (after packaging\package.ps1)
#ifndef AppVersion
  #define AppVersion "0.1.0"
#endif
#define Exe "..\dist\poex2-" + AppVersion + "-windows-x64.exe"

[Setup]
AppId={{6C1F4B6E-3B1D-4F0E-9B52-7A0E2D5C9E41}
AppName=PoEx2
AppVersion={#AppVersion}
AppPublisher=PoEx2 contributors
DefaultDirName={localappdata}\Programs\PoEx2
DefaultGroupName=PoEx2
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
SetupIconFile=..\assets\logo\poex2.ico
UninstallDisplayIcon={app}\poex2.exe
LicenseFile=..\NOTICE
OutputDir=..\dist
OutputBaseFilename=poex2-{#AppVersion}-setup
Compression=lzma2
SolidCompression=yes
WizardStyle=modern

[Tasks]
Name: "desktopicon"; Description: "Create a &desktop shortcut"; Flags: unchecked

[Files]
Source: "{#Exe}"; DestDir: "{app}"; DestName: "poex2.exe"; Flags: ignoreversion
Source: "..\LICENSE-MIT"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE-APACHE"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\NOTICE"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\PoEx2"; Filename: "{app}\poex2.exe"
Name: "{group}\Uninstall PoEx2"; Filename: "{uninstallexe}"
Name: "{userdesktop}\PoEx2"; Filename: "{app}\poex2.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\poex2.exe"; Description: "Launch PoEx2"; Flags: nowait postinstall skipifsilent

; %APPDATA%\poex2 (config, presets) is intentionally not listed in [UninstallDelete].
