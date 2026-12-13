Unicode true
RequestExecutionLevel user
SetCompressor zlib

!include "MUI2.nsh"
!include "LogicLib.nsh"
!include "Sections.nsh"
!include "WinMessages.nsh"
!include "x64.nsh"

!define APP_NAME "Windows NightLight Widget"
!define APP_EXE "WindowsNightLightWidget.exe"
; Conserva la identidad del instalador para actualizar instalaciones anteriores.
!define APP_ID "LuzNocturna"
!define RUN_KEY "Software\Microsoft\Windows\CurrentVersion\Run"
!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${APP_ID}"

Name "${APP_NAME}"
OutFile "${OUTPUT_FILE}"
InstallDir "$LOCALAPPDATA\Programs\WindowsNightLightWidget"
InstallDirRegKey HKCU "${UNINSTALL_KEY}" "InstallLocation"
VIProductVersion "${APP_VERSION}.0"

Var PreviousInstall

!define MUI_ICON "..\assets\luz-nocturna.ico"
!define MUI_UNICON "..\assets\luz-nocturna.ico"
!define MUI_ABORTWARNING
!define MUI_FINISHPAGE_RUN "$INSTDIR\${APP_EXE}"
!define MUI_FINISHPAGE_RUN_TEXT "Abrir ${APP_NAME}"
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "Spanish"
VIAddVersionKey /LANG=${LANG_SPANISH} "ProductName" "${APP_NAME}"
VIAddVersionKey /LANG=${LANG_SPANISH} "FileDescription" "Instalador de ${APP_NAME}"
VIAddVersionKey /LANG=${LANG_SPANISH} "FileVersion" "${APP_VERSION}"
VIAddVersionKey /LANG=${LANG_SPANISH} "LegalCopyright" ""

; Cierra la instancia de la bandeja y espera su salida antes de tocar los archivos.
!macro CloseRunningApp
    FindWindow $0 "LuzNocturna.Tray"
    ${If} $0 != 0
        SendMessage $0 ${WM_CLOSE} 0 0 /TIMEOUT=2000
        StrCpy $1 50
        ${DoWhile} $1 > 0
            Sleep 100
            FindWindow $0 "LuzNocturna.Tray"
            IntOp $1 $1 - 1
            ${If} $0 == 0
                ${ExitDo}
            ${EndIf}
        ${Loop}
        ${If} $0 != 0
            MessageBox MB_OK|MB_ICONEXCLAMATION "Cierra ${APP_NAME} desde la bandeja y vuelve a intentarlo." /SD IDOK
            SetErrorLevel 1
            Abort
        ${EndIf}
    ${EndIf}
!macroend

Section "${APP_NAME} (obligatorio)" SecApp
    SectionIn RO
    !insertmacro CloseRunningApp
    ClearErrors
    SetOutPath "$INSTDIR"
    File /oname=${APP_EXE} "${APP_BINARY}"
    File "..\TERCEROS.txt"
    WriteUninstaller "$INSTDIR\Desinstalar.exe"
    CreateShortCut "$SMPROGRAMS\${APP_NAME}.lnk" "$INSTDIR\${APP_EXE}"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayName" "${APP_NAME}"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayVersion" "${APP_VERSION}"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayIcon" "$INSTDIR\${APP_EXE}"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "UninstallString" '$\"$INSTDIR\Desinstalar.exe$\"'
    WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoModify" 1
    WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoRepair" 1
    ${If} ${Errors}
        MessageBox MB_OK|MB_ICONSTOP "No se pudo completar la instalación de ${APP_NAME}." /SD IDOK
        SetErrorLevel 1
        Abort
    ${EndIf}
SectionEnd

Section "Iniciar con Windows" SecStartup
SectionEnd

!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
    !insertmacro MUI_DESCRIPTION_TEXT ${SecApp} "Instala el control de intensidad en esta cuenta."
    !insertmacro MUI_DESCRIPTION_TEXT ${SecStartup} "Abre el widget en la bandeja al iniciar sesión."
!insertmacro MUI_FUNCTION_DESCRIPTION_END

; Usa la instalación del usuario actual y conserva la selección de inicio al actualizar.
Function .onInit
    ${IfNot} ${RunningX64}
        MessageBox MB_OK|MB_ICONSTOP "${APP_NAME} requiere Windows de 64 bits." /SD IDOK
        SetErrorLevel 1
        Abort
    ${EndIf}
    SetShellVarContext current
    ReadRegStr $PreviousInstall HKCU "${UNINSTALL_KEY}" "InstallLocation"
    ${If} $PreviousInstall != ""
        ReadRegStr $1 HKCU "${RUN_KEY}" "${APP_ID}"
        ${If} $1 == ""
            !insertmacro UnselectSection ${SecStartup}
        ${EndIf}
    ${EndIf}
FunctionEnd

; Actualiza el inicio automático y retira los nombres antiguos en una instalación migrada.
Function .onInstSuccess
    ${If} ${SectionIsSelected} ${SecStartup}
        ClearErrors
        WriteRegStr HKCU "${RUN_KEY}" "${APP_ID}" '$\"$INSTDIR\${APP_EXE}$\" --startup'
        ${If} ${Errors}
            MessageBox MB_OK|MB_ICONEXCLAMATION "No se pudo registrar el inicio automático." /SD IDOK
            SetErrorLevel 1
            Return
        ${EndIf}
    ${Else}
        DeleteRegValue HKCU "${RUN_KEY}" "${APP_ID}"
    ${EndIf}
    ${If} $PreviousInstall == $INSTDIR
        ${If} ${FileExists} "$INSTDIR\LuzNocturna.exe"
            Delete "$INSTDIR\LuzNocturna.exe"
            Delete "$SMPROGRAMS\Luz nocturna.lnk"
        ${EndIf}
    ${EndIf}
FunctionEnd

Section "Uninstall"
    SetShellVarContext current
    !insertmacro CloseRunningApp
    ClearErrors
    Delete "$INSTDIR\${APP_EXE}"
    ${If} ${Errors}
        MessageBox MB_OK|MB_ICONSTOP "No se pudo eliminar ${APP_EXE}." /SD IDOK
        SetErrorLevel 1
        Abort
    ${EndIf}
    DeleteRegValue HKCU "${RUN_KEY}" "${APP_ID}"
    DeleteRegKey HKCU "${UNINSTALL_KEY}"
    Delete "$SMPROGRAMS\${APP_NAME}.lnk"
    Delete "$INSTDIR\TERCEROS.txt"
    Delete "$INSTDIR\Desinstalar.exe"
    RMDir "$INSTDIR"
SectionEnd
