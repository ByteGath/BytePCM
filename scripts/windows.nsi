Unicode true
RequestExecutionLevel user
ManifestDPIAware true
SetCompressor /SOLID zlib
SetDatablockOptimize on
AllowSkipFiles off
!include "MUI2.nsh"
!include "FileFunc.nsh"
!include "x64.nsh"
!include "LogicLib.nsh"

!ifndef VERSION
  !error "Use scripts/package-windows.py to prepare the offline installer."
!endif

!define BASE "${__FILEDIR__}\.."
!define STAGE "${BASE}\dist\AGPL-3.0-only\BytePCM"
!define ENTRY "Software\Microsoft\Windows\CurrentVersion\Uninstall\BytePCM"
!define EDGECLIENT "Software\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"

Name "BytePCM ${VERSION}"
OutFile "${BASE}\dist\AGPL-3.0-only\BytePCM-${VERSION}-windows-x64-setup.exe"
InstallDir "$LOCALAPPDATA\Programs\BytePCM"
VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "BytePCM"
VIAddVersionKey "CompanyName" "BytePCM contributors"
VIAddVersionKey "FileDescription" "BytePCM offline installer"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "BytePCM contributors"
ShowInstDetails show
ShowUninstDetails show

!define MUI_ICON "${BASE}\src-tauri\icons\icon.ico"
!define MUI_UNICON "${BASE}\src-tauri\icons\icon.ico"
!define MUI_ABORTWARNING
!define MUI_WELCOMEPAGE_TITLE "Welcome to BytePCM"
!define MUI_WELCOMEPAGE_TEXT "Play your own music locally.$\r$\n$\r$\nSetup adds BytePCM to your Start menu and installs it for this account only. No account setup or downloads are needed.$\r$\n$\r$\nPlease close BytePCM before updating."
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_RUN "$INSTDIR\BytePCM.exe"
!define MUI_FINISHPAGE_RUN_NOTCHECKED
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

Var Portable

Function .onInit
  SetShellVarContext current
  ${IfNot} ${RunningX64}
    MessageBox MB_OK|MB_ICONSTOP "This build requires 64-bit Windows." /SD IDOK
    SetErrorLevel 10
    Abort
  ${EndIf}
  ; Read both official Evergreen registrations. Never start a bootstrapper.
  SetRegView 32
  ReadRegStr $0 HKLM "${EDGECLIENT}" "pv"
  SetRegView 64
  ${If} $0 == ""
  ${OrIf} $0 == "0.0.0.0"
    ReadRegStr $0 HKCU "${EDGECLIENT}" "pv"
  ${EndIf}
  ${If} $0 == ""
  ${OrIf} $0 == "0.0.0.0"
    MessageBox MB_ICONSTOP|MB_OK "BytePCM needs the Microsoft Edge WebView2 Runtime. Install it from Microsoft and run setup again. No changes were made." /SD IDOK
    SetErrorLevel 11
    Abort
  ${EndIf}

  ; Silent mode only permits explicit portable extraction. Never register
  ; an installed copy, create a shortcut or launch the app in this mode.
  StrCpy $Portable "no"
  ${If} ${Silent}
    ${GetParameters} $1
    ${If} $1 != "/S /PORTABLE"
    ${AndIf} $1 != "/PORTABLE"
      SetErrorLevel 12
      Abort
    ${EndIf}
    StrCpy $Portable "yes"
    StrCpy $INSTDIR "$EXEDIR\BytePCM Portable"
    IfFileExists "$INSTDIR\*.*" 0 +3
    SetErrorLevel 13
    Abort
  ${Else}
    StrCpy $INSTDIR "$LOCALAPPDATA\Programs\BytePCM"
    ReadRegStr $1 HKCU "${ENTRY}" "InstallLocation"
    ${If} ${FileExists} "$INSTDIR\*.*"
    ${AndIf} $1 != "$INSTDIR"
      MessageBox MB_OK|MB_ICONSTOP "This folder already contains files from another copy. Please move that folder to a safe location before installing.$\r$\n$\r$\n$INSTDIR"
      SetErrorLevel 14
      Abort
    ${EndIf}
  ${EndIf}
FunctionEnd

Section "BytePCM"
  SetOutPath "$INSTDIR"
  SetOverwrite on
  File "${STAGE}\BytePCM.exe"
  File "${STAGE}\LICENSE.txt"
  File "${STAGE}\QUICKSTART.txt"
  File "${STAGE}\THIRD_PARTY_NOTICES.txt"
  ${If} $Portable == "yes"
    File "${STAGE}\BytePCM.portable"
  ${Else}
    WriteUninstaller "$INSTDIR\Uninstall.exe"
    CreateShortcut "$SMPROGRAMS\BytePCM.lnk" "$INSTDIR\BytePCM.exe" "" "$INSTDIR\BytePCM.exe" 0
    WriteRegStr HKCU "${ENTRY}" "DisplayName" "BytePCM"
    WriteRegStr HKCU "${ENTRY}" "DisplayVersion" "${VERSION}"
    WriteRegStr HKCU "${ENTRY}" "Publisher" "BytePCM contributors"
    WriteRegStr HKCU "${ENTRY}" "InstallLocation" "$INSTDIR"
    WriteRegStr HKCU "${ENTRY}" "DisplayIcon" "$INSTDIR\BytePCM.exe"
    WriteRegStr HKCU "${ENTRY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
    WriteRegDWORD HKCU "${ENTRY}" "NoModify" 1
    WriteRegDWORD HKCU "${ENTRY}" "NoRepair" 1
  ${EndIf}
SectionEnd

Function un.onInit
  SetRegView 64
  SetShellVarContext current
  ReadRegStr $1 HKCU "${ENTRY}" "InstallLocation"
  ${If} $1 != "$LOCALAPPDATA\Programs\BytePCM"
  ${OrIf} $INSTDIR != $1
    MessageBox MB_ICONSTOP|MB_OK "BytePCM could not confirm the installation folder. No files were removed." /SD IDOK
    SetErrorLevel 15
    Abort
  ${EndIf}
FunctionEnd

Section "Uninstall"
  ; Remove only known application files. Keep every catalog and media file.
  ClearErrors
  Delete "$INSTDIR\BytePCM.exe"
  ${If} ${Errors}
    MessageBox MB_ICONSTOP|MB_OK "Close BytePCM and run the uninstaller again." /SD IDOK
    SetErrorLevel 16
    Abort
  ${EndIf}
  Delete "$INSTDIR\LICENSE.txt"
  Delete "$INSTDIR\QUICKSTART.txt"
  Delete "$INSTDIR\THIRD_PARTY_NOTICES.txt"
  Delete "$SMPROGRAMS\BytePCM.lnk"
  DeleteRegKey HKCU "${ENTRY}"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
SectionEnd
