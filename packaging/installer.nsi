Unicode true
RequestExecutionLevel user
!ifndef ARCH
 !define ARCH "x64"
!endif
!if "${ARCH}" == "x86"
 !define PRODUCT "Veloce (x86)"
!else if "${ARCH}" == "x64"
 !define PRODUCT "Veloce"
!else
 !error "Unsupported Windows architecture"
!endif
Name "${PRODUCT}"
OutFile "${OUTPUT}"
InstallDir "$LOCALAPPDATA\Programs\${PRODUCT}"
InstallDirRegKey HKCU "Software\${PRODUCT}" ""
SetCompressor /SOLID lzma
Icon "${ICON}"
UninstallIcon "${ICON}"
!include "MUI2.nsh"
!define MUI_ABORTWARNING
!insertmacro MUI_PAGE_WELCOME
; Components page: the desktop shortcut is a checkbox the user can
; clear; the shortcut is created only when it stays checked.
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_RUN "$INSTDIR\Veloce.exe"
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "Farsi"
LangString DesktopShortcut ${LANG_ENGLISH} "Create desktop shortcut"
LangString DesktopShortcut ${LANG_FARSI} "ساخت میانبر روی دسکتاپ"
!if "${ARCH}" == "x64"
 !include "x64.nsh"
 Function .onInit
  ${IfNot} ${RunningX64}
   MessageBox MB_ICONSTOP "Please use the Veloce x86 installer on 32-bit Windows." /SD IDOK
   SetErrorLevel 1
   Abort
  ${EndIf}
 FunctionEnd
!endif
Section "${PRODUCT}"
 SectionIn RO
 SetShellVarContext current
 SetOutPath "$INSTDIR"
 File /r "${STAGE}\*"
 WriteUninstaller "$INSTDIR\Uninstall.exe"
 CreateShortcut "$SMPROGRAMS\${PRODUCT}.lnk" "$INSTDIR\Veloce.exe"
 WriteRegStr HKCU "Software\${PRODUCT}" "" "$INSTDIR"
 WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\${PRODUCT}" "DisplayName" "${PRODUCT}"
 WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\${PRODUCT}" "DisplayVersion" "${VERSION}"
 WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\${PRODUCT}" "Publisher" "Hossein Pira"
 WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\${PRODUCT}" "UninstallString" '$\"$INSTDIR\Uninstall.exe$\"'
 WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\${PRODUCT}" "DisplayIcon" "$INSTDIR\Veloce.exe"
SectionEnd
Section "$(DesktopShortcut)"
 SetShellVarContext current
 CreateShortcut "$DESKTOP\${PRODUCT}.lnk" "$INSTDIR\Veloce.exe"
SectionEnd
Section "Uninstall"
 SetShellVarContext current
 Delete "$SMPROGRAMS\${PRODUCT}.lnk"
 Delete "$DESKTOP\${PRODUCT}.lnk"
 DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\${PRODUCT}"
 DeleteRegKey HKCU "Software\${PRODUCT}"
 Delete "$INSTDIR\Veloce.exe"
 Delete "$INSTDIR\WebView2Loader.dll"
 Delete "$INSTDIR\resources\hiddify-core.dll"
 Delete "$INSTDIR\resources\libcronet.dll"
 Delete "$INSTDIR\resources\aether.exe"
 Delete "$INSTDIR\resources\aether-licenses\*.txt"
 RMDir "$INSTDIR\resources\aether-licenses"
 Delete "$INSTDIR\resources\geo\*.srs"
 RMDir "$INSTDIR\resources\geo"
 ; Bundled Tor daemon + lyrebird and the Psiphon core tree: these
 ; were left behind by older uninstallers, which also kept the
 ; resources and install folders from being removed.
 RMDir /r "$INSTDIR\resources\tor"
 RMDir /r "$INSTDIR\resources\pt"
 RMDir "$INSTDIR\resources"
 Delete "$INSTDIR\licenses\*.txt"
 RMDir "$INSTDIR\licenses"
 Delete "$INSTDIR\LICENSE"
 Delete "$INSTDIR\Uninstall.exe"
 RMDir "$INSTDIR"
SectionEnd
