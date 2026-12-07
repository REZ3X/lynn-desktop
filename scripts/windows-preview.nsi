Name "Lynn Desktop Preview"
OutFile "${LYNN_OUTPUT}"
Icon "${LYNN_ICON}"
RequestExecutionLevel user
SilentInstall silent
AutoCloseWindow true
SetCompressor /SOLID lzma

Section
    InitPluginsDir
    SetOutPath "$PLUGINSDIR"
    File /oname=lynn-desktop.exe "${LYNN_EXE}"
    File /oname=WebView2Loader.dll "${WEBVIEW2_LOADER}"

    ClearErrors
    ExecWait '"$PLUGINSDIR\lynn-desktop.exe"' $0
    IfErrors launch_failed
    SetErrorLevel $0
    Goto finished

  launch_failed:
    MessageBox MB_ICONSTOP|MB_OK "Lynn could not start. This preview requires 64-bit Windows and Microsoft Edge WebView2."
    SetErrorLevel 1
  finished:
    SetOutPath "$TEMP"
SectionEnd
