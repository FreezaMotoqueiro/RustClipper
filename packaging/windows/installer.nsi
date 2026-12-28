; Instalador por usuário: não pede administrador.
Unicode true
!include "MUI2.nsh"
!include "x64.nsh"

Name "RustClipper"
OutFile "${OUT}"
InstallDir "$LOCALAPPDATA\Programs\RustClipper"
InstallDirRegKey HKCU "Software\RustClipper" "InstallDir"
RequestExecutionLevel user
SetCompressor /SOLID lzma
VIProductVersion "${FILE_VERSION}"
VIAddVersionKey "ProductName" "RustClipper"
VIAddVersionKey "FileDescription" "RustClipper"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "MIT"

!define MUI_ICON "${ICON}"
!define MUI_UNICON "${ICON}"
!define UNINSTALL "Software\Microsoft\Windows\CurrentVersion\Uninstall\RustClipper"
!define MUI_FINISHPAGE_RUN "$INSTDIR\RustClipper.exe"

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "PortugueseBR"
!insertmacro MUI_LANGUAGE "English"

LangString DESKTOP ${LANG_PORTUGUESEBR} "Atalho na área de trabalho"
LangString DESKTOP ${LANG_ENGLISH} "Desktop shortcut"
LangString NEED64 ${LANG_PORTUGUESEBR} "O RustClipper precisa do Windows de 64 bits."
LangString NEED64 ${LANG_ENGLISH} "RustClipper needs 64-bit Windows."
LangString BUSY ${LANG_PORTUGUESEBR} "O RustClipper ainda está em uso. Feche-o e tente de novo."
LangString BUSY ${LANG_ENGLISH} "RustClipper is still in use. Close it and try again."

; Pede para a versão em uso encerrar (finalizando a gravação), tira o
; executável do nome conhecido, para ninguém abrir o programa durante a troca,
; e espera o último processo terminar.
!macro CloseRunning
    ${If} ${FileExists} "$INSTDIR\RustClipper.exe"
        nsExec::Exec '"$INSTDIR\RustClipper.exe" quit'
        Pop $0
        StrCpy $1 0
        ${Do}
            ${If} ${FileExists} "$INSTDIR\RustClipper.exe"
                Delete "$INSTDIR\RustClipper.exe.old"
                Rename "$INSTDIR\RustClipper.exe" "$INSTDIR\RustClipper.exe.old"
            ${EndIf}
            ${IfNot} ${FileExists} "$INSTDIR\RustClipper.exe"
                ClearErrors
                FileOpen $0 "$INSTDIR\RustClipper.exe.old" a
                ${IfNot} ${Errors}
                    FileClose $0
                    ${ExitDo}
                ${EndIf}
            ${EndIf}
            Sleep 500
            IntOp $1 $1 + 1
            ${If} $1 > 40
                ${IfNot} ${FileExists} "$INSTDIR\RustClipper.exe"
                    Rename "$INSTDIR\RustClipper.exe.old" "$INSTDIR\RustClipper.exe"
                ${EndIf}
                MessageBox MB_OK|MB_ICONEXCLAMATION "$(BUSY)" /SD IDOK
                Abort
            ${EndIf}
        ${Loop}
    ${EndIf}
!macroend

Function .onInit
    ${IfNot} ${RunningX64}
        MessageBox MB_OK|MB_ICONSTOP "$(NEED64)" /SD IDOK
        Abort
    ${EndIf}
FunctionEnd

Section "RustClipper"
    SectionIn RO
    !insertmacro CloseRunning
    ; Remove as bibliotecas da versão anterior para não misturar versões.
    RMDir /r "$INSTDIR\gstreamer-1.0"
    RMDir /r "$INSTDIR\licenses"
    Delete "$INSTDIR\*.dll"
    Delete "$INSTDIR\LICENSE.txt"
    Delete "$INSTDIR\DEPENDENCIAS.txt"
    SetOutPath "$INSTDIR"
    ; Sem esta conferência, a instalação silenciosa ignoraria um arquivo em uso
    ; e deixaria versões misturadas.
    ClearErrors
    File /r /x RustClipper.exe "${STAGE}\*"
    File "${STAGE}\RustClipper.exe"
    ${If} ${Errors}
        MessageBox MB_OK|MB_ICONEXCLAMATION "$(BUSY)" /SD IDOK
        Abort
    ${EndIf}
    Delete "$INSTDIR\RustClipper.exe.old"
    WriteUninstaller "$INSTDIR\Uninstall.exe"
    CreateShortcut "$SMPROGRAMS\RustClipper.lnk" "$INSTDIR\RustClipper.exe"
    WriteRegStr HKCU "Software\RustClipper" "InstallDir" "$INSTDIR"
    WriteRegStr HKCU "${UNINSTALL}" "DisplayName" "RustClipper"
    WriteRegStr HKCU "${UNINSTALL}" "DisplayVersion" "${VERSION}"
    WriteRegStr HKCU "${UNINSTALL}" "DisplayIcon" "$INSTDIR\RustClipper.exe"
    WriteRegStr HKCU "${UNINSTALL}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
    WriteRegStr HKCU "${UNINSTALL}" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
    WriteRegDWORD HKCU "${UNINSTALL}" "NoModify" 1
    WriteRegDWORD HKCU "${UNINSTALL}" "NoRepair" 1
SectionEnd

Section /o "$(DESKTOP)"
    CreateShortcut "$DESKTOP\RustClipper.lnk" "$INSTDIR\RustClipper.exe"
SectionEnd

; Vídeos, configurações e biblioteca do usuário não são apagados.
Section "Uninstall"
    !insertmacro CloseRunning
    RMDir /r "$INSTDIR\gstreamer-1.0"
    Delete "$INSTDIR\*.dll"
    RMDir /r "$INSTDIR\licenses"
    Delete "$INSTDIR\RustClipper.exe"
    Delete "$INSTDIR\RustClipper.exe.old"
    Delete "$INSTDIR\RustClipperUpdater.exe"
    Delete "$INSTDIR\distribution.json"
    Delete "$INSTDIR\Uninstall.exe"
    RMDir "$INSTDIR"
    Delete "$SMPROGRAMS\RustClipper.lnk"
    Delete "$DESKTOP\RustClipper.lnk"
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "RustClipper"
    DeleteRegKey HKCU "${UNINSTALL}"
    DeleteRegKey HKCU "Software\RustClipper"
SectionEnd
