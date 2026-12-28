; Instalador por usuário: não pede administrador. Montado por package.sh.
;   -DVERSION -DFILE_VERSION -DSTAGE -DOUT -DICON -DIMAGES -DFILES
;   -DSIGN=script   assina também o desinstalador
Unicode true
ManifestDPIAware true
!include "MUI2.nsh"
!include "nsDialogs.nsh"
!include "x64.nsh"
!include "${FILES}"

!define PUBLISHER "FreezaMotoqueiro"
!define SITE "https://github.com/FreezaMotoqueiro/RustClipper"
!define UNINSTALL "Software\Microsoft\Windows\CurrentVersion\Uninstall\RustClipper"
!define RUN "Software\Microsoft\Windows\CurrentVersion\Run"

Name "RustClipper"
Caption "$(CAPTION)"
BrandingText "RustClipper ${VERSION}"
OutFile "${OUT}"
InstallDir "$LOCALAPPDATA\Programs\RustClipper"
InstallDirRegKey HKCU "Software\RustClipper" "InstallDir"
RequestExecutionLevel user
SetCompressor /SOLID lzma
VIProductVersion "${FILE_VERSION}"
VIAddVersionKey "ProductName" "RustClipper"
VIAddVersionKey "FileDescription" "RustClipper"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "CompanyName" "${PUBLISHER}"
VIAddVersionKey "LegalCopyright" "MIT"
!ifdef SIGN
    !uninstfinalize '"${SIGN}" "%1"' = 0
!endif

!define MUI_ICON "${ICON}"
!define MUI_UNICON "${ICON}"
!define MUI_WELCOMEFINISHPAGE_BITMAP "${IMAGES}/welcome.bmp"
!define MUI_WELCOMEFINISHPAGE_BITMAP_STRETCH AspectFitHeight
!define MUI_UNWELCOMEFINISHPAGE_BITMAP "${IMAGES}/welcome.bmp"
!define MUI_HEADERIMAGE
!define MUI_HEADERIMAGE_RIGHT
!define MUI_HEADERIMAGE_BITMAP "${IMAGES}/header.bmp"
!define MUI_HEADERIMAGE_BITMAP_STRETCH AspectFitHeight
!define MUI_HEADERIMAGE_UNBITMAP "${IMAGES}/header.bmp"
!define MUI_HEADERIMAGE_UNBITMAP_STRETCH AspectFitHeight

Var Existing    ; 1 quando já há uma instalação em $INSTDIR
Var WantMenu
Var WantDesktop
Var WantStartup
Var Field

!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipIfExisting
!define MUI_WELCOMEPAGE_TITLE "$(WELCOME_TITLE)"
!define MUI_WELCOMEPAGE_TEXT "$(WELCOME_TEXT)"
!insertmacro MUI_PAGE_WELCOME
Page custom ExistingShow ExistingLeave
Page custom OptionsShow OptionsLeave
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_RUN "$INSTDIR\RustClipper.exe"
!define MUI_FINISHPAGE_RUN_TEXT "$(OPEN)"
!insertmacro MUI_PAGE_FINISH
!define MUI_UNCONFIRMPAGE_TEXT_TOP "$(UNINSTALL_TEXT)"
!define MUI_PAGE_CUSTOMFUNCTION_LEAVE un.AskRecording
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
; O NSIS escolhe pelo idioma do Windows. O primeiro vale para os demais idiomas.
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "PortugueseBR"

!macro Text ID EN PT
    LangString ${ID} ${LANG_ENGLISH} "${EN}"
    LangString ${ID} ${LANG_PORTUGUESEBR} "${PT}"
!macroend
!insertmacro Text CAPTION "RustClipper Setup" "Instalador do RustClipper"
!insertmacro Text WELCOME_TITLE "Welcome to RustClipper" "Boas-vindas ao RustClipper"
!insertmacro Text WELCOME_TEXT \
    "Record your screen and save the best moments after they happen.$\r$\n$\r$\nEverything RustClipper needs is included, and no administrator password is required.$\r$\n$\r$\nClick Next to continue." \
    "Grave sua tela e salve os melhores momentos depois que eles acontecem.$\r$\n$\r$\nTudo o que o RustClipper precisa vai junto, e não é preciso senha de administrador.$\r$\n$\r$\nClique em Próximo para continuar."
!insertmacro Text OPTIONS_TITLE "Options" "Opções"
!insertmacro Text OPTIONS_TEXT "The defaults suit most people." "O que já está marcado serve para a maioria das pessoas."
!insertmacro Text START_MENU "Start menu shortcut" "Atalho no menu Iniciar"
!insertmacro Text DESKTOP "Desktop shortcut" "Atalho na área de trabalho"
!insertmacro Text STARTUP "Start with Windows, so that replay is always ready" "Iniciar com o Windows, para o replay estar sempre pronto"
!insertmacro Text FOLDER "Install in:" "Instalar em:"
!insertmacro Text BROWSE "Browse..." "Procurar..."
!insertmacro Text OPEN "Open RustClipper" "Abrir o RustClipper"
!insertmacro Text EXISTING_TITLE "RustClipper is already installed" "O RustClipper já está instalado"
!insertmacro Text EXISTING_TEXT \
    "Your videos, settings and shortcuts are kept. To leave everything as it is, click Cancel." \
    "Seus vídeos, configurações e atalhos são mantidos. Para deixar tudo como está, clique em Cancelar."
!insertmacro Text REPAIR "Repair version" "Reparar a versão"
!insertmacro Text UPDATE "Replace version" "Trocar a versão"
!insertmacro Text BY "with" "pela"
!insertmacro Text REMOVE "Uninstall RustClipper" "Desinstalar o RustClipper"
!insertmacro Text NEED64 "RustClipper needs 64-bit Windows." "O RustClipper precisa do Windows de 64 bits."
!insertmacro Text BUSY "RustClipper is still in use. Close it and try again." "O RustClipper ainda está em uso. Feche-o e tente de novo."
!insertmacro Text RECORDING \
    "RustClipper is recording. Finish and save the recording now?" \
    "O RustClipper está gravando. Finalizar e salvar a gravação agora?"
!insertmacro Text UNINSTALL_TEXT \
    "RustClipper will be removed from this computer. Your videos, settings and library are kept." \
    "O RustClipper será removido deste computador. Seus vídeos, configurações e biblioteca são mantidos."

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

; Uma gravação só é encerrada com consentimento. No modo silencioso, quem chama
; já perguntou (o atualizador espera a gravação terminar).
!macro AskRecording
    ${If} ${FileExists} "$INSTDIR\RustClipper.exe"
        nsExec::Exec '"$INSTDIR\RustClipper.exe" status --recording'
        Pop $0
        ${If} $0 == 0
        ${AndIf} ${Cmd} `MessageBox MB_YESNO|MB_ICONQUESTION "$(RECORDING)" /SD IDYES IDNO`
            Abort
        ${EndIf}
    ${EndIf}
!macroend
Function un.AskRecording
    !insertmacro AskRecording
FunctionEnd

Function .onInit
    ${IfNot} ${RunningX64}
        MessageBox MB_OK|MB_ICONSTOP "$(NEED64)" /SD IDOK
        Abort
    ${EndIf}
    StrCpy $Existing 0
    ${If} ${FileExists} "$INSTDIR\RustClipper.exe"
    ${OrIf} ${FileExists} "$INSTDIR\Uninstall.exe"
        StrCpy $Existing 1
    ${EndIf}
    StrCpy $WantMenu 1
    StrCpy $WantDesktop 0
    ; Iniciar com o Windows é uma escolha de quem vê a tela de opções.
    StrCpy $WantStartup 0
    ${IfNot} ${Silent}
        StrCpy $WantStartup 1
        StrCpy $WantDesktop 1
    ${EndIf}
FunctionEnd

Function SkipIfExisting
    ${If} $Existing = 1
        Abort
    ${EndIf}
FunctionEnd

Function ExistingShow
    ${If} $Existing = 0
        Abort
    ${EndIf}
    !insertmacro MUI_HEADER_TEXT "$(EXISTING_TITLE)" "$INSTDIR"
    nsDialogs::Create 1018
    Pop $0
    ReadRegStr $1 HKCU "${UNINSTALL}" "DisplayVersion"
    ${If} $1 == "${VERSION}"
        StrCpy $2 "$(REPAIR) ${VERSION}"
    ${Else}
        StrCpy $2 "$(UPDATE) $1 $(BY) ${VERSION}"
    ${EndIf}
    ${NSD_CreateLabel} 0 0 100% 24u "$(EXISTING_TEXT)"
    Pop $0
    ${NSD_CreateRadioButton} 0 34u 100% 14u "$2"
    Pop $0
    ${NSD_Check} $0
    ${NSD_SetFocus} $0
    ${NSD_CreateRadioButton} 0 52u 100% 14u "$(REMOVE)"
    Pop $Field
    nsDialogs::Show
FunctionEnd

Function ExistingLeave
    ${NSD_GetState} $Field $0
    ${If} $0 = ${BST_CHECKED}
        Exec '"$INSTDIR\Uninstall.exe"'
        Quit
    ${EndIf}
    !insertmacro AskRecording
FunctionEnd

; Enquanto a página está aberta, a variável guarda a caixa; ao sair, o estado.
!macro Option Y TEXT VARIABLE
    ${NSD_CreateCheckbox} 0 ${Y}u 100% 14u "${TEXT}"
    Pop $0
    ${NSD_SetState} $0 ${VARIABLE}
    StrCpy ${VARIABLE} $0
!macroend
!macro OptionState VARIABLE
    ${NSD_GetState} ${VARIABLE} $1
    StrCpy ${VARIABLE} $1
!macroend
Function OptionsShow
    ${If} $Existing = 1
        Abort
    ${EndIf}
    !insertmacro MUI_HEADER_TEXT "$(OPTIONS_TITLE)" "$(OPTIONS_TEXT)"
    nsDialogs::Create 1018
    Pop $0
    !insertmacro Option 0 "$(START_MENU)" $WantMenu
    !insertmacro Option 18 "$(DESKTOP)" $WantDesktop
    !insertmacro Option 36 "$(STARTUP)" $WantStartup
    ${NSD_CreateLabel} 0 66u 100% 10u "$(FOLDER)"
    Pop $0
    ${NSD_CreateDirRequest} 0 78u 76% 13u "$INSTDIR"
    Pop $Field
    ${NSD_CreateBrowseButton} 78% 77u 22% 15u "$(BROWSE)"
    Pop $0
    ${NSD_OnClick} $0 Browse
    GetDlgItem $0 $HWNDPARENT 1
    SendMessage $0 ${WM_SETTEXT} 0 "STR:$(^InstallBtn)"
    nsDialogs::Show
FunctionEnd

Function Browse
    ${NSD_GetText} $Field $0
    nsDialogs::SelectFolderDialog "$(FOLDER)" "$0"
    Pop $0
    ${If} $0 != error
        ${NSD_SetText} $Field "$0"
    ${EndIf}
FunctionEnd

Function OptionsLeave
    ${NSD_GetText} $Field $0
    ; Sempre uma pasta só do programa, para nunca misturar com outros arquivos.
    ${IfNot} ${FileExists} "$0\RustClipper.exe"
        StrCpy $1 $0 1 -1
        ${If} $1 == "\"
            StrCpy $0 $0 -1
        ${EndIf}
        StrCpy $1 $0 "" -12
        ${If} $1 != "\RustClipper"
            StrCpy $0 "$0\RustClipper"
        ${EndIf}
    ${EndIf}
    StrCpy $INSTDIR $0
    !insertmacro OptionState $WantMenu
    !insertmacro OptionState $WantDesktop
    !insertmacro OptionState $WantStartup
FunctionEnd

Section "RustClipper" Main
    ${If} ${FileExists} "$INSTDIR\RustClipper.exe"
        StrCpy $R0 1
    ${Else}
        StrCpy $R0 $Existing
    ${EndIf}
    !insertmacro CloseRunning
    ${If} $R0 = 1
        ; Remove as bibliotecas da versão anterior para não misturar versões.
        RMDir /r "$INSTDIR\gstreamer-1.0"
        RMDir /r "$INSTDIR\licenses"
        Delete "$INSTDIR\*.dll"
    ${EndIf}
    SetOutPath "$INSTDIR"
    ; Sem esta conferência, a instalação silenciosa ignoraria um arquivo em uso
    ; e deixaria versões misturadas.
    ClearErrors
    File /r /x RustClipper.exe "${STAGE}/*"
    File "${STAGE}/RustClipper.exe"
    ${If} ${Errors}
        MessageBox MB_OK|MB_ICONEXCLAMATION "$(BUSY)" /SD IDOK
        Abort
    ${EndIf}
    Delete "$INSTDIR\RustClipper.exe.old"
    WriteUninstaller "$INSTDIR\Uninstall.exe"
    ; Uma atualização mantém os atalhos que existem, sem recriar os apagados.
    ${If} $Existing = 1
        StrCpy $WantMenu 0
        StrCpy $WantDesktop 0
        StrCpy $WantStartup 0
        ${If} ${FileExists} "$SMPROGRAMS\RustClipper.lnk"
            StrCpy $WantMenu 1
        ${EndIf}
        ${If} ${FileExists} "$DESKTOP\RustClipper.lnk"
            StrCpy $WantDesktop 1
        ${EndIf}
    ${EndIf}
    ${If} $WantMenu = 1
        CreateShortcut "$SMPROGRAMS\RustClipper.lnk" "$INSTDIR\RustClipper.exe"
    ${EndIf}
    ${If} $WantDesktop = 1
        CreateShortcut "$DESKTOP\RustClipper.lnk" "$INSTDIR\RustClipper.exe"
    ${EndIf}
    ${If} $WantStartup = 1
        ; Igual ao que o programa grava em Configurações > Inicialização.
        WriteRegStr HKCU "${RUN}" "RustClipper" '"$INSTDIR\RustClipper.exe" daemon --autostart'
    ${EndIf}
    WriteRegStr HKCU "Software\RustClipper" "InstallDir" "$INSTDIR"
    WriteRegStr HKCU "${UNINSTALL}" "DisplayName" "RustClipper"
    WriteRegStr HKCU "${UNINSTALL}" "DisplayVersion" "${VERSION}"
    WriteRegStr HKCU "${UNINSTALL}" "DisplayIcon" "$INSTDIR\RustClipper.exe"
    WriteRegStr HKCU "${UNINSTALL}" "Publisher" "${PUBLISHER}"
    WriteRegStr HKCU "${UNINSTALL}" "URLInfoAbout" "${SITE}"
    WriteRegStr HKCU "${UNINSTALL}" "HelpLink" "${SITE}/issues"
    WriteRegStr HKCU "${UNINSTALL}" "InstallLocation" "$INSTDIR"
    WriteRegStr HKCU "${UNINSTALL}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
    WriteRegStr HKCU "${UNINSTALL}" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
    SectionGetSize ${Main} $0
    WriteRegDWORD HKCU "${UNINSTALL}" "EstimatedSize" "$0"
    WriteRegDWORD HKCU "${UNINSTALL}" "NoModify" 1
    WriteRegDWORD HKCU "${UNINSTALL}" "NoRepair" 1
SectionEnd

; Só o que o instalador criou. Vídeos, configurações e biblioteca ficam.
Section "Uninstall"
    !insertmacro CloseRunning
    !insertmacro RemoveFiles
    Delete "$INSTDIR\RustClipper.exe.old"
    Delete "$INSTDIR\Uninstall.exe"
    RMDir "$INSTDIR"
    Delete "$SMPROGRAMS\RustClipper.lnk"
    Delete "$DESKTOP\RustClipper.lnk"
    DeleteRegValue HKCU "${RUN}" "RustClipper"
    DeleteRegKey HKCU "${UNINSTALL}"
    DeleteRegKey HKCU "Software\RustClipper"
SectionEnd
