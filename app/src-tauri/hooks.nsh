; Al desinstalar no deben quedar el clic derecho ni el arranque con Windows.
!macro NSIS_HOOK_PREUNINSTALL
  DeleteRegKey HKCU "Software\Classes\*\shell\Tirolina"
  DeleteRegKey HKCU "Software\Classes\Directory\shell\Tirolina"
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Tirolina"
!macroend
