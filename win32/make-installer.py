#!/usr/bin/env python3
# NSIS script generator for Performous.
# Copyright (C) 2010 John Stumpo
#
# This program is free software: you can redistribute it and/or modify
# it under the terms of the GNU General Public License as published by
# the Free Software Foundation, either version 2 of the License, or
# (at your option) any later version.
#
# This program is distributed in the hope that it will be useful,
# but WITHOUT ANY WARRANTY; without even the implied warranty of
# MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
# GNU General Public License for more details.
#
# You should have received a copy of the GNU General Public License
# along with this program.  If not, see <http://www.gnu.org/licenses/>.

"""Package the directory produced by cargo dist windows."""
import os
import subprocess
from pathlib import Path

stage = Path('target/dist/windows').resolve()
if not (stage / 'Performous.exe').is_file():
    raise SystemExit('Run cargo dist windows first.')
version = os.environ.get('PERFORMOUS_VERSION') or subprocess.check_output(
    ['git', 'describe', '--tags', '--match', '[0-9]*'], text=True
).strip()
os.chdir(stage.parent)

def instpath(*elements):
    return os.path.join(*elements).replace('/', '\\').replace('.\\', '')

makensis_script = fr'''!include "MUI2.nsh"
!include FileFunc.nsh

!define MUI_HEADERIMAGE
!define MUI_HEADERIMAGE_BITMAP "..\..\win32\nsis\headerimage.bmp"
!define MUI_WELCOMEFINISHPAGE_BITMAP "..\..\win32\nsis\welcomefinishpage.bmp"
!define VERSION "{version!s}"
!define REGKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\Performous"

Name "Performous ${{VERSION}}"
OutFile "Performous-${{VERSION}}.exe"
Unicode true

SetCompressor /SOLID lzma

ShowInstDetails show
ShowUninstDetails show

InstallDir "$PROGRAMFILES64\Performous"
InstallDirRegKey HKLM ${{REGKEY}} "InstallLocation"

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
'''

for root, dirs, files in os.walk('windows'):
    root = os.path.relpath(root, 'windows')
    makensis_script += '  SetOutPath "$INSTDIR\\{}"\n'.format(instpath(root))
    for file in files:
        makensis_script += '  File "{}"\n'.format(instpath('windows', root, file))

makensis_script += r'''  WriteUninstaller "$INSTDIR\uninst.exe"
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
  WriteRegStr HKLM ${REGKEY} "HelpLink" "http://performous.org/"
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  IntFmt $0 "0x%08X" $0
  WriteRegDWORD HKLM ${REGKEY} "EstimatedSize" "$0"
  WriteRegDWORD HKLM ${REGKEY} "NoModify" 1
  WriteRegDWORD HKLM ${REGKEY} "NoRepair" 1
SectionEnd

Section Uninstall
  RmDir "$INSTDIR\songs"
'''

for root, dirs, files in os.walk('windows', topdown=False):
    root = os.path.relpath(root, 'windows')
    for dir in dirs:
        makensis_script += '  RmDir "$INSTDIR\\{}"\n'.format(instpath(root, dir))
    for file in files:
        makensis_script += '  Delete "$INSTDIR\\{}"\n'.format(instpath(root, file))
    makensis_script += '  RmDir "$INSTDIR\\{}"\n'.format(instpath(root))

makensis_script += r'''  Delete "$INSTDIR\uninst.exe"
  RmDir "$INSTDIR"
  SetShellVarContext all
  Delete "$SMPROGRAMS\Performous\Performous.lnk"
  Delete "$SMPROGRAMS\Performous\Songs.lnk"
  Delete "$SMPROGRAMS\Performous\Uninstall.lnk"
  RmDir "$SMPROGRAMS\Performous"
  DeleteRegKey HKLM ${REGKEY}
SectionEnd
'''

subprocess.run(
    [os.environ.get('MAKENSIS', 'makensis'), '-INPUTCHARSET', 'UTF8', '-'],
    input=makensis_script, check=True, encoding='utf-8',
)
