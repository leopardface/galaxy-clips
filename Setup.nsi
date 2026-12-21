Unicode True
!include "FileFunc.nsh"
RequestExecutionLevel user
Name "Galaxy Clips 3.0.1 Beta"
OutFile "GalaxyClips-Rust-Setup.exe"
InstallDir "$LOCALAPPDATA\Programs\GalaxyClips-Rust"
Icon "Assets\galaxy.ico"
SetCompressor /SOLID lzma
ShowInstDetails show
Page instfiles
Section
 SetOutPath "$INSTDIR"
 File "Runtime.ps1"
 File "GalaxyClipsRust.exe"
 File "README.md"
 File "LICENSE"
 File /r "Assets"
 DetailPrint "Checking runtime (327 MB on first installation)"
 nsExec::ExecToLog '"$SYSDIR\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "$INSTDIR\Runtime.ps1"'
 Pop $0
 StrCmp $0 "0" installed
 MessageBox MB_OK|MB_ICONSTOP "Installation failed. See the details above or $INSTDIR\setup-error.txt."
 SetErrorLevel 1
 Abort
 installed:
 SetOutPath "$INSTDIR\Runtime\bin\64bit"
 CreateShortCut "$DESKTOP\Galaxy Clips Rust.lnk" "$OUTDIR\GalaxyClipsRust.exe" "" "$INSTDIR\Assets\galaxy.ico"
 CreateShortCut "$SMPROGRAMS\Galaxy Clips Rust.lnk" "$OUTDIR\GalaxyClipsRust.exe" "" "$INSTDIR\Assets\galaxy.ico"
 WriteUninstaller "$INSTDIR\Uninstall.exe"
 WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\GalaxyClipsRust" "DisplayName" "Galaxy Clips 3.0.1 Beta"
 WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\GalaxyClipsRust" "UninstallString" '"$INSTDIR\Uninstall.exe"'
 Delete "$INSTDIR\GalaxyClipsRust.exe"
 Delete "$INSTDIR\setup-error.txt"
 DetailPrint "Ready. Open Galaxy Clips Rust from the desktop."
 ${GetParameters} $0
 ClearErrors
 ${GetOptions} $0 "/GALAXYUPDATE" $1
 IfErrors done
 Exec '"$INSTDIR\Runtime\bin\64bit\GalaxyClipsRust.exe"'
 SetAutoClose true
 done:
SectionEnd
Section "Uninstall"
 DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "GalaxyClipsRust"
 Delete "$DESKTOP\Galaxy Clips Rust.lnk"
 Delete "$SMPROGRAMS\Galaxy Clips Rust.lnk"
 DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\GalaxyClipsRust"
 RMDir /r "$INSTDIR\Runtime"
 RMDir /r "$INSTDIR\Assets"
 Delete "$INSTDIR\Runtime.ps1"
 Delete "$INSTDIR\README.md"
 Delete "$INSTDIR\LICENSE"
 Delete "$INSTDIR\Uninstall.exe"
 RMDir "$INSTDIR"
SectionEnd
