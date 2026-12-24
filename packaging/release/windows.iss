; KalaSuite-Windows-Setup.exe: installs all ten apps for the current user, so it needs no admin password.
; Built by .github/workflows/release.yml, which passes AppVer and makes the .ico files from the app icons.
[Setup]
AppId=online.kanakprabhakar.kalasuite
AppName=KalaSuite
AppVersion={#AppVer}
AppPublisher=Kanak Prabhakar
AppPublisherURL=https://kanakprabhakar.online
DefaultDirName={autopf}\KalaSuite
DefaultGroupName=KalaSuite
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
SourceDir=..\..
OutputDir=dist
OutputBaseFilename=KalaSuite-Windows-Setup
SetupIconFile=icons\prakash.ico
UninstallDisplayIcon={app}\prakash.ico
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
LicenseFile=LICENSE-APACHE

[Tasks]
Name: desktop; Description: "Put the ten apps on the desktop"; Flags: unchecked

[Files]
Source: "packaging\fonts\*"; DestDir: "{app}"
Source: "LICENSE-APACHE"; DestDir: "{app}"
Source: "NOTICE"; DestDir: "{app}"
; One program, icon and shortcut per app. windows_prepare.py writes this file from apps.tsv.
#include "apps.gen.iss"
