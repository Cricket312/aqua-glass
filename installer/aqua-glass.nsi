; Aqua Glass installer (NSIS 3, 64-bit, per-user — no administrator rights needed).
;
; Built by scripts/build-installer.sh:
;   makensis -DVERSION=1.2.0 -DSTAGE=<folder with the files> -DOUTDIR=<output folder> installer/aqua-glass.nsi
;
; Command line (besides NSIS' own /S and /D=<dir>, which must come last):
;   /UPDATE            in-place update started by Aqua Glass itself (no shortcuts touched)
;   /WAITPID=<pid>     wait for that process (the running Aqua Glass) to exit first
;   /RELAUNCH          start Aqua Glass again when done (also after a failed update)
;   /PORTABLEDIR=<dir> bring settings over from a portable copy in <dir> (its data\ folder)
; Uninstaller: /S for silent; /REMOVEDATA also deletes settings, caches and sign-ins.
;
; Program files go to %LOCALAPPDATA%\Programs\Aqua Glass (changeable). User data stays
; where the app keeps it (%APPDATA%\AquaGlass, %LOCALAPPDATA%\AquaGlass) and is never
; written by the installer, except the optional one-time import from a portable copy.

Unicode true
Target amd64-unicode
!ifndef VERSION
  !error "define VERSION (e.g. -DVERSION=1.2.0)"
!endif
!ifndef STAGE
  !error "define STAGE (folder containing aqua-glass.exe, aqua-glass.ico, LICENSE.txt, README.md, CHANGELOG.md)"
!endif
!ifndef OUTDIR
  !define OUTDIR "."
!endif

!define APP "Aqua Glass"
!define EXE "aqua-glass.exe"
!define REGKEY "Software\AquaGlass"
!define UNINST "Software\Microsoft\Windows\CurrentVersion\Uninstall\AquaGlass"
!define RUNKEY "Software\Microsoft\Windows\CurrentVersion\Run"
!define URL "https://github.com/Cricket312/aqua-glass"

!include MUI2.nsh
!include LogicLib.nsh
!include FileFunc.nsh
!include WordFunc.nsh
!include nsDialogs.nsh

Name "${APP}"
OutFile "${OUTDIR}\AquaGlass-Setup-${VERSION}-x64.exe"
InstallDir "$LOCALAPPDATA\Programs\${APP}"
InstallDirRegKey HKCU "${REGKEY}" "InstallDir"
RequestExecutionLevel user
SetCompressor /SOLID lzma
ManifestDPIAware true
ShowInstDetails show
ShowUninstDetails show
BrandingText "${APP} ${VERSION}"

VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "${APP}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "FileDescription" "${APP} Setup"
VIAddVersionKey "LegalCopyright" "MIT License"

Var UpdateMode
Var WaitPid
Var Relaunch
Var PortableDir
Var PortableField
Var RemoveData
Var RemoveBox

!define MUI_ICON "${STAGE}\aqua-glass.ico"
!define MUI_UNICON "${STAGE}\aqua-glass.ico"
!define MUI_ABORTWARNING
!define MUI_WELCOMEPAGE_TEXT "This installs ${APP} ${VERSION} for your Windows account (no administrator rights needed).$\r$\n$\r$\nYour settings, library, equalizer presets, themes and Spotify sign-in are kept. Updates are installed from inside ${APP} later on.$\r$\n$\r$\nIf ${APP} is running, close it first (also from the tray)."
!define MUI_FINISHPAGE_RUN "$INSTDIR\${EXE}"
!define MUI_FINISHPAGE_RUN_TEXT "Start ${APP}"
!define MUI_COMPONENTSPAGE_NODESC

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_LICENSE "${STAGE}\LICENSE.txt"
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_COMPONENTS
Page custom PortablePage PortablePageLeave
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_CONFIRM
UninstPage custom un.DataPage un.DataPageLeave
!insertmacro MUI_UNPAGE_INSTFILES

!insertmacro MUI_LANGUAGE "English"

; ---------------------------------------------------------------------------

Function .onInit
  StrCpy $UpdateMode 0
  StrCpy $Relaunch 0
  ${GetParameters} $R0
  ClearErrors
  ${GetOptions} $R0 "/UPDATE" $R1
  ${IfNot} ${Errors}
    StrCpy $UpdateMode 1
  ${EndIf}
  ClearErrors
  ${GetOptions} $R0 "/RELAUNCH" $R1
  ${IfNot} ${Errors}
    StrCpy $Relaunch 1
  ${EndIf}
  ClearErrors
  ${GetOptions} $R0 "/WAITPID=" $WaitPid
  ClearErrors
  ${GetOptions} $R0 "/PORTABLEDIR=" $PortableDir
  ${If} $PortableDir == ""
  ${AndIf} ${FileExists} "$EXEDIR\portable.txt"
  ${AndIf} ${FileExists} "$EXEDIR\data\settings.toml"
    StrCpy $PortableDir "$EXEDIR"   ; setup started from inside a portable copy
  ${EndIf}

  ; never replace a newer installation with an older one
  ReadRegStr $R2 HKCU "${UNINST}" "DisplayVersion"
  ${If} $R2 != ""
    ${VersionCompare} "${VERSION}" "$R2" $R3
    ${If} $R3 == 2
      ${If} ${Silent}
        SetErrorLevel 3
        Abort
      ${EndIf}
      MessageBox MB_YESNO|MB_ICONEXCLAMATION "${APP} $R2 is installed, which is newer than this setup (${VERSION}).$\r$\n$\r$\nInstall the older version anyway?" IDYES downgrade_confirmed
      SetErrorLevel 3
      Abort
      downgrade_confirmed:
    ${EndIf}
  ${EndIf}

  ; started by Aqua Glass: let it finish exiting (it saves the queue and settings)
  ${If} $WaitPid != ""
    System::Call 'kernel32::OpenProcess(i 0x00100000, i 0, i $WaitPid) p.r0'
    ${If} $0 P<> 0
      System::Call 'kernel32::WaitForSingleObject(p r0, i 60000) i.r1'
      System::Call 'kernel32::CloseHandle(p r0)'
    ${EndIf}
  ${EndIf}
FunctionEnd

; Wait until the installed exe can be replaced (Aqua Glass not running).
Function WaitUnlocked
  StrCpy $R5 0
  ${DoWhile} ${FileExists} "$INSTDIR\${EXE}"
    ClearErrors
    FileOpen $R6 "$INSTDIR\${EXE}" a
    ${IfNot} ${Errors}
      FileClose $R6
      ${Break}
    ${EndIf}
    ${If} ${Silent}
      IntOp $R5 $R5 + 1
      ${If} $R5 > 60
        DetailPrint "Aqua Glass is still running; update not installed."
        SetErrorLevel 4
        Abort
      ${EndIf}
      Sleep 500
    ${Else}
      MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "${APP} is running. Close it (also from the tray icon) and click Retry." IDRETRY retry_unlock
      SetErrorLevel 4
      Abort
      retry_unlock:
    ${EndIf}
  ${Loop}
FunctionEnd

Section "${APP}" SecMain
  SectionIn RO
  SetShellVarContext current
  ClearErrors
  CreateDirectory "$INSTDIR"
  ${If} ${Errors}
    MessageBox MB_ICONSTOP "Cannot write to $INSTDIR. Choose a folder in your user profile (the default is $LOCALAPPDATA\Programs\${APP})." /SD IDOK
    SetErrorLevel 5
    Abort
  ${EndIf}
  SetOutPath "$INSTDIR"
  Call WaitUnlocked

  ; replace the exe atomically: a failed copy never leaves a broken installation
  File "/oname=${EXE}.new" "${STAGE}\${EXE}"
  Delete "$INSTDIR\${EXE}.old"
  ${If} ${FileExists} "$INSTDIR\${EXE}"
    ClearErrors
    Rename "$INSTDIR\${EXE}" "$INSTDIR\${EXE}.old"
    ${If} ${Errors}
      Delete "$INSTDIR\${EXE}.new"
      DetailPrint "Could not replace ${EXE}."
      SetErrorLevel 6
      Abort
    ${EndIf}
  ${EndIf}
  ClearErrors
  Rename "$INSTDIR\${EXE}.new" "$INSTDIR\${EXE}"
  ${If} ${Errors}
    Rename "$INSTDIR\${EXE}.old" "$INSTDIR\${EXE}"
    DetailPrint "Could not install the new ${EXE}; the previous version was restored."
    SetErrorLevel 6
    Abort
  ${EndIf}
  Delete "$INSTDIR\${EXE}.old"

  File "${STAGE}\aqua-glass.ico"
  File "${STAGE}\LICENSE.txt"
  File "${STAGE}\README.md"
  File "${STAGE}\CHANGELOG.md"
  WriteUninstaller "$INSTDIR\uninstall.exe"

  WriteRegStr HKCU "${REGKEY}" "InstallDir" "$INSTDIR"
  WriteRegStr HKCU "${REGKEY}" "Version" "${VERSION}"
  WriteRegStr HKCU "${UNINST}" "DisplayName" "${APP}"
  WriteRegStr HKCU "${UNINST}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINST}" "Publisher" "Aqua Glass"
  WriteRegStr HKCU "${UNINST}" "DisplayIcon" "$INSTDIR\aqua-glass.ico"
  WriteRegStr HKCU "${UNINST}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINST}" "URLInfoAbout" "${URL}"
  WriteRegStr HKCU "${UNINST}" "HelpLink" "${URL}"
  WriteRegStr HKCU "${UNINST}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${UNINST}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNINST}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINST}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  WriteRegDWORD HKCU "${UNINST}" "EstimatedSize" "$0"

  ; installing into a portable copy's own folder: its data is imported, then the
  ; portable marker is retired so the installed app uses %APPDATA% from now on
  ${If} ${FileExists} "$INSTDIR\portable.txt"
    ${If} $PortableDir == ""
      StrCpy $PortableDir "$INSTDIR"
    ${EndIf}
  ${EndIf}
  ${If} $PortableDir != ""
    DetailPrint "Bringing settings over from $PortableDir\data ..."
    ExecWait '"$INSTDIR\${EXE}" --import-portable "$PortableDir"' $0
    ; 0 = copied, 3 = the portable copy had no data: the installed app can use %APPDATA%.
    ; 2 = %APPDATA% already has data (never overwritten), 1 = failed: a portable folder
    ; that is being installed over stays portable, so its own data stays in use.
    ${If} $0 == 0
      DetailPrint "Settings imported (the portable folder is kept as a backup)."
    ${ElseIf} $0 == 3
      DetailPrint "The portable copy had no settings to bring over."
    ${ElseIf} $0 == 2
      DetailPrint "Existing settings in %APPDATA%\AquaGlass kept; nothing was overwritten."
      ${If} $PortableDir != $INSTDIR
      ${AndIfNot} ${Silent}
        MessageBox MB_OK|MB_ICONINFORMATION "Aqua Glass already has settings in %APPDATA%\AquaGlass, and the installed copy will use them. Nothing was overwritten.$\r$\n$\r$\nYour portable copy in$\r$\n$PortableDir$\r$\nand its data are unchanged."
      ${EndIf}
    ${Else}
      DetailPrint "Importing the portable settings failed (code $0); they are still in $PortableDir\data."
    ${EndIf}
    ${If} ${FileExists} "$INSTDIR\portable.txt"
      ${If} $0 == 0
      ${OrIf} $0 == 3
        Rename "$INSTDIR\portable.txt" "$INSTDIR\portable.txt.imported"
      ${Else}
        DetailPrint "This folder stays in portable mode and keeps using $INSTDIR\data."
        ${IfNot} ${Silent}
          MessageBox MB_OK|MB_ICONINFORMATION "Aqua Glass already has settings in %APPDATA%\AquaGlass, so the data in$\r$\n$INSTDIR\data$\r$\nwas not copied over them.$\r$\n$\r$\nThis folder stays in portable mode and keeps using its own data. To switch to the installed data instead, delete portable.txt in this folder."
        ${EndIf}
      ${EndIf}
    ${EndIf}
  ${ElseIf} $UpdateMode == 0
    ExecWait '"$INSTDIR\${EXE}" --repair-autostart'
  ${EndIf}
SectionEnd

Section "Start menu shortcut" SecStart
  ${If} $UpdateMode == 0
    SetShellVarContext current
    CreateShortCut "$SMPROGRAMS\${APP}.lnk" "$INSTDIR\${EXE}" "" "$INSTDIR\aqua-glass.ico" 0
  ${EndIf}
SectionEnd

Section /o "Desktop shortcut" SecDesktop
  ${If} $UpdateMode == 0
    SetShellVarContext current
    CreateShortCut "$DESKTOP\${APP}.lnk" "$INSTDIR\${EXE}" "" "$INSTDIR\aqua-glass.ico" 0
  ${EndIf}
SectionEnd

Function .onInstSuccess
  ${If} $Relaunch == 1
    Exec '"$INSTDIR\${EXE}" --updated'
  ${EndIf}
FunctionEnd

Function .onInstFailed
  ; a failed in-app update still brings the (previous) app back
  ${If} $Relaunch == 1
  ${AndIf} ${FileExists} "$INSTDIR\${EXE}"
    Exec '"$INSTDIR\${EXE}" --update-failed'
  ${EndIf}
FunctionEnd

; ---- "bring over a portable copy" page ----

Function PortablePage
  ${If} $UpdateMode == 1
    Abort
  ${EndIf}
  !insertmacro MUI_HEADER_TEXT "Portable version" "Bring your settings over from a portable copy (optional)."
  nsDialogs::Create 1018
  Pop $0
  ${NSD_CreateLabel} 0 0 100% 50u "If you used the portable ${APP} with a portable.txt file (data kept in a data folder next to the exe), choose that folder to copy your settings, library, history and presets into this installation. The portable copy is left untouched.$\r$\n$\r$\nLeave empty if you didn't use portable mode — zip copies without portable.txt already keep their data where the installed app looks for it."
  Pop $0
  ${NSD_CreateDirRequest} 0 56u 80% 12u "$PortableDir"
  Pop $PortableField
  ${NSD_CreateBrowseButton} 82% 55u 18% 14u "Browse..."
  Pop $0
  ${NSD_OnClick} $0 PortableBrowse
  nsDialogs::Show
FunctionEnd

Function PortableBrowse
  ${NSD_GetText} $PortableField $0
  nsDialogs::SelectFolderDialog "Folder of the portable ${APP} (contains aqua-glass.exe and data)" "$0"
  Pop $0
  ${If} $0 != error
    ${NSD_SetText} $PortableField "$0"
  ${EndIf}
FunctionEnd

Function PortablePageLeave
  ${NSD_GetText} $PortableField $PortableDir
  ${If} $PortableDir != ""
  ${AndIfNot} ${FileExists} "$PortableDir\data\settings.toml"
    MessageBox MB_ICONEXCLAMATION "No portable data found there (expected $PortableDir\data\settings.toml). Choose the folder that contains aqua-glass.exe and its data folder, or leave the field empty."
    Abort
  ${EndIf}
FunctionEnd

; ---------------------------------------------------------------------------
; Uninstaller

Function un.onInit
  StrCpy $RemoveData 0
  ${GetParameters} $R0
  ClearErrors
  ${un.GetOptions} $R0 "/REMOVEDATA" $R1
  ${IfNot} ${Errors}
    StrCpy $RemoveData 1
  ${EndIf}
FunctionEnd

Function un.DataPage
  !insertmacro MUI_HEADER_TEXT "Your data" "Choose whether to keep your settings."
  nsDialogs::Create 1018
  Pop $0
  ${NSD_CreateLabel} 0 0 100% 40u "Your settings, library cache, listening history, equalizer presets, themes and saved sign-ins are kept by default, so reinstalling ${APP} later brings everything back."
  Pop $0
  ${NSD_CreateCheckbox} 0 46u 100% 24u "Also delete my ${APP} data and saved sign-ins (%APPDATA%\AquaGlass, %LOCALAPPDATA%\AquaGlass, Credential Manager)"
  Pop $RemoveBox
  nsDialogs::Show
FunctionEnd

Function un.DataPageLeave
  ${NSD_GetState} $RemoveBox $0
  ${If} $0 == ${BST_CHECKED}
    StrCpy $RemoveData 1
  ${EndIf}
FunctionEnd

Function un.WaitUnlocked
  ${DoWhile} ${FileExists} "$INSTDIR\${EXE}"
    ClearErrors
    FileOpen $R6 "$INSTDIR\${EXE}" a
    ${IfNot} ${Errors}
      FileClose $R6
      ${Break}
    ${EndIf}
    MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "${APP} is running. Close it (also from the tray icon) and click Retry." /SD IDCANCEL IDRETRY un_retry_unlock
    Abort
    un_retry_unlock:
  ${Loop}
FunctionEnd

Section "Uninstall"
  SetShellVarContext current
  Call un.WaitUnlocked
  ${If} $RemoveData == 1
    DetailPrint "Deleting settings, caches and saved sign-ins ..."
    ExecWait '"$INSTDIR\${EXE}" --remove-user-data --confirm' $0
  ${EndIf}
  ; only the files this installer created; the folder is removed only if empty
  Delete "$INSTDIR\${EXE}"
  Delete "$INSTDIR\${EXE}.old"
  Delete "$INSTDIR\${EXE}.new"
  Delete "$INSTDIR\aqua-glass.ico"
  Delete "$INSTDIR\LICENSE.txt"
  Delete "$INSTDIR\README.md"
  Delete "$INSTDIR\CHANGELOG.md"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\${APP}.lnk"
  Delete "$DESKTOP\${APP}.lnk"
  DeleteRegValue HKCU "${RUNKEY}" "AquaGlass"
  DeleteRegKey HKCU "${UNINST}"
  DeleteRegKey HKCU "${REGKEY}"
SectionEnd
