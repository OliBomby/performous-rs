; Copyright (C) 2010 John Stumpo
; SPDX-License-Identifier: GPL-2.0-or-later

; Prefer a native x64 installer when the NSIS distribution provides it.
!if /FileExists "${NSISDIR}\Stubs\lzma_solid-amd64-unicode"
  Target amd64-unicode
!endif

!include "MUI2.nsh"
!include FileFunc.nsh

!define MUI_HEADERIMAGE
!define MUI_HEADERIMAGE_BITMAP "headerimage.bmp"
!define MUI_WELCOMEFINISHPAGE_BITMAP "welcomefinishpage.bmp"
!define VERSION "@VERSION@"
!define REGKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\Performous"

Name "Performous ${VERSION}"
OutFile "installer.exe"
Unicode true

SetCompressor /SOLID lzma

ShowInstDetails show
ShowUninstDetails show

InstallDir "$PROGRAMFILES64\Performous"
InstallDirRegKey HKLM ${REGKEY} "InstallLocation"

RequestExecutionLevel admin

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_WELCOME
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_UNPAGE_FINISH

!insertmacro MUI_LANGUAGE "English"

Section
  SetOutPath "$INSTDIR"
  File /r "payload\*"
  WriteUninstaller "$INSTDIR\uninst.exe"
  SetShellVarContext all
  CreateDirectory "$INSTDIR\songs"
  CreateDirectory "$SMPROGRAMS\Performous"
  SetOutPath "$INSTDIR"
  CreateShortcut "$SMPROGRAMS\Performous\Performous.lnk" "$INSTDIR\Performous.exe"
  CreateShortCut "$SMPROGRAMS\Performous\Songs.lnk" "$INSTDIR\songs"
  CreateShortcut "$SMPROGRAMS\Performous\Uninstall.lnk" "$INSTDIR\uninst.exe"
  WriteRegStr HKLM ${REGKEY} "DisplayName" "Performous"
  WriteRegStr HKLM ${REGKEY} "UninstallString" "$\"$INSTDIR\uninst.exe$\""
  WriteRegStr HKLM ${REGKEY} "InstallLocation" "$INSTDIR"
  WriteRegStr HKLM ${REGKEY} "DisplayIcon" "$INSTDIR\Performous.exe"
  WriteRegStr HKLM ${REGKEY} "DisplayVersion" "${VERSION}"
  WriteRegStr HKLM ${REGKEY} "HelpLink" "https://github.com/OliBomby/performous-rs"
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  IntFmt $0 "0x%08X" $0
  WriteRegDWORD HKLM ${REGKEY} "EstimatedSize" "$0"
  WriteRegDWORD HKLM ${REGKEY} "NoModify" 1
  WriteRegDWORD HKLM ${REGKEY} "NoRepair" 1
SectionEnd

Section Uninstall
  RmDir "$INSTDIR\songs"
@UNINSTALL@
  Delete "$INSTDIR\uninst.exe"
  RmDir "$INSTDIR"
  SetShellVarContext all
  Delete "$SMPROGRAMS\Performous\Performous.lnk"
  Delete "$SMPROGRAMS\Performous\Songs.lnk"
  Delete "$SMPROGRAMS\Performous\Uninstall.lnk"
  RmDir "$SMPROGRAMS\Performous"
  DeleteRegKey HKLM ${REGKEY}
SectionEnd
