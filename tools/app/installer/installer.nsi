; The installer for Windows. It installs for the player alone, which asks for no rights, takes the
; place of the version that is there and opens the app. What the player set is not in its folder.

Unicode true
Target amd64-unicode
SetCompressor /SOLID lzma
RequestExecutionLevel user
ManifestDPIAware true
ManifestSupportedOS all

!define PROGRAM "bathynomos-companion.exe"
!define SHORTCUT "$SMPROGRAMS\BathynomOS.lnk"
!define ENTRY "Software\Microsoft\Windows\CurrentVersion\Uninstall\BathynomOS"
; How long the app may take to close: it gives up what it is preparing.
!define PAUSE 250
!define PAUSES 60
!define ERROR_ALREADY_EXISTS 183

Name "BathynomOS"
OutFile "${OUTPUT}"
Icon "${ICON}"
UninstallIcon "${ICON}"
BrandingText " "
AutoCloseWindow true
AllowSkipFiles off
ShowInstDetails nevershow
ShowUninstDetails nevershow
VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "BathynomOS"
VIAddVersionKey "FileDescription" "BathynomOS"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "BathynomOS contributors"

Page instfiles
UninstPage uninstConfirm
UninstPage instfiles

!include "languages.nsh"

; Closes the app that is installed, once the player agreed. Ends the work if they do not.
!macro CLOSE_APP
  Push $0
  Push $1
  Call ${UN}IsOpen
  Pop $0
  ${If} $0 == 1
    MessageBox MB_OKCANCEL|MB_ICONEXCLAMATION "$(IS_OPEN)" /SD IDOK IDOK +2
      Abort
    nsExec::Exec '"$SYSDIR\taskkill.exe" /IM ${PROGRAM}'
    Pop $0
    ${For} $1 1 ${PAUSES}
      Call ${UN}IsOpen
      Pop $0
      ${If} $0 == 0
        ${ExitFor}
      ${EndIf}
      Sleep ${PAUSE}
    ${Next}
  ${EndIf}
  Pop $1
  Pop $0
!macroend

; Whether the installed app runs, on the stack: Windows lets nobody write a program that does.
!macro IS_OPEN
  Push $0
  ${If} ${FileExists} "$INSTDIR\${PROGRAM}"
    ClearErrors
    FileOpen $0 "$INSTDIR\${PROGRAM}" a
    ${If} ${Errors}
      StrCpy $0 1
    ${Else}
      FileClose $0
      StrCpy $0 0
    ${EndIf}
  ${Else}
    StrCpy $0 0
  ${EndIf}
  Exch $0
!macroend

; Takes the folder of the app away whole, or not at all. Puts the new version in its place when
; `NEW` is its folder: the old one stays if it cannot be.
!macro REPLACE_APP NEW
  ; A folder that a program is in cannot be renamed.
  SetOutPath "$TEMP"
  ${Do}
    RMDir /r "$INSTDIR.old"
    ClearErrors
    ${If} ${FileExists} "$INSTDIR\*.*"
      Rename "$INSTDIR" "$INSTDIR.old"
    ${EndIf}
    !if "${NEW}" != ""
      ${IfNot} ${Errors}
        Rename "${NEW}" "$INSTDIR"
        ${If} ${Errors}
          Rename "$INSTDIR.old" "$INSTDIR"
          SetErrors
        ${EndIf}
      ${EndIf}
    !endif
    ${IfNot} ${Errors}
      ${ExitDo}
    ${EndIf}
    MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "$(IN_USE)" /SD IDCANCEL IDRETRY +3
      RMDir /r "$INSTDIR.new"
      Abort
  ${Loop}
  RMDir /r "$INSTDIR.old"
!macroend

!include "LogicLib.nsh"
!include "FileFunc.nsh"

Function IsOpen
  !insertmacro IS_OPEN
FunctionEnd

Function un.IsOpen
  !insertmacro IS_OPEN
FunctionEnd

!macro START
  ; A second one that the player opened would work in the same folder.
  System::Call 'kernel32::CreateMutexW(p 0, i 0, w "BathynomOS installer") p ?e'
  Pop $0
  ${If} $0 == ${ERROR_ALREADY_EXISTS}
    Abort
  ${EndIf}
  ; Always this one, whatever the command line says: it is removed with all it holds.
  StrCpy $INSTDIR "$LOCALAPPDATA\Programs\BathynomOS"
  ; The name of each file tells the player nothing.
  SetDetailsPrint none
!macroend

Function .onInit
  !insertmacro START
FunctionEnd

Function un.onInit
  !insertmacro START
FunctionEnd

Section
  !define UN ""
  !insertmacro CLOSE_APP
  !undef UN

  ; The version that is there stays until this one is whole.
  RMDir /r "$INSTDIR.new"
  ClearErrors
  SetOutPath "$INSTDIR.new"
  File /r "${FOLDER}/*"
  WriteUninstaller "$INSTDIR.new\uninstall.exe"
  ${If} ${Errors}
    SetOutPath "$TEMP"
    RMDir /r "$INSTDIR.new"
    Abort
  ${EndIf}
  !insertmacro REPLACE_APP "$INSTDIR.new"

  ; The folder that a shortcut opens the app in.
  SetOutPath "$INSTDIR"
  CreateShortcut "${SHORTCUT}" "$INSTDIR\${PROGRAM}"
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  WriteRegStr HKCU "${ENTRY}" "DisplayName" "BathynomOS"
  WriteRegStr HKCU "${ENTRY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${ENTRY}" "DisplayIcon" "$INSTDIR\${PROGRAM}"
  WriteRegStr HKCU "${ENTRY}" "Publisher" "BathynomOS"
  WriteRegStr HKCU "${ENTRY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${ENTRY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${ENTRY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKCU "${ENTRY}" "EstimatedSize" $0
  WriteRegDWORD HKCU "${ENTRY}" "NoModify" 1
  WriteRegDWORD HKCU "${ENTRY}" "NoRepair" 1
SectionEnd

Function .onInstSuccess
  ${IfNot} ${Silent}
    Exec '"$INSTDIR\${PROGRAM}"'
  ${EndIf}
FunctionEnd

Section "un."
  !define UN "un."
  !insertmacro CLOSE_APP
  !undef UN
  !insertmacro REPLACE_APP ""
  Delete "${SHORTCUT}"
  DeleteRegKey HKCU "${ENTRY}"
SectionEnd
