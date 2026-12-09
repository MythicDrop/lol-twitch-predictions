; Mythic Guess setup program (Inno Setup 6: https://jrsoftware.org/ishelp/).
;
; Built by release.yml:
;   iscc /DVersion=<version> /DSource=<folder with the app> /DOutput=<dist> installer.iss
; and published as auto-predictions-v<version>-x86_64-pc-windows-msvc-setup.exe,
; the name fastframe-update downloads for installed copies
; (fastframe-update, release.rs: asset_name). The updater runs that file with
; /VERYSILENT /DIR=<this folder> to update in place (stage.rs:
; installer_arguments), so it installs per user and never asks for admin.

#ifndef Version
  #error Pass /DVersion=<version>
#endif
#ifndef Source
  #error Pass /DSource=<folder holding auto-predictions.exe>
#endif
#ifndef Output
  #define Output "."
#endif

[Setup]
; Never change: Windows matches upgrades and the uninstall entry by it.
AppId={{E87E7C8A-5894-4BE0-BB6B-2C3E6615003A}
AppName=Mythic Guess
AppVersion={#Version}
AppVerName=Mythic Guess {#Version}
AppPublisher=MythicDrop
AppPublisherURL=https://github.com/MythicDrop/lol-twitch-predictions
AppSupportURL=https://github.com/MythicDrop/lol-twitch-predictions/issues
; Per user: %LOCALAPPDATA%\Programs\Mythic Guess, no admin prompt, and a
; folder the updater can write to.
PrivilegesRequired=lowest
DefaultDirName={autopf}\Mythic Guess
DisableDirPage=yes
DisableProgramGroupPage=yes
DisableReadyPage=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
UninstallDisplayName=Mythic Guess
UninstallDisplayIcon={app}\auto-predictions.exe
; The installer's own icon; relative to this script's folder.
SetupIconFile=..\assets\app.ico
OutputDir={#Output}
OutputBaseFilename=auto-predictions-v{#Version}-x86_64-pc-windows-msvc-setup
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
CloseApplications=yes

[Tasks]
Name: desktopicon; Description: "Put Mythic Guess on the desktop"

[Files]
Source: "{#Source}\auto-predictions.exe"; DestDir: "{app}"; Flags: ignoreversion
; Tells the updater this copy came from the setup program (fastframe-update,
; detect.rs: windows_installer).
Source: "{#Source}\auto-predictions-installer.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Source}\licenses\*"; DestDir: "{app}\licenses"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Mythic Guess"; Filename: "{app}\auto-predictions.exe"
Name: "{autodesktop}\Mythic Guess"; Filename: "{app}\auto-predictions.exe"; Tasks: desktopicon

[Run]
; Not when the updater runs it silently: the updater starts the app itself.
Filename: "{app}\auto-predictions.exe"; Description: "Open Mythic Guess"; Flags: nowait postinstall skipifsilent

[Registry]
; "Start with Windows" (fastframe-autostart, windows.rs) writes this value;
; take it away on uninstall so Windows doesn't try to start a missing app.
; Settings and the Twitch sign-in in %APPDATA% are kept.
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: none; ValueName: "Auto Predictions for League"; Flags: uninsdeletevalue
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run"; ValueType: none; ValueName: "Auto Predictions for League"; Flags: uninsdeletevalue
