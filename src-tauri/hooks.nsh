!include "${TAURIDIR}\installer\pages.nsh"

; Core Temp's licence doesn't allow copies of it inside other installers, so Windows' own package manager
; fetches it from its author and checks it.
!macro CORE_TEMP_FOLDER
  SetRegView 64
  ReadRegStr $R0 HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\{086D343F-8E78-4AFC-81AC-D6D414AFD8AC}_is1" "InstallLocation"
  ${If} $R0 == ""
    SetRegView 32
    ReadRegStr $R0 HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\{086D343F-8E78-4AFC-81AC-D6D414AFD8AC}_is1" "InstallLocation"
  ${EndIf}
  SetRegView lastused
!macroend

; The app updates itself with /UPDATE. It ran as administrator, so opening it from here doesn't ask again.
!macro NSIS_HOOK_POSTINSTALL
  Push $R0
  ${If} $UpdateMode = 1
    Exec '"$INSTDIR\${MAINBINARYNAME}.exe"'
    Goto core_temp_done
  ${EndIf}
  !insertmacro CORE_TEMP_FOLDER
  ${If} $R0 == ""
    MessageBox MB_YESNO|MB_ICONQUESTION "Ultimate Toolset reads the CPU temperature with Core Temp, a free program by Arthur Liberman.$\r$\n$\r$\nSet it up now? It is downloaded from alcpu.com and runs out of sight. With Yes you accept its licence: alcpu.com/CoreTemp/terms.html" /SD IDNO IDNO core_temp_done
    DetailPrint "Setting up Core Temp from alcpu.com..."
    ExecWait '"$SYSDIR\cmd.exe" /c winget install --id ALCPU.CoreTemp --exact --source winget --silent --accept-package-agreements --accept-source-agreements'
    !insertmacro CORE_TEMP_FOLDER
    ${If} $R0 == ""
      MessageBox MB_OK|MB_ICONINFORMATION "Core Temp wasn't installed. Everything else works without it. You can get it later from alcpu.com." /SD IDOK
    ${EndIf}
  ${EndIf}
  core_temp_done:
  Pop $R0
!macroend

; The task that starts the app with Windows must not outlive the app.
!macro NSIS_HOOK_PREUNINSTALL
  ${If} $UpdateMode <> 1
    nsExec::Exec '"$SYSDIR\schtasks.exe" /Delete /TN "Ultimate Toolset" /F'
    Pop $R0
  ${EndIf}
!macroend
