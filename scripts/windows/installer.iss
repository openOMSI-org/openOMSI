; Inno Setup script for the per-user Windows installer, an alternative to installer.nsi.
; Build it with scripts/windows/make-innosetup.sh, which supplies the defines below.
; No binary assets are added here: the icon is the one already used by the game.

#ifndef DistDir
  #define DistDir "dist/windows"
#endif
#ifndef Version
  #define Version "0.0.0"
#endif
#ifndef OutputDir
  #define OutputDir "out"
#endif
#ifndef OutputName
  #define OutputName "openOMSI-setup"
#endif
#ifndef IconFile
  #define IconFile "assets\icons\app\openomsi.ico"
#endif

[Setup]
AppName=openOMSI
; Kept stable across versions so a new setup updates the same installation.
AppId=openOMSI
AppVersion={#Version}
AppVerName=openOMSI {#Version}
AppPublisher=openOMSI
AppPublisherURL=https://openomsi.org/
AppSupportURL=https://github.com/openOMSI-org/openOMSI/issues
AppUpdatesURL=https://github.com/openOMSI-org/openOMSI/releases/latest
; The same location as the NSIS installer: a writable folder, no administrator rights.
DefaultDirName={userpf}\openOMSI
DefaultGroupName=openOMSI
DisableProgramGroupPage=yes
UninstallDisplayName=openOMSI
UninstallDisplayIcon={app}\openomsi.exe
SetupIconFile={#IconFile}
Compression=lzma2/max
SolidCompression=yes
PrivilegesRequired=lowest
OutputDir={#OutputDir}
OutputBaseFilename={#OutputName}
WizardStyle=modern

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "Create a desktop shortcut"; Flags: checkedonce

[Files]
; Everything in the prepared release folder. The updater's state and leftovers stay
; outside the installation log: uninstalling must not remove a player's mods or saves.
Source: "{#DistDir}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs; Excludes: ".openomsi-files,.openomsi-previous,\.openomsi-update\*,*.old-update,*.bad-update,*.lnk"

[InstallDelete]
Type: files; Name: "{app}\openomsi-launcher.exe"

[Icons]
Name: "{group}\openOMSI"; Filename: "{app}\openomsi.exe"; IconFilename: "{app}\openomsi.exe"
Name: "{userdesktop}\openOMSI"; Filename: "{app}\openomsi.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\openomsi.exe"; Description: "Launch openOMSI"; Flags: nowait postinstall skipifsilent

[UninstallDelete]
; Files the launcher may have added after the install: the optional NVIDIA DLLs and
; the updater's working files. Player content is deliberately not listed here.
Type: files; Name: "{app}\sl.interposer.dll"
Type: files; Name: "{app}\sl.common.dll"
Type: files; Name: "{app}\sl.dlss.dll"
Type: files; Name: "{app}\nvngx_dlss.dll"
Type: files; Name: "{app}\sl.dlss_g.dll"
Type: files; Name: "{app}\nvngx_dlssg.dll"
Type: files; Name: "{app}\sl.reflex.dll"
Type: files; Name: "{app}\sl.pcl.dll"
Type: files; Name: "{app}\reflex.license.txt"
Type: files; Name: "{app}\nvngx_dlss.license.txt"
Type: files; Name: "{app}\NVIDIA-Streamline-LICENSE.txt"
Type: files; Name: "{app}\NVIDIA-Streamline-NOTICE.txt"
Type: files; Name: "{app}\*.old-update"
Type: files; Name: "{app}\*.bad-update"
Type: files; Name: "{app}\.openomsi-files"
Type: files; Name: "{app}\.openomsi-previous"
Type: filesandordirs; Name: "{app}\.openomsi-update"

[Code]
// Files added by in-app updates are not in Inno's uninstall log. The launcher lists them in
// .openomsi-files; remove them here just as installer.nsi does. Entries with a path separator
// are skipped, so a bad manifest cannot delete anything outside the game folder.
procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  Manifest: string;
  Names: TArrayOfString;
  I: Integer;
  Name: string;
begin
  if CurUninstallStep <> usUninstall then
    Exit;
  Manifest := ExpandConstant('{app}\.openomsi-files');
  if not FileExists(Manifest) then
    Exit;
  if not LoadStringsFromFile(Manifest, Names) then
    Exit;
  for I := 0 to GetArrayLength(Names) - 1 do
  begin
    Name := Trim(Names[I]);
    if (Name <> '') and (Name <> '.') and (Name <> '..') and
       (Pos('\', Name) = 0) and (Pos('/', Name) = 0) then
      DeleteFile(ExpandConstant('{app}\') + Name);
  end;
end;
