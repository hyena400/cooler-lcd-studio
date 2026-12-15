!define COOLER_PAYLOAD "${__FILEDIR__}\..\src-tauri\target\installer-payload"
!define COOLER_CPU_SCRIPT "${__FILEDIR__}\install-cpu-sensors.ps1"

LangString CoolerRuntimeCopy ${LANG_ENGLISH} "Copying bundled FFmpeg and Python..."
LangString CoolerRuntimeCopy ${LANG_RUSSIAN} "Копирование FFmpeg и Python из установщика..."
LangString CoolerRuntimeCopy ${LANG_SIMPCHINESE} "正在复制内置的 FFmpeg 和 Python..."
LangString CoolerCpuPrompt ${LANG_ENGLISH} "Install Thermi and PawnIO for CPU temperature readings? Windows will ask for administrator approval."
LangString CoolerCpuPrompt ${LANG_RUSSIAN} "Установить Thermi и PawnIO для чтения температуры процессора? Windows запросит права администратора."
LangString CoolerCpuPrompt ${LANG_SIMPCHINESE} "是否安装用于读取 CPU 温度的 Thermi 和 PawnIO？Windows 将请求管理员权限。"
LangString CoolerCpuManual ${LANG_ENGLISH} "Thermi setup did not start. You can run cooler-lcd-runtime\thermi-x64.msi from the installation folder later."
LangString CoolerCpuManual ${LANG_RUSSIAN} "Мастер Thermi не запустился. Его можно открыть позже через cooler-lcd-runtime\thermi-x64.msi в папке приложения."
LangString CoolerCpuManual ${LANG_SIMPCHINESE} "Thermi 安装程序未启动。稍后可从安装目录运行 cooler-lcd-runtime\thermi-x64.msi。"

!macro NSIS_HOOK_PREFINISHPAGE
  !define MUI_FINISHPAGE_SHOWREADME_NOTCHECKED
!macroend

!macro NSIS_HOOK_PREINSTALL
  ${If} $PassiveMode = 1
  ${OrIf} ${Silent}
    StrCpy $NoShortcutMode 1
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTINSTALL
  StrCpy $0 "en"
  ${If} $LANGUAGE == ${LANG_RUSSIAN}
    StrCpy $0 "ru"
  ${ElseIf} $LANGUAGE == ${LANG_SIMPCHINESE}
    StrCpy $0 "zh-CN"
  ${EndIf}
  FileOpen $1 "$INSTDIR\installer-language.txt" w
  FileWrite $1 "$0"
  FileClose $1

  DetailPrint "$(CoolerRuntimeCopy)"
  SetOutPath "$INSTDIR\cooler-lcd-runtime"
  File /r "${COOLER_PAYLOAD}\ffmpeg"
  File /r "${COOLER_PAYLOAD}\python"
  File "${COOLER_PAYLOAD}\thermi-x64.msi"
  File "${COOLER_PAYLOAD}\PawnIO_setup.exe"
  File "${COOLER_CPU_SCRIPT}"
  SetOutPath "$INSTDIR"

  ${IfNot} ${Silent}
  ${AndIf} $PassiveMode != 1
    ReadRegStr $0 HKLM "SYSTEM\CurrentControlSet\Services\PawnIO" "ImagePath"
    ${IfNot} ${FileExists} "$PROGRAMFILES64\thermi\thermi-cli.exe"
    ${OrIf} $0 == ""
      MessageBox MB_YESNO|MB_ICONQUESTION "$(CoolerCpuPrompt)" /SD IDNO IDNO cooler_skip_thermi
      ClearErrors
      ${DisableX64FSRedirection}
      ExecShell "open" "$WINDIR\System32\WindowsPowerShell\v1.0\powershell.exe" '-NoProfile -NonInteractive -WindowStyle Hidden -ExecutionPolicy Bypass -File "$INSTDIR\cooler-lcd-runtime\install-cpu-sensors.ps1" -FailureMessage "$(CoolerCpuManual)"'
      ${EnableX64FSRedirection}
      ${If} ${Errors}
        MessageBox MB_OK|MB_ICONEXCLAMATION "$(CoolerCpuManual)"
      ${EndIf}
      cooler_skip_thermi:
    ${EndIf}
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  Delete "$INSTDIR\installer-language.txt"
  RMDir /r "$INSTDIR\cooler-lcd-runtime"
  RMDir "$INSTDIR"
!macroend
