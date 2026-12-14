!define COOLER_RUNTIME_SCRIPT "${__FILEDIR__}\install-runtime.ps1"

LangString CoolerRuntimeInstalling ${LANG_ENGLISH} "Installing video, AI and sensor components..."
LangString CoolerRuntimeInstalling ${LANG_RUSSIAN} "Установка компонентов видео, ИИ и датчиков..."
LangString CoolerRuntimeInstalling ${LANG_SIMPCHINESE} "正在安装视频、AI 和传感器组件..."
LangString CoolerRuntimeIncomplete ${LANG_ENGLISH} "Some components could not be installed. See the installation details. Run setup again with an internet connection and approve the Windows prompt for CPU sensors."
LangString CoolerRuntimeIncomplete ${LANG_RUSSIAN} "Не удалось установить некоторые компоненты. Подробности есть в журнале установки. Запустите установщик снова с интернетом и подтвердите запрос Windows для датчиков CPU."
LangString CoolerRuntimeIncomplete ${LANG_SIMPCHINESE} "部分组件安装失败。请查看安装详情，联网后重新运行安装程序，并确认 CPU 传感器的 Windows 提示。"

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

  DetailPrint "$(CoolerRuntimeInstalling)"
  InitPluginsDir
  File /oname=$PLUGINSDIR\cooler-install-runtime.ps1 "${COOLER_RUNTIME_SCRIPT}"
  nsExec::ExecToLog '"$SYSDIR\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "$PLUGINSDIR\cooler-install-runtime.ps1" -InstallDir "$INSTDIR"'
  Pop $0
  ${If} $0 != "0"
    MessageBox MB_OK|MB_ICONEXCLAMATION "$(CoolerRuntimeIncomplete)" /SD IDOK
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  Delete "$INSTDIR\installer-language.txt"
  RMDir /r "$INSTDIR\cooler-lcd-runtime"
  RMDir "$INSTDIR"
!macroend
