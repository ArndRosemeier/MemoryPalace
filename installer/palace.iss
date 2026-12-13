; Memory Palace: the Windows installer (Inno Setup 6).
; Built by .github/workflows/windows-installer.yml on every push to main:
;   iscc /DAppVersion=0.105 /DSrc=<folder with memory_palace.exe and dxc> installer\palace.iss
; Installs for the current user (no admin prompt) into
; %LOCALAPPDATA%\Programs\Memory Palace; an admin may choose all users.
; The index and settings live in %LOCALAPPDATA%\MemoryPalace and are kept
; on uninstall, so a reinstall opens the palace at once.

#ifndef AppVersion
  #define AppVersion "0.0"
#endif
#ifndef Src
  #define Src "..\target\release"
#endif

[Setup]
AppId={{6E0C5B7A-3F2D-4B8E-9C61-5A7D2E4F8B13}
AppName=Memory Palace
AppVersion={#AppVersion}
AppVerName=Memory Palace {#AppVersion}
AppPublisher=Arnd Rosemeier
AppPublisherURL=https://github.com/ArndRosemeier/MemoryPalace
AppSupportURL=https://github.com/ArndRosemeier/MemoryPalace/issues
DefaultDirName={autopf}\Memory Palace
DefaultGroupName=Memory Palace
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
LicenseFile=..\LICENSE
SetupIconFile=..\assets\icon\palace.ico
UninstallDisplayIcon={app}\memory_palace.exe
WizardStyle=modern
Compression=lzma2/ultra64
SolidCompression=yes
OutputDir=..\target\installer
OutputBaseFilename=MemoryPalace-Setup-{#AppVersion}

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"
Name: "german"; MessagesFile: "compiler:Languages\German.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"

[Files]
Source: "{#Src}\memory_palace.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Src}\dxcompiler.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Src}\dxil.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"
Source: "..\CHANGELOG.md"; DestDir: "{app}"; DestName: "WHATS-NEW.txt"
Source: "THIRD-PARTY.txt"; DestDir: "{app}"
Source: "..\assets\fonts\OFL-*.txt"; DestDir: "{app}\licenses"

[Icons]
Name: "{autoprograms}\Memory Palace"; Filename: "{app}\memory_palace.exe"; WorkingDir: "{app}"
Name: "{autodesktop}\Memory Palace"; Filename: "{app}\memory_palace.exe"; WorkingDir: "{app}"; Tasks: desktopicon

[Run]
Filename: "{app}\memory_palace.exe"; Description: "{cm:LaunchProgram,Memory Palace}"; WorkingDir: "{app}"; Flags: nowait postinstall skipifsilent
