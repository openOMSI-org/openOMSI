Unicode true
ManifestDPIAware true
RequestExecutionLevel user
!ifndef COMPRESSOR
  !define COMPRESSOR lzma
!endif
SetCompressor /SOLID ${COMPRESSOR}

!include "MUI2.nsh"
!include "nsDialogs.nsh"
!include "LogicLib.nsh"
!include "Sections.nsh"
!include "StrFunc.nsh"
!include "FileFunc.nsh"
${UnStrLoc}

!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\openOMSI"
; the WebView2 runtime's client key of Microsoft's updater (the same for every installation)
!define WEBVIEW2_KEY "Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"
; OMSI 2 on Steam (app 252530)
!define OMSI2_STEAM_KEY "SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\Steam App 252530"

Var Omsi2Dir
Var Omsi2Field
Var Omsi2Browse

Name "openOMSI"
OutFile "${OUT}"
InstallDir "$LOCALAPPDATA\Programs\openOMSI"
InstallDirRegKey HKCU "${UNINSTALL_KEY}" "InstallLocation"
BrandingText "openOMSI ${VERSION}"

!define MUI_ICON "assets\icons\app\openomsi.ico"
!define MUI_UNICON "assets\icons\app\openomsi.ico"
!define MUI_BGCOLOR 121212
!define MUI_TEXTCOLOR EDEDED
!define MUI_HEADERIMAGE
!define MUI_HEADERIMAGE_RIGHT
!define MUI_HEADERIMAGE_BITMAP "assets\icons\app\installer-header.bmp"
!define MUI_HEADERIMAGE_UNBITMAP "assets\icons\app\installer-header.bmp"
!define MUI_WELCOMEFINISHPAGE_BITMAP "assets\icons\app\installer-sidebar.bmp"
!define MUI_UNWELCOMEFINISHPAGE_BITMAP "assets\icons\app\installer-sidebar.bmp"
!define MUI_ABORTWARNING
!define MUI_FINISHPAGE_RUN "$INSTDIR\openomsi.exe"

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_DIRECTORY
Page custom Omsi2Page Omsi2Leave
!insertmacro MUI_PAGE_INSTFILES
!define MUI_PAGE_CUSTOMFUNCTION_SHOW FinishShow
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "French"
!insertmacro MUI_LANGUAGE "German"
!insertmacro MUI_LANGUAGE "Spanish"
!insertmacro MUI_LANGUAGE "Catalan"
!insertmacro MUI_LANGUAGE "Italian"
!insertmacro MUI_LANGUAGE "Dutch"
!insertmacro MUI_LANGUAGE "Swedish"
!insertmacro MUI_LANGUAGE "Polish"
!insertmacro MUI_LANGUAGE "Czech"
!insertmacro MUI_LANGUAGE "Hungarian"
!insertmacro MUI_LANGUAGE "PortugueseBR"
!insertmacro MUI_LANGUAGE "Portuguese"
!insertmacro MUI_LANGUAGE "Russian"
!insertmacro MUI_LANGUAGE "Ukrainian"
!insertmacro MUI_LANGUAGE "Belarusian"
!insertmacro MUI_LANGUAGE "SerbianLatin"
!insertmacro MUI_LANGUAGE "Turkish"
!insertmacro MUI_LANGUAGE "SimpChinese"
!insertmacro MUI_LANGUAGE "TradChinese"
!insertmacro MUI_LANGUAGE "Japanese"
!insertmacro MUI_LANGUAGE "Korean"
!insertmacro MUI_LANGUAGE "Hindi"
!insertmacro MUI_LANGUAGE "Vietnamese"
!insertmacro MUI_LANGUAGE "Thai"
!insertmacro MUI_LANGUAGE "Malay"
!insertmacro MUI_LANGUAGE "Indonesian"

!include "scripts\windows\installer-strings.nsh"

Section "!openOMSI" SecGame
  SectionIn RO
  SetOutPath "$INSTDIR"
  File "${DIST}\*.*"
  Delete "$INSTDIR\openomsi-launcher.exe"
  WriteUninstaller "$INSTDIR\uninstall.exe"
  ; the OMSI 2 folder the player chose: the game and the launcher look there first
  ; (an empty choice leaves it to their own search: Steam libraries, the usual folders)
  ${If} $Omsi2Dir != ""
    ClearErrors
    FileOpen $0 "$PROFILE\.openomsi-root" w
    ${IfNot} ${Errors}
      ; in UTF-8, as the game reads it (FileWrite converts to the Windows code page)
      StrCpy $1 $Omsi2Dir
      System::Call 'kernel32::WideCharToMultiByte(i 65001, i 0, w r1, i -1, p 0, i 0, p 0, p 0) i .r2'
      System::Alloc $2
      Pop $3
      System::Call 'kernel32::WideCharToMultiByte(i 65001, i 0, w r1, i -1, p r3, i r2, p 0, p 0)'
      IntOp $2 $2 - 1
      System::Call 'kernel32::WriteFile(p r0, p r3, i r2, *i .r4, p 0)'
      System::Free $3
      FileClose $0
    ${EndIf}
  ${EndIf}
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayName" "openOMSI"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayIcon" "$INSTDIR\openomsi.exe"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "Publisher" "openOMSI"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "URLInfoAbout" "https://github.com/openOMSI-org/openOMSI"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoRepair" 1
SectionEnd

Section "$(SEC_STARTMENU)" SecStartMenu
  CreateShortcut "$SMPROGRAMS\openOMSI.lnk" "$INSTDIR\openomsi.exe"
SectionEnd

Section "$(SEC_DESKTOP)" SecDesktop
  CreateShortcut "$DESKTOP\openOMSI.lnk" "$INSTDIR\openomsi.exe"
SectionEnd

; The launcher draws its window with Microsoft Edge WebView2 (part of Windows 11 and of an
; updated Windows 10). Where Windows has none, Microsoft's Evergreen Bootstrapper, which
; this installer carries, downloads and installs it.
Section "$(SEC_WEBVIEW2)" SecWebView2
  Call HasWebView2
  Pop $0
  ${If} $0 == "1"
    DetailPrint "$(WEBVIEW2_PRESENT)"
  ${Else}
!ifdef WEBVIEW2_BOOTSTRAPPER
    DetailPrint "$(WEBVIEW2_INSTALLING)"
    InitPluginsDir
    File "/oname=$PLUGINSDIR\MicrosoftEdgeWebview2Setup.exe" "${WEBVIEW2_BOOTSTRAPPER}"
    ExecWait '"$PLUGINSDIR\MicrosoftEdgeWebview2Setup.exe" /silent /install' $1
    DetailPrint "WebView2: $1"
    Call HasWebView2
    Pop $0
    ${If} $0 != "1"
      IfSilent +2
      MessageBox MB_OK|MB_ICONEXCLAMATION "$(WEBVIEW2_FAILED)"
    ${EndIf}
!else
    DetailPrint "$(WEBVIEW2_FAILED)"
!endif
  ${EndIf}
SectionEnd

!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
  !insertmacro MUI_DESCRIPTION_TEXT ${SecGame} "$(DESC_GAME)"
  !insertmacro MUI_DESCRIPTION_TEXT ${SecStartMenu} "$(DESC_STARTMENU)"
  !insertmacro MUI_DESCRIPTION_TEXT ${SecDesktop} "$(DESC_DESKTOP)"
  !insertmacro MUI_DESCRIPTION_TEXT ${SecWebView2} "$(DESC_WEBVIEW2)"
!insertmacro MUI_FUNCTION_DESCRIPTION_END

; "1" on the stack when Windows has a WebView2 runtime (machine-wide or for this user)
Function HasWebView2
  ReadRegStr $0 HKLM "SOFTWARE\WOW6432Node\${WEBVIEW2_KEY}" "pv"
  ${If} $0 == ""
  ${OrIf} $0 == "0.0.0.0"
    ReadRegStr $0 HKLM "SOFTWARE\${WEBVIEW2_KEY}" "pv"
  ${EndIf}
  ${If} $0 == ""
  ${OrIf} $0 == "0.0.0.0"
    ReadRegStr $0 HKCU "Software\${WEBVIEW2_KEY}" "pv"
  ${EndIf}
  ${If} $0 == ""
  ${OrIf} $0 == "0.0.0.0"
    Push "0"
  ${Else}
    Push "1"
  ${EndIf}
FunctionEnd

Function .onInit
  ; the folder chosen before, else OMSI 2's Steam folder (/OMSI2=<folder> on the command
  ; line chooses it for a silent installation)
  ${GetOptions} $CMDLINE "/OMSI2=" $Omsi2Dir
  ${If} $Omsi2Dir == ""
    ClearErrors
    FileOpen $0 "$PROFILE\.openomsi-root" r
    ${IfNot} ${Errors}
      System::Alloc 4096
      Pop $1
      System::Call 'kernel32::ReadFile(p r0, p r1, i 4095, *i .r2, p 0)'
      System::Call 'kernel32::MultiByteToWideChar(i 65001, i 8, p r1, i -1, w .r3, i ${NSIS_MAX_STRLEN}) i .r2'
      System::Free $1
      ; (not UTF-8: written by an older installer, in the Windows code page)
      ${If} $2 == 0
        FileSeek $0 0
        FileRead $0 $3
      ${EndIf}
      FileClose $0
      StrCpy $Omsi2Dir $3
    ${EndIf}
  ${EndIf}
  ${If} $Omsi2Dir == ""
    SetRegView 64
    ReadRegStr $Omsi2Dir HKLM "${OMSI2_STEAM_KEY}" "InstallLocation"
    SetRegView 32
    ${If} $Omsi2Dir == ""
      ReadRegStr $Omsi2Dir HKLM "${OMSI2_STEAM_KEY}" "InstallLocation"
    ${EndIf}
  ${EndIf}
FunctionEnd

; OMSI 2's folder: openOMSI plays its maps and buses. Optional - without it the game starts
; with what openOMSI brings and finds OMSI 2 itself once it is installed.
Function Omsi2Page
  !insertmacro MUI_HEADER_TEXT "$(OMSI2_TITLE)" "$(OMSI2_SUBTITLE)"
  nsDialogs::Create 1018
  Pop $0
  ${If} $0 == error
    Abort
  ${EndIf}
  ${NSD_CreateLabel} 0 0 100% 48u "$(OMSI2_TEXT)"
  Pop $0
  ${NSD_CreateDirRequest} 0 56u 75% 13u "$Omsi2Dir"
  Pop $Omsi2Field
  ${NSD_CreateBrowseButton} 77% 55u 23% 15u "$(OMSI2_BROWSE)"
  Pop $Omsi2Browse
  ${NSD_OnClick} $Omsi2Browse Omsi2BrowseClick
  ${NSD_CreateLabel} 0 80u 100% 36u "$(OMSI2_NONE)"
  Pop $0
  nsDialogs::Show
FunctionEnd

Function Omsi2BrowseClick
  ${NSD_GetText} $Omsi2Field $0
  nsDialogs::SelectFolderDialog "$(OMSI2_TITLE)" "$0"
  Pop $0
  ${If} $0 != error
    ${NSD_SetText} $Omsi2Field "$0"
  ${EndIf}
FunctionEnd

Function Omsi2Leave
  ${NSD_GetText} $Omsi2Field $Omsi2Dir
  ${If} $Omsi2Dir != ""
  ${AndIfNot} ${FileExists} "$Omsi2Dir\Omsi.exe"
    MessageBox MB_YESNO|MB_ICONQUESTION "$(OMSI2_NOT_THERE)" IDYES +2
    Abort
  ${EndIf}
FunctionEnd

Function FinishShow
  System::Call 'uxtheme::SetWindowTheme(p $mui.FinishPage.Run, w " ", w " ")'
  SetCtlColors $mui.FinishPage.Run EDEDED 121212
FunctionEnd

Section "Uninstall"
  !include "${UNINSTALL_LIST}"
  ClearErrors
  FileOpen $0 "$INSTDIR\.openomsi-files" r
  IfErrors manifest_done
  manifest_next:
    ClearErrors
    FileRead $0 $1
    IfErrors manifest_end
  manifest_trim:
    StrCpy $2 $1 1 -1
    StrCmp $2 "$\n" +2
    StrCmp $2 "$\r" 0 +3
    StrCpy $1 $1 -1
    Goto manifest_trim
    StrCmp $1 "" manifest_next
    StrCmp $1 "." manifest_next
    StrCmp $1 ".." manifest_next
    ${UnStrLoc} $2 $1 "\" ">"
    StrCmp $2 "" 0 manifest_next
    ${UnStrLoc} $2 $1 "/" ">"
    StrCmp $2 "" 0 manifest_next
    Delete "$INSTDIR\$1"
    Goto manifest_next
  manifest_end:
  FileClose $0
  manifest_done:
  ; (what the launcher's optional NVIDIA DLSS installer put beside the game)
  Delete "$INSTDIR\sl.interposer.dll"
  Delete "$INSTDIR\sl.common.dll"
  Delete "$INSTDIR\sl.dlss.dll"
  Delete "$INSTDIR\nvngx_dlss.dll"
  Delete "$INSTDIR\sl.dlss_g.dll"
  Delete "$INSTDIR\nvngx_dlssg.dll"
  Delete "$INSTDIR\sl.reflex.dll"
  Delete "$INSTDIR\sl.pcl.dll"
  Delete "$INSTDIR\reflex.license.txt"
  Delete "$INSTDIR\nvngx_dlss.license.txt"
  Delete "$INSTDIR\NVIDIA-Streamline-LICENSE.txt"
  Delete "$INSTDIR\NVIDIA-Streamline-NOTICE.txt"
  Delete "$INSTDIR\*.old-update"
  Delete "$INSTDIR\*.bad-update"
  Delete "$INSTDIR\.openomsi-files"
  Delete "$INSTDIR\.openomsi-previous"
  RMDir /r "$INSTDIR\.openomsi-update"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\openOMSI.lnk"
  Delete "$DESKTOP\openOMSI.lnk"
  DeleteRegKey HKCU "${UNINSTALL_KEY}"
SectionEnd
