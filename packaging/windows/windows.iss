[Setup]
AppId=app.kehpt.desktop
AppName=Kehpt
AppVersion=0.5.0-rc.11
DefaultDirName={localappdata}\Programs\Kehpt
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir=..\..\build\installers
OutputBaseFilename=Kehpt-Windows-x64
SetupIconFile=..\..\kehpt-native\assets\app-icon\kehpt.ico
UninstallDisplayIcon={app}\Kehpt.ico
WizardStyle=modern
Compression=lzma2
SolidCompression=yes
[Files]
Source: "..\..\target\release\kehpt.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\target\release\kehpt-desktop.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\build\raw\bin\libraw.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\build\notices\*"; DestDir: "{app}\notices"; Flags: ignoreversion recursesubdirs
Source: "..\..\kehpt-native\assets\app-icon\kehpt.ico"; DestDir: "{app}"; DestName: "Kehpt.ico"
[Icons]
Name: "{userprograms}\Kehpt"; Filename: "{app}\kehpt-desktop.exe"; IconFilename: "{app}\Kehpt.ico"
[Run]
Filename: "{app}\kehpt-desktop.exe"; Description: "Open Kehpt"; Flags: nowait postinstall skipifsilent
