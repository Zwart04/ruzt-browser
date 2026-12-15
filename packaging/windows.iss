[Setup]
AppId=RuztBrowserBeta
AppName=Ruzt Browser Beta
AppVersion={#Version}
AppPublisher=Ruzt Browser contributors
AppPublisherURL=https://github.com/Zwart04/ruzt-browser
DefaultDirName={localappdata}\Programs\Ruzt Browser Beta
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir=..\out
OutputBaseFilename=ruzt-browser-{#Version}-windows-x86_64-Setup
LicenseFile=..\LICENSE
WizardStyle=modern
UninstallDisplayIcon={app}\ruzt-browser.exe
DisableProgramGroupPage=yes

[Files]
Source: "..\input\ruzt-browser.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"

[Icons]
Name: "{userprograms}\Ruzt Browser Beta"; Filename: "{app}\ruzt-browser.exe"

[Run]
Filename: "{app}\ruzt-browser.exe"; Description: "Open Ruzt Browser Beta"; Flags: postinstall nowait skipifsilent unchecked
