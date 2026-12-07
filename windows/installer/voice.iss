; Встановлювач Voice для Windows (Inno Setup 6). Ставить для поточного користувача, без прав адміністратора:
; %LOCALAPPDATA%\Programs\Voice. Дані (історія, ключ, налаштування) — у %APPDATA%\Voice і при видаленні лишаються.
;   iscc /DVersion=1.0.0 installer\voice.iss   → dist\Voice-Windows-Setup.exe
#ifndef Version
  #define Version "0.0.0"
#endif

[Setup]
AppId={{6F1C2D8E-4B7A-4E2F-9C1D-8A3B5E7F9D21}
AppName=Voice
AppVersion={#Version}
AppVerName=Voice {#Version}
AppPublisher=Voice
DefaultDirName={localappdata}\Programs\Voice
DefaultGroupName=Voice
DisableProgramGroupPage=yes
DisableDirPage=yes
DisableReadyPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir=..\dist
OutputBaseFilename=Voice-Windows-Setup
SetupIconFile=..\app\assets\voice.ico
UninstallDisplayIcon={app}\Voice.exe
UninstallDisplayName=Voice
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
CloseApplications=force
RestartApplications=no

[Languages]
Name: "uk"; MessagesFile: "compiler:Languages\Ukrainian.isl"
Name: "en"; MessagesFile: "compiler:Default.isl"

[CustomMessages]
uk.AutoStart=Запускати Voice разом із Windows
en.AutoStart=Start Voice with Windows
uk.RunVoice=Запустити Voice
en.RunVoice=Start Voice

[Tasks]
Name: "autostart"; Description: "{cm:AutoStart}"

[Files]
Source: "..\target\release\voice.exe"; DestDir: "{app}"; DestName: "Voice.exe"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Voice"; Filename: "{app}\Voice.exe"

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "Voice"; ValueData: """{app}\Voice.exe"""; Flags: uninsdeletevalue; Tasks: autostart

[Run]
Filename: "{app}\Voice.exe"; Description: "{cm:RunVoice}"; Flags: nowait postinstall skipifsilent

[UninstallRun]
Filename: "{sys}\taskkill.exe"; Parameters: "/F /IM Voice.exe"; Flags: runhidden; RunOnceId: "StopVoice"
