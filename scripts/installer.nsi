Unicode true
!include "FileFunc.nsh"
Var Updating
!include "x64.nsh"
!include "LogicLib.nsh"
!define Key "Software\Microsoft\Windows\CurrentVersion\Uninstall\GitRill"
Name "GitRill (${ARCH})"
OutFile "GitRillBundle.exe"
InstallDir "$LOCALAPPDATA\Programs\GitRill"
RequestExecutionLevel user
AllowSkipFiles off
Icon "gitrill.ico"
UninstallIcon "gitrill.ico"
VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "GitRill"
VIAddVersionKey "FileDescription" "GitRill ${ARCH} Setup"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "Copyright © 2026 GitRill contributors"
Page instfiles
UninstPage uninstConfirm
UninstPage instfiles

Function .onInit
  ${GetParameters} $0
  ClearErrors
  ${GetOptions} $0 "/GITRILLUPDATE" $1
  ${IfNot} ${Errors}
    ReadRegStr $2 HKCU "${Key}" "InstallLocation"
    ${If} $2 == ""
    ${OrIf} $2 != $INSTDIR
      SetErrorLevel 2
      Abort
    ${EndIf}
    StrCpy $Updating "yes"
  ${EndIf}
!if "${ARCH}" == "aarch64"
  ${IfNot} ${IsNativeARM64}
    MessageBox MB_ICONSTOP "This installer requires ARM64 Windows." /SD IDOK
    Abort
  ${EndIf}
!else
  ${If} ${IsNativeIA32}
    MessageBox MB_ICONSTOP "This installer requires 64-bit Windows." /SD IDOK
    Abort
  ${EndIf}
!endif
FunctionEnd

Section
  SetShellVarContext current
  SetOutPath "$INSTDIR"
  SetOverwrite on
  ClearErrors
  File "gitrill.exe"
  SetOutPath "$INSTDIR\resources"
  File "Notices.txt"
  SetOutPath "$INSTDIR"
  IfErrors 0 +3
    MessageBox MB_ICONSTOP "Close GitRill and check folder permissions before retrying." /SD IDOK
    Abort
  ClearErrors
  ${If} $Updating == "yes"
    WriteRegStr HKCU "${Key}" "DisplayVersion" "${VERSION}"
    IfErrors 0 +3
      SetErrorLevel 1
      Abort
    Goto done
  ${EndIf}
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  CreateShortcut "$SMPROGRAMS\GitRill.lnk" "$INSTDIR\gitrill.exe"
  WriteRegStr HKCU "${Key}" "DisplayName" "GitRill"
  WriteRegStr HKCU "${Key}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${Key}" "DisplayIcon" "$INSTDIR\gitrill.exe"
  WriteRegStr HKCU "${Key}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${Key}" "UninstallString" '$\"$INSTDIR\Uninstall.exe$\"'
  done:
  IfErrors 0 +3
    SetErrorLevel 1
    Abort
SectionEnd

Section "Uninstall"
  SetShellVarContext current
  Delete "$INSTDIR\gitrill.exe"
  IfErrors 0 +3
    MessageBox MB_ICONSTOP "Close GitRill before uninstalling." /SD IDOK
    Abort
  Delete "$INSTDIR\resources\Notices.txt"
  RMDir "$INSTDIR\resources"
  Delete "$INSTDIR\Uninstall.exe"
  Delete "$SMPROGRAMS\GitRill.lnk"
  DeleteRegKey HKCU "${Key}"
  RMDir "$INSTDIR"
SectionEnd
