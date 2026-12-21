; Exo Launcher — Windows installer (NSIS). Exo's own screens: black page, white
; ink, Inter, the Exo mark; one Install screen, progress, then Launch Exo. Only
; NSIS's bundled nsDialogs and System plugins; /S (the in-app updater) shows none.
!ifndef PRODUCT_VERSION
  !searchparse /file "..\VERSION" "" PRODUCT_VERSION
!endif
!ifndef PRODUCT_LABEL
  !define PRODUCT_LABEL "${PRODUCT_VERSION}"
!endif
!ifndef PAYLOAD_DIR
  !error "PAYLOAD_DIR required"
!endif
!ifndef OUTFILE
  !define OUTFILE "ExoLauncher-Setup.exe"
!endif
!ifndef ICON
  !define ICON "..\ExoLauncher\Assets\ExoLauncher.ico"
!endif

; The build records every extracted file, including the web UI and native DLLs.
!system 'powershell.exe -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "${__FILEDIR__}\installer\New-PayloadManifest.ps1" -PayloadRoot "${PAYLOAD_DIR}" -Version "${PRODUCT_VERSION}"' = 0

!define PRODUCT_NAME "Exo Launcher"
!ifndef PRODUCT_META_NAME
  !define PRODUCT_META_NAME "${PRODUCT_NAME}"
!endif
; Every Exo app names the family as its publisher (InstalledAppsEntry.cs keeps the same values); the copyright is its owner's.
!define PRODUCT_PUBLISHER "Exo"
!define PRODUCT_COPYRIGHT "Erix (UhhErix)"
!define PRODUCT_WEB "https://getexo.app/launcher"
!define PRODUCT_HELP "https://getexo.app/help"
!define ROOT "$InstallRoot"
!define APP_ID "ImAvgErix.ExoLauncher"
!ifdef EXO_TEST_SHELL_ROOT
  !define START_MENU "${EXO_TEST_SHELL_ROOT}\Start"
  !define DESKTOP "${EXO_TEST_SHELL_ROOT}\Desktop"
  !define SHELL_REG "Software\ExoLauncherTest"
!else
  !define START_MENU "$SMPROGRAMS"
  !define DESKTOP "$DESKTOP"
  !define SHELL_REG "Software\Microsoft\Windows\CurrentVersion"
!endif
!define PRODUCT_DIR_REGKEY "${SHELL_REG}\App Paths\$RegName.exe"
!define PRODUCT_UNINST_KEY "${SHELL_REG}\Uninstall\$RegName"

Unicode true
ManifestDPIAware true
ManifestLongPathAware true
ManifestSupportedOS Win10
RequestExecutionLevel user
SetCompressor /SOLID lzma
SetCompressorDictSize 64
CRCCheck on
XPStyle on

Name "${PRODUCT_NAME}"
Caption "${PRODUCT_NAME} Setup"
UninstallCaption "Uninstall ${PRODUCT_NAME}"
OutFile "${OUTFILE}"

ShowInstDetails nevershow
ShowUnInstDetails nevershow
; Progress moves on to the finish screen by itself; a failure stays on screen.
AutoCloseWindow true
BrandingText " "
Icon "${ICON}"
UninstallIcon "${ICON}"

!include "nsDialogs.nsh"
!include "LogicLib.nsh"
!include "FileFunc.nsh"
!include "x64.nsh"
!include "WinMessages.nsh"

; Colors (ui/src/tokens.css): ink, muted, faint, bad, the page (pure black), and the hairlines: --exo-line and
; --exo-float-line (white at 7% and 5.5%) as they land on black, since a static control has no alpha. COLORREF is 0xBBGGRR.
!define INK "FFFFFF"
!define MUTED "B4B4B4"
!define FAINT "9A9A9A"
!define BAD "FF5C5C"
!define PAGE "000000"
!define HAIRLINE "121212"
!define LINE_SOFT "0E0E0E"
!define STATIC_STYLE 0x50000000 ; WS_CHILD | WS_VISIBLE
!define TEXT_STYLE 0x50000080   ; ... | SS_NOPREFIX
!define WM_NEXT 0x408           ; NSIS: WM_NOTIFY_OUTER_NEXT

Var S          ; the Windows scale in percent, snapped to one the pictures exist for
Var Caption    ; the window's own name, drawn in Exo's title band
Var Title      ; the screen's big line: Exo's name, or the question it asks
Var Subtitle
Var FontTitle
Var FontBody
Var FontButton
Var FontSmall
Var FontClose
Var BmpMark
Var BmpButton
Var BmpButtonHover
Var BmpOn
Var BmpOff
Var Band       ; the title band: dragging it moves the window
Var Close      ; the band's ×
Var Button     ; the white capsule
Var ButtonText
Var Link       ; the quiet text action under it
Var Hover      ; "button", "link", "close" or ""
Var Options    ; options shown: 0 or 1
Var OptLine
Var OptLabel
Var OptSwitch
Var OptPath
Var DesktopLink ; desktop shortcut: "" leaves it as it is (silent), "0" or "1"
Var Updating   ; an Exo app is already installed here
Var Status     ; the line under the progress bar
Var Failed     ; an interactive install that did not finish: its reason is in $R6
Var StatusFile ; /STATUSFILE=: where each step is written for Exo's setup window (ExoSetup.exe)
Var InstallRoot
Var Transaction
Var LockName
Var RegName
Var LinkName
Var PromotionId
Var ManagedRoot
Var NoLaunch   ; /NOLAUNCH: a silent install that leaves Launch Exo to the setup window

Page custom WelcomeShow WelcomeLeave
Page instfiles "" InstShow
Page custom FinishShow FinishLeave
UninstPage custom un.ConfirmShow un.ConfirmLeave
UninstPage instfiles "" un.InstShow

VIProductVersion "${PRODUCT_VERSION}.0"
VIAddVersionKey /LANG=1033 "ProductName" "${PRODUCT_META_NAME}"
VIAddVersionKey /LANG=1033 "CompanyName" "${PRODUCT_PUBLISHER}"
VIAddVersionKey /LANG=1033 "FileDescription" "${PRODUCT_NAME} Setup"
VIAddVersionKey /LANG=1033 "FileVersion" "${PRODUCT_VERSION}"
VIAddVersionKey /LANG=1033 "ProductVersion" "${PRODUCT_VERSION}"
VIAddVersionKey /LANG=1033 "InternalName" "ExoLauncher-Setup"
VIAddVersionKey /LANG=1033 "OriginalFilename" "ExoLauncher-Setup.exe"
VIAddVersionKey /LANG=1033 "InstallLockProtocol" "owned"
VIAddVersionKey /LANG=1033 "LegalCopyright" "Copyright (c) 2026 ${PRODUCT_COPYRIGHT}"

; Layout is in 100% pixels on a 460 x 472 window; Px scales one value to this screen.
!define Px "!insertmacro Px"
!macro Px OUT VALUE
  IntOp ${OUT} ${VALUE} * $S
  IntOp ${OUT} ${OUT} / 100
!macroend

!macro Pictures SCALE
  File "/oname=$PLUGINSDIR\mark.bmp" "${__FILEDIR__}\installer\ui\mark-${SCALE}.bmp"
  File "/oname=$PLUGINSDIR\button.bmp" "${__FILEDIR__}\installer\ui\button-${SCALE}.bmp"
  File "/oname=$PLUGINSDIR\button-hover.bmp" "${__FILEDIR__}\installer\ui\button-hover-${SCALE}.bmp"
  File "/oname=$PLUGINSDIR\switch-on.bmp" "${__FILEDIR__}\installer\ui\switch-on-${SCALE}.bmp"
  File "/oname=$PLUGINSDIR\switch-off.bmp" "${__FILEDIR__}\installer\ui\switch-off-${SCALE}.bmp"
!macroend

!macro Font OUT SIZE WEIGHT FACE
  ${Px} $1 ${SIZE}
  IntOp $1 0 - $1
  System::Call 'gdi32::CreateFontW(i r1, i 0, i 0, i 0, i ${WEIGHT}, i 0, i 0, i 0, i 1, i 0, i 0, i 5, i 0, w "${FACE}") p .s'
  Pop ${OUT}
!macroend

!macro Bitmap OUT NAME
  System::Call 'user32::LoadImageW(p 0, w "$PLUGINSDIR\${NAME}.bmp", i 0, i 0, i 0, i 0x10) p .s'
  Pop ${OUT}
!macroend

; A static on the current screen ($0). Clickable ones go through nsDialogs (Ctl).
!macro Static OUT STYLE X Y W H
  ${Px} $1 ${X}
  ${Px} $2 ${Y}
  ${Px} $3 ${W}
  ${Px} $4 ${H}
  System::Call 'user32::CreateWindowExW(i 0, w "STATIC", p 0, i ${STYLE}, i r1, i r2, i r3, i r4, p r0, p 0, p 0, p 0) p .s'
  Pop ${OUT}
!macroend

!macro Ctl OUT STYLE X Y W H TEXT
  ${Px} $1 ${X}
  ${Px} $2 ${Y}
  ${Px} $3 ${W}
  ${Px} $4 ${H}
  nsDialogs::CreateControl STATIC ${STYLE} 0 $1 $2 $3 $4 "${TEXT}"
  Pop ${OUT}
!macroend

!macro SetText HWND TEXT
  SendMessage ${HWND} ${WM_SETTEXT} 0 "STR:${TEXT}"
!macroend

!macro Look HWND FONT FG
  SendMessage ${HWND} ${WM_SETFONT} ${FONT} 1
  SetCtlColors ${HWND} ${FG} ${PAGE}
!macroend

; The same screens build the installer and the uninstaller.
!macro ExoScreens UN

Function ${UN}ExoGuiInit
  System::Call 'user32::GetDpiForWindow(p $HWNDPARENT) i .r0'
  ${If} $0 < 96
    StrCpy $0 96
  ${EndIf}
  IntOp $0 $0 * 100
  IntOp $0 $0 / 96
  InitPluginsDir
  ${If} $0 < 113
    StrCpy $S 100
    !insertmacro Pictures 100
  ${ElseIf} $0 < 138
    StrCpy $S 125
    !insertmacro Pictures 125
  ${ElseIf} $0 < 163
    StrCpy $S 150
    !insertmacro Pictures 150
  ${ElseIf} $0 < 188
    StrCpy $S 175
    !insertmacro Pictures 175
  ${ElseIf} $0 < 225
    StrCpy $S 200
    !insertmacro Pictures 200
  ${ElseIf} $0 < 275
    StrCpy $S 250
    !insertmacro Pictures 250
  ${Else}
    StrCpy $S 300
    !insertmacro Pictures 300
  ${EndIf}
  ; Exo Launcher Sans, private to setup: GDI names its instances "Exo Launcher Sans <weight>".
  File "/oname=$PLUGINSDIR\ExoLauncherSans.ttf" "${__FILEDIR__}\..\native-ui\crates\exo-kit\assets\fonts\ExoLauncherSans-Variable.ttf"
  System::Call 'gdi32::AddFontResourceExW(w "$PLUGINSDIR\ExoLauncherSans.ttf", i 0x10, p 0)'
  !insertmacro Font $FontTitle 26 600 "Exo Launcher Sans SemiBold"
  !insertmacro Font $FontButton 13 600 "Exo Launcher Sans SemiBold"
  !insertmacro Font $FontBody 13 400 "Exo Launcher Sans"
  !insertmacro Font $FontSmall 12 400 "Exo Launcher Sans"
  !insertmacro Font $FontClose 16 400 "Exo Launcher Sans"
  !insertmacro Bitmap $BmpMark mark
  !insertmacro Bitmap $BmpButton button
  !insertmacro Bitmap $BmpButtonHover button-hover
  !insertmacro Bitmap $BmpOn switch-on
  !insertmacro Bitmap $BmpOff switch-off

  ; No Windows frame: hide every stock control (buttons, branding, header);
  ; Enter and Esc still reach the hidden Next and Cancel.
  StrCpy $1 0
  hide_next:
    System::Call 'user32::FindWindowExW(p $HWNDPARENT, p r1, p 0, p 0) p .r1'
    StrCmp $1 0 hidden
    ShowWindow $1 ${SW_HIDE}
    Goto hide_next
  hidden:

  ; A borderless window (Exo draws its own title band) with Windows 11's
  ; rounded corners and a hairline, centered on the work area.
  System::Call 'user32::GetWindowLongW(p $HWNDPARENT, i -16) i .r1'
  IntOp $1 $1 & 0xFF30FFFF
  IntOp $1 $1 | 0x80020000
  System::Call 'user32::SetWindowLongW(p $HWNDPARENT, i -16, i r1)'
  System::Call 'user32::GetWindowLongW(p $HWNDPARENT, i -20) i .r1'
  IntOp $1 $1 & 0xFFFFFCFE
  System::Call 'user32::SetWindowLongW(p $HWNDPARENT, i -20, i r1)'
  ${Px} $5 460
  ${Px} $6 472
  System::Call '*(i, i, i, i) p .r0'
  System::Call 'user32::SystemParametersInfoW(i 0x30, i 0, p r0, i 0)'
  System::Call '*$0(i .r1, i .r2, i .r3, i .r4)'
  System::Free $0
  IntOp $3 $3 - $1
  IntOp $3 $3 - $5
  IntOp $3 $3 / 2
  IntOp $3 $3 + $1
  IntOp $4 $4 - $2
  IntOp $4 $4 - $6
  IntOp $4 $4 / 2
  IntOp $4 $4 + $2
  System::Call 'user32::SetWindowPos(p $HWNDPARENT, p 0, i r3, i r4, i r5, i r6, i 0x34)'
  System::Call 'dwmapi::DwmSetWindowAttribute(p $HWNDPARENT, i 33, *i 2, i 4)'
  System::Call 'dwmapi::DwmSetWindowAttribute(p $HWNDPARENT, i 34, *i 0x1F1F1F, i 4)'
  SetCtlColors $HWNDPARENT ${INK} ${PAGE}
  ; Every screen fills the window.
  GetDlgItem $0 $HWNDPARENT 1018
  System::Call 'user32::SetWindowPos(p r0, p 0, i 0, i 0, i r5, i r6, i 0x14)'
FunctionEnd

Function ${UN}ExoGuiEnd
  System::Call 'gdi32::RemoveFontResourceExW(w "$PLUGINSDIR\ExoLauncherSans.ttf", i 0x10, p 0)'
FunctionEnd

; NSIS shows its Back and Next again on every page.
Function ${UN}ExoHideFrame
  GetDlgItem $0 $HWNDPARENT 1
  ShowWindow $0 ${SW_HIDE}
  GetDlgItem $0 $HWNDPARENT 2
  ShowWindow $0 ${SW_HIDE}
  GetDlgItem $0 $HWNDPARENT 3
  ShowWindow $0 ${SW_HIDE}
FunctionEnd

; What every screen shares, on screen $0: the title band, the mark, the name
; and a subtitle (text in $5).
Function ${UN}ExoChrome
  SetCtlColors $0 ${INK} ${PAGE}
  !insertmacro Static $Band ${TEXT_STYLE}|${SS_CENTERIMAGE}|${SS_NOTIFY} 14 0 400 32
  !insertmacro Look $Band $FontSmall ${FAINT}
  !insertmacro SetText $Band "$Caption"
  !insertmacro Static $1 ${STATIC_STYLE} 0 31 460 1
  IntOp $2 $S / 100
  ${Px} $3 31
  ${Px} $4 460
  System::Call 'user32::SetWindowPos(p r1, p 0, i 0, i r3, i r4, i r2, i 0x14)'
  SetCtlColors $1 ${LINE_SOFT} ${LINE_SOFT}
  !insertmacro Static $1 ${STATIC_STYLE}|${SS_BITMAP} 194 80 72 72
  SendMessage $1 ${STM_SETIMAGE} ${IMAGE_BITMAP} $BmpMark
  !insertmacro Static $1 ${TEXT_STYLE}|${SS_CENTER} 0 170 460 38
  !insertmacro Look $1 $FontTitle ${INK}
  !insertmacro SetText $1 "$Title"
  !insertmacro Static $Subtitle ${TEXT_STYLE}|${SS_CENTER} 0 210 460 22
  !insertmacro Look $Subtitle $FontBody ${MUTED}
  !insertmacro SetText $Subtitle "$5"
FunctionEnd

; A screen with actions: $5 subtitle, $6 the capsule's label, $7 the link's ("" for none).
Function ${UN}ExoPage
  nsDialogs::Create 1018
  Pop $0
  Call ${UN}ExoChrome
  !insertmacro Ctl $Close ${TEXT_STYLE}|${SS_CENTER}|${SS_CENTERIMAGE}|${SS_NOTIFY} 420 0 40 31 "×"
  !insertmacro Look $Close $FontClose ${MUTED}
  !insertmacro Ctl $Button ${STATIC_STYLE}|${WS_CLIPSIBLINGS}|${SS_BITMAP}|${SS_NOTIFY} 114 268 232 44 ""
  SendMessage $Button ${STM_SETIMAGE} ${IMAGE_BITMAP} $BmpButton
  ; The label sits on the capsule's flat middle, filled the same white.
  !insertmacro Ctl $ButtonText ${TEXT_STYLE}|${SS_CENTER}|${SS_CENTERIMAGE}|${SS_NOTIFY} 136 272 188 36 "$6"
  SendMessage $ButtonText ${WM_SETFONT} $FontButton 1
  SetCtlColors $ButtonText 0A0A0A ${INK}
  System::Call 'user32::SetWindowPos(p $ButtonText, p 0, i 0, i 0, i 0, i 0, i 0x13)'
  StrCpy $Link ""
  ${If} $7 != ""
    !insertmacro Ctl $Link ${TEXT_STYLE}|${SS_CENTER}|${SS_CENTERIMAGE}|${SS_NOTIFY} 160 324 140 24 "$7"
    !insertmacro Look $Link $FontBody ${MUTED}
  ${EndIf}
  StrCpy $Hover ""
FunctionEnd

; Every 30 ms on a screen with actions: hover (the capsule turns white, the
; link and × white; DESIGN.md › Controls) and dragging the title band.
Function ${UN}ExoHover
  System::Call 'user32::GetCursorPos(*l .r1)'
  System::Call 'user32::WindowFromPoint(l r1) p .r1'
  System::Call 'user32::GetAsyncKeyState(i 1) i .r2'
  IntOp $2 $2 & 0x8000
  ${If} $1 == $Band
  ${AndIf} $2 != 0
    System::Call 'user32::ReleaseCapture()'
    SendMessage $HWNDPARENT 0xA1 2 0
    Return
  ${EndIf}
  StrCpy $2 ""
  ${If} $1 == $Button
  ${OrIf} $1 == $ButtonText
    StrCpy $2 button
  ${ElseIf} $1 == $Link
    StrCpy $2 link
  ${ElseIf} $1 == $Close
    StrCpy $2 close
  ${EndIf}
  StrCmp $2 $Hover done
  ${If} $Hover == button
    SendMessage $Button ${STM_SETIMAGE} ${IMAGE_BITMAP} $BmpButton
    SetCtlColors $ButtonText 0A0A0A ${INK}
  ${ElseIf} $Hover == link
    SetCtlColors $Link ${MUTED} ${PAGE}
  ${ElseIf} $Hover == close
    SetCtlColors $Close ${MUTED} ${PAGE}
  ${EndIf}
  ${If} $2 == button
    SendMessage $Button ${STM_SETIMAGE} ${IMAGE_BITMAP} $BmpButtonHover
    SetCtlColors $ButtonText 0A0A0A E8E8E8
  ${ElseIf} $2 == link
    SetCtlColors $Link ${INK} ${PAGE}
  ${ElseIf} $2 == close
    SetCtlColors $Close ${INK} ${PAGE}
  ${EndIf}
  System::Call 'user32::InvalidateRect(p $ButtonText, p 0, i 1)'
  System::Call 'user32::InvalidateRect(p $Link, p 0, i 1)'
  System::Call 'user32::InvalidateRect(p $Close, p 0, i 1)'
  StrCpy $Hover $2
  done:
FunctionEnd

Function ${UN}ExoNext
  Pop $0
  SendMessage $HWNDPARENT ${WM_NEXT} 1 0
FunctionEnd

Function ${UN}ExoCancel
  Pop $0
  SendMessage $HWNDPARENT ${WM_CLOSE} 0 0
FunctionEnd

; The progress screen restyles NSIS's own page: a thin white bar and one status line.
Function ${UN}ExoProgress
  Call ${UN}ExoHideFrame
  FindWindow $0 "#32770" "" $HWNDPARENT
  ; NSIS sizes this page from its own template: fill the window, hide its controls.
  ${Px} $1 460
  ${Px} $2 472
  System::Call 'user32::SetWindowPos(p r0, p 0, i 0, i 0, i r1, i r2, i 0x14)'
  StrCpy $1 0
  hide_next:
    System::Call 'user32::FindWindowExW(p r0, p r1, p 0, p 0) p .r1'
    StrCmp $1 0 hidden
    ShowWindow $1 ${SW_HIDE}
    Goto hide_next
  hidden:
  Call ${UN}ExoChrome
  GetDlgItem $5 $0 1004
  System::Call 'uxtheme::SetWindowTheme(p r5, w "", w "")'
  System::Call 'user32::SetWindowLongW(p r5, i -20, i 0)'
  System::Call 'user32::SetWindowLongW(p r5, i -16, i 0x50000001)'
  ${Px} $1 90
  ${Px} $2 284
  ${Px} $3 280
  ${Px} $4 4
  System::Call 'user32::SetWindowPos(p r5, p 0, i r1, i r2, i r3, i r4, i 0x34)'
  ShowWindow $5 ${SW_SHOW}
  SendMessage $5 0x409 0 0xE4EDF2
  SendMessage $5 0x2001 0 0x2C2C2C
  IntOp $3 $3 + 1
  IntOp $6 $4 + 1
  System::Call 'gdi32::CreateRoundRectRgn(i 0, i 0, i r3, i r6, i r4, i r4) p .r1'
  System::Call 'user32::SetWindowRgn(p r5, p r1, i 1)'
  !insertmacro Static $Status ${TEXT_STYLE}|${SS_CENTER} 50 302 360 20
  !insertmacro Look $Status $FontSmall ${FAINT}
FunctionEnd

!macroend
!insertmacro ExoScreens ""
!insertmacro ExoScreens "un."

!macro Status TEXT
  !insertmacro SetText $Status "${TEXT}"
  ; Exo's setup window runs this silently and shows each step from this file.
  ${If} $StatusFile != ""
    FileOpen $R4 "$StatusFile" a
    FileSeek $R4 0 END
    FileWrite $R4 "${TEXT}$\r$\n"
    FileClose $R4
  ${EndIf}
!macroend

!macro ResolveInstallIdentity FAIL
  InitPluginsDir
  File /oname=$PLUGINSDIR\Install-Lock.ps1 "${__FILEDIR__}\installer\Install-Lock.ps1"
  ; Avoid an ending separator escaping the closing quote in the PowerShell command line.
  StrCpy $1 "${ROOT}" 2 -2
  StrCmp $1 ":\" ${FAIL}
  StrCpy $1 "${ROOT}" 1 -1
  StrCmp $1 "\" 0 +2
    StrCpy $InstallRoot $InstallRoot -1
  nsExec::ExecToStack 'powershell.exe -NoProfile -NonInteractive -WindowStyle Hidden -ExecutionPolicy Bypass -File "$PLUGINSDIR\Install-Lock.ps1" -LockRoot "${ROOT}"'
  Pop $2
  Pop $LockName
  StrCmp $2 0 0 ${FAIL}
  StrCpy $RegName "ExoLauncher"
  StrCpy $LinkName "Exo Launcher"
  ${If} $LockName != "Local\ExoLauncher.Installing"
    StrCpy $1 $LockName "" -16
    StrCpy $RegName "ExoLauncher.$1"
    StrCpy $LinkName "Exo Launcher ($1)"
  ${EndIf}
!macroend

!macro UseFixtureRegistry FAIL
!ifdef EXO_TEST_SHELL_ROOT
  System::Call 'advapi32::RegLoadAppKeyW(w "${EXO_TEST_SHELL_ROOT}\registry.hiv", *p .r1, i 0xf003f, i 0, i 0) i .r2'
  StrCmp $2 "0" 0 ${FAIL}
  System::Call 'advapi32::RegOverridePredefKey(p 0x80000001, p r1) i .r2'
  System::Call 'advapi32::RegCloseKey(p r1)'
  StrCmp $2 "0" 0 ${FAIL}
!endif
!macroend

!macro CheckInstallMarker YES NO
  System::Call 'kernel32::GetFileAttributes(t "${ROOT}") i .r0'
  IntOp $0 $0 & 0x410
  IntCmp $0 0x10 0 ${NO} ${NO}
  System::Call 'kernel32::GetFileAttributes(t "$INSTDIR") i .r0'
  IntOp $0 $0 & 0x410
  IntCmp $0 0x10 0 ${NO} ${NO}
  System::Call 'kernel32::GetFileAttributes(t "${ROOT}\VERSION") i .r0'
  IntOp $0 $0 & 0x410
  IntCmp $0 0 0 ${NO} ${NO}
  System::Call 'kernel32::GetFileAttributes(t "$INSTDIR\ExoLauncher.exe") i .r0'
  IntOp $0 $0 & 0x410
  IntCmp $0 0 ${YES} ${NO} ${NO}
!macroend

Function .onInit
  ${IfNot} ${RunningX64}
    MessageBox MB_OK|MB_ICONSTOP "${PRODUCT_NAME} requires 64-bit Windows."
    Abort
  ${EndIf}
  !insertmacro UseFixtureRegistry bad_install_root
  SetRegView 64
  ${GetParameters} $0
  ClearErrors
  ${GetOptions} $0 "/ROOT=" $InstallRoot
  IfErrors 0 have_install_root
!ifdef EXO_TEST_ROOT
    StrCpy $InstallRoot "${EXO_TEST_ROOT}"
!else
    ReadEnvStr $InstallRoot "LOCALAPPDATA"
    StrCmp $InstallRoot "" 0 +2
      StrCpy $InstallRoot "$LOCALAPPDATA"
    StrCpy $InstallRoot "$InstallRoot\ExoLauncher"
!endif
  have_install_root:
  StrCmp $InstallRoot "" bad_install_root
  System::Call 'kernel32::GetFullPathName(t "$InstallRoot", i ${NSIS_MAX_STRLEN}, t .r1, p 0) i .r2'
  IntCmp $2 0 bad_install_root 0 0
  IntCmp $2 ${NSIS_MAX_STRLEN} bad_install_root 0 bad_install_root
  StrCpy $InstallRoot $1
  !insertmacro ResolveInstallIdentity bad_install_root
!ifdef EXO_TEST_ROOT
  StrCmpS $InstallRoot "${EXO_TEST_ROOT}" 0 bad_install_root
!endif
  StrCpy $INSTDIR "${ROOT}\app"
  ClearErrors
  ${GetOptions} $0 "/STATUSFILE=" $StatusFile
  IfErrors 0 +2
    StrCpy $StatusFile ""
  ClearErrors
  ${GetOptions} $0 "/DESKTOP=" $1
  IfErrors +2 0
    StrCpy $DesktopLink $1
  ClearErrors
  ${GetOptions} $0 "/NOLAUNCH" $1
  IfErrors +2 0
    StrCpy $NoLaunch 1
  Return
  bad_install_root:
    MessageBox MB_OK|MB_ICONSTOP "Setup could not resolve the Exo installation folder." /SD IDOK
    SetErrorLevel 1
    Abort
FunctionEnd

Function .onGUIInit
  StrCpy $Caption "${PRODUCT_NAME} Setup"
  StrCpy $Title "${PRODUCT_NAME}"
  Call ExoGuiInit
FunctionEnd

Function .onGUIEnd
  Call ExoGuiEnd
FunctionEnd

Function WelcomeShow
  Call ExoHideFrame
  StrCpy $Updating 0
  IfFileExists "$INSTDIR\ExoLauncher.exe" 0 +2
    StrCpy $Updating 1
  StrCpy $0 "${PRODUCT_LABEL}" 5
  ${If} $0 == "Beta "
    StrCpy $5 "${PRODUCT_LABEL}"
  ${Else}
    StrCpy $5 "Version ${PRODUCT_LABEL}"
  ${EndIf}
  StrCpy $6 "Install"
  StrCmp $Updating 1 0 +2
    StrCpy $6 "Update"
  StrCpy $7 "Options"
  Call ExoPage
  ${NSD_OnClick} $Close ExoCancel
  ${NSD_OnClick} $Button ExoNext
  ${NSD_OnClick} $ButtonText ExoNext
  ${NSD_OnClick} $Link ToggleOptions

  ; Options: a desktop shortcut, and where Exo lives (fixed, so updates find it).
  !insertmacro Ctl $OptLine ${STATIC_STYLE} 80 364 300 1 ""
  IntOp $4 $S / 100
  ${Px} $1 80
  ${Px} $2 364
  ${Px} $3 300
  System::Call 'user32::SetWindowPos(p $OptLine, p 0, i r1, i r2, i r3, i r4, i 0x14)'
  SetCtlColors $OptLine ${HAIRLINE} ${HAIRLINE}
  !insertmacro Ctl $OptLabel ${TEXT_STYLE}|${SS_CENTERIMAGE}|${SS_NOTIFY} 80 377 220 24 "Desktop shortcut"
  !insertmacro Look $OptLabel $FontBody ${INK}
  !insertmacro Ctl $OptSwitch ${STATIC_STYLE}|${SS_BITMAP}|${SS_NOTIFY} 344 379 36 20 ""
  ${If} $DesktopLink == ""
    StrCpy $DesktopLink 0
    IfFileExists "${DESKTOP}\$LinkName.lnk" 0 +2
      StrCpy $DesktopLink 1
  ${EndIf}
  Call ShowSwitch
  ${NSD_OnClick} $OptLabel ToggleDesktop
  ${NSD_OnClick} $OptSwitch ToggleDesktop
  !insertmacro Ctl $OptPath ${TEXT_STYLE}|${SS_PATHELLIPSIS} 80 414 300 18 "$INSTDIR"
  !insertmacro Look $OptPath $FontSmall ${FAINT}
  StrCpy $Options 1
  Push 0
  Call ToggleOptions

  ${NSD_CreateTimer} ExoHover 30
  nsDialogs::Show
FunctionEnd

Function WelcomeLeave
  ${NSD_KillTimer} ExoHover
FunctionEnd

Function ToggleOptions
  Pop $0
  IntOp $Options $Options ^ 1
  ${If} $Options == 1
    StrCpy $0 ${SW_SHOW}
  ${Else}
    StrCpy $0 ${SW_HIDE}
  ${EndIf}
  ShowWindow $OptLine $0
  ShowWindow $OptLabel $0
  ShowWindow $OptSwitch $0
  ShowWindow $OptPath $0
FunctionEnd

Function ToggleDesktop
  Pop $0
  IntOp $DesktopLink $DesktopLink ^ 1
  Call ShowSwitch
FunctionEnd

Function ShowSwitch
  ${If} $DesktopLink == 1
    SendMessage $OptSwitch ${STM_SETIMAGE} ${IMAGE_BITMAP} $BmpOn
  ${Else}
    SendMessage $OptSwitch ${STM_SETIMAGE} ${IMAGE_BITMAP} $BmpOff
  ${EndIf}
FunctionEnd

Function InstShow
  ${If} $Updating == 1
    StrCpy $5 "Updating to ${PRODUCT_LABEL}"
  ${Else}
    StrCpy $5 "Installing ${PRODUCT_LABEL}"
  ${EndIf}
  Call ExoProgress
FunctionEnd

; The last screen: Launch Exo, or why it did not install (in Bad) and Close.
Function FinishShow
  Call ExoHideFrame
  ${If} $Failed == 1
    StrCpy $5 "Not installed"
    StrCmp $Updating 1 0 +2
      StrCpy $5 "Not updated"
    StrCpy $6 "Close"
    StrCpy $7 ""
  ${Else}
    StrCpy $5 "Installed"
    StrCmp $Updating 1 0 +2
      StrCpy $5 "Updated to ${PRODUCT_LABEL}"
    StrCpy $6 "Launch Exo"
    StrCpy $7 "Close"
  ${EndIf}
  Call ExoPage
  ${NSD_OnClick} $Close ExoNext
  ${If} $Failed == 1
    ${NSD_OnClick} $Button ExoNext
    ${NSD_OnClick} $ButtonText ExoNext
    !insertmacro Ctl $1 ${TEXT_STYLE}|${SS_CENTER}|${SS_EDITCONTROL} 50 328 360 80 "$R6"
    !insertmacro Look $1 $FontSmall ${BAD}
  ${Else}
    ${NSD_OnClick} $Button LaunchExo
    ${NSD_OnClick} $ButtonText LaunchExo
    ${NSD_OnClick} $Link ExoNext
  ${EndIf}
  ${NSD_CreateTimer} ExoHover 30
  nsDialogs::Show
FunctionEnd

Function FinishLeave
  ${NSD_KillTimer} ExoHover
FunctionEnd

Function LaunchExo
  ; Through the launcher, as every shortcut is: it finishes an interrupted swap first and counts starts that
  ; never reach a usable UI.
  Exec '"${ROOT}\Exo.exe"'
  Call ExoNext
FunctionEnd

; A new shortcut gets Exo's app ID (System.AppUserModel.ID), so a taskbar pin and the running window are one button.
; Windows keys a pin to a shortcut's ID, so a shortcut that already exists is never rewritten: changing its ID would
; drop the user's pin.
; Stack: the shortcut's path. IShellLinkW, then IPersistFile (Load 5, Save 6) and IPropertyStore (SetValue 6, Commit 7).
Function SetLinkAppId
  Exch $0
  Push $1
  Push $2
  Push $3
  Push $4
  Push $5
  Push $6
  Push $9
  System::Call 'ole32::CoCreateInstance(g "{00021401-0000-0000-C000-000000000046}", p 0, i 1, g "{000214F9-0000-0000-C000-000000000046}", *p .r1) i .r9'
  ${If} $9 = 0
    System::Call '$1->0(g "{0000010B-0000-0000-C000-000000000046}", *p .r2) i .r9'
    ${If} $9 = 0
      System::Call '$2->5(w r0, i 2) i .r9'
      ${If} $9 = 0
        System::Call '$1->0(g "{886D8EEB-8CF2-4446-8D02-CDBA1DBDCF99}", *p .r3) i .r9'
        ${If} $9 = 0
          System::Call '*(g "{9F4C2855-9F79-4B39-A8D0-E1D42DE1D5F3}", i 5) p .r4'
          System::Call '*(&w${NSIS_MAX_STRLEN} "${APP_ID}") p .r5'
          System::Call '*(&i2 31, &i2 0, &i2 0, &i2 0, p r5, p 0) p .r6'
          System::Call '$3->6(p r4, p r6) i .r9'
          ${If} $9 = 0
            System::Call '$3->7() i .r9'
            System::Call '$2->6(p 0, i 1) i .r9'
          ${EndIf}
          System::Free $6
          System::Free $5
          System::Free $4
          System::Call '$3->2()'
        ${EndIf}
      ${EndIf}
      System::Call '$2->2()'
    ${EndIf}
    System::Call '$1->2()'
  ${EndIf}
  Pop $9
  Pop $6
  Pop $5
  Pop $4
  Pop $3
  Pop $2
  Pop $1
  Pop $0
FunctionEnd

Function CloseApp
  ; Paths are native process arguments, never interpolated PowerShell source.
  InitPluginsDir
  File /oname=$PLUGINSDIR\Close-ExoLauncher.ps1 "${__FILEDIR__}\installer\Close-ExoLauncher.ps1"
  System::Call 'kernel32::GetCurrentProcessId() i .r0'
  nsExec::ExecToLog 'powershell.exe -NoProfile -NonInteractive -WindowStyle Hidden -ExecutionPolicy Bypass -File "$PLUGINSDIR\Close-ExoLauncher.ps1" -AppDirectory "$INSTDIR" -DataDirectory "${ROOT}" -SetupProcessId $0'
  Pop $0
FunctionEnd

!ifndef EXO_TEST_SHELL_ROOT
Function EnsureWebView2
  ; A Clients pv with no msedgewebview2.exe is a stale registration. The loader
  ; then fails with "Unable to find the specified file". Check the binary.
  ReadRegStr $0 HKLM "SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}" "pv"
  ReadRegStr $1 HKLM "SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}" "location"
  ${If} $0 == ""
    ReadRegStr $0 HKCU "SOFTWARE\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}" "pv"
    ReadRegStr $1 HKCU "SOFTWARE\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}" "location"
  ${EndIf}
  ${If} $0 == ""
    Goto webview_install
  ${EndIf}
  ${If} $1 != ""
    IfFileExists "$1\$0\msedgewebview2.exe" webview_ok webview_try_pf
  ${EndIf}
  webview_try_pf:
  IfFileExists "$PROGRAMFILES32\Microsoft\EdgeWebView\Application\$0\msedgewebview2.exe" webview_ok webview_try_user
  webview_try_user:
  IfFileExists "$LOCALAPPDATA\Microsoft\EdgeWebView\Application\$0\msedgewebview2.exe" webview_ok webview_stale
  webview_stale:
  DetailPrint "WebView2 $0 is registered but its files are missing — repairing..."
  Goto webview_install
  webview_ok:
  DetailPrint "WebView2 Runtime present ($0)"
  Return
  webview_install:
  DetailPrint "WebView2 Runtime not found — downloading bootstrapper..."
  !insertmacro Status "Getting WebView2"
  FileOpen $3 "$TEMP\exo-launcher-webview2.ps1" w
  FileWrite $3 "$$ErrorActionPreference = 'Stop'$\r$\n"
  FileWrite $3 "$$uri = 'https://go.microsoft.com/fwlink/p/?LinkId=2124703'$\r$\n"
  FileWrite $3 "$$out = Join-Path $$env:TEMP 'MicrosoftEdgeWebview2Setup.exe'$\r$\n"
  FileWrite $3 "Invoke-WebRequest -UseBasicParsing -Uri $$uri -OutFile $$out$\r$\n"
  FileWrite $3 "$$signature = Get-AuthenticodeSignature -LiteralPath $$out$\r$\n"
  FileWrite $3 "if ($$signature.Status -ne 'Valid' -or $$signature.SignerCertificate.Subject -notmatch '(?:^|,\s*)O=Microsoft Corporation(?:,|$$)') { Remove-Item -LiteralPath $$out -Force -ErrorAction SilentlyContinue; throw 'WebView2 bootstrapper signature is not valid for Microsoft Corporation.' }$\r$\n"
  FileClose $3
  nsExec::ExecToLog 'powershell -NoProfile -ExecutionPolicy Bypass -File "$TEMP\exo-launcher-webview2.ps1"'
  Pop $1
  Delete "$TEMP\exo-launcher-webview2.ps1"
  ${If} $1 != "0"
    DetailPrint "WebView2 download failed ($1). Continuing."
    Return
  ${EndIf}
  ExecWait '"$TEMP\MicrosoftEdgeWebview2Setup.exe" /silent /install' $2
  Delete "$TEMP\MicrosoftEdgeWebview2Setup.exe"
FunctionEnd
!endif

!macro TakeInstallLock FAIL
  StrCpy $1 $LockName
  System::Call 'kernel32::CreateMutex(p 0, i 0, t r1) p .r1'
  StrCmp $1 0 ${FAIL}
  System::Call 'kernel32::WaitForSingleObject(p r1, i 60000) i .r2'
  StrCmp $2 0 lock_taken_${FAIL}
  StrCmp $2 128 lock_taken_${FAIL}
  System::Call 'kernel32::CloseHandle(p r1)'
  Goto ${FAIL}
  lock_taken_${FAIL}:
  StrCpy $Transaction $1
!macroend

!macro ReleaseInstallLock
  ${If} $Transaction != ""
    System::Call 'kernel32::ReleaseMutex(p $Transaction)'
    System::Call 'kernel32::CloseHandle(p $Transaction)'
    StrCpy $Transaction ""
  ${EndIf}
!macroend

!define LEDGER_JOURNAL "update-ledger.journal"

!macro LedgerRecords ACTION FAIL
  !insertmacro ${ACTION} "update-result.json" 1 ${FAIL}
  !insertmacro ${ACTION} "startup-health.json" 2 ${FAIL}
  !insertmacro ${ACTION} "update-health.json" 3 ${FAIL}
  !insertmacro ${ACTION} "update-pending.json" 4 ${FAIL}
!macroend

!macro FlushLedgerFile PATH FAIL
  System::Call 'kernel32::CreateFileW(w "${PATH}", i 0x40000000, i 1, p 0, i 3, i 0x80, p 0) p .r2'
  StrCmp $2 -1 ${FAIL}
  System::Call 'kernel32::FlushFileBuffers(p r2) i .r0'
  System::Call 'kernel32::CloseHandle(p r2)'
  StrCmp $0 0 ${FAIL}
!macroend

!macro SaveLedger NAME N FAIL
  System::Call 'kernel32::GetFileAttributesW(w "${ROOT}\${NAME}") i .r0 ?e'
  Pop $1
  ${If} $0 == -1
    StrCmp $1 2 0 ${FAIL}
    FileWrite $3 "${NAME}=absent$\r$\n"
  ${Else}
    IntOp $0 $0 & 0x410
    StrCmp $0 0 0 ${FAIL}
    System::Call 'kernel32::CopyFileW(w "${ROOT}\${NAME}", w "${ROOT}\${NAME}.$PromotionId.old", i 1) i .r0'
    StrCmp $0 0 ${FAIL}
    !insertmacro FlushLedgerFile "${ROOT}\${NAME}.$PromotionId.old" ${FAIL}
    FileWrite $3 "${NAME}=${NAME}.$PromotionId.old$\r$\n"
  ${EndIf}
  IfErrors ${FAIL}
!macroend

!macro PublishLedger NAME N FAIL
  System::Call 'kernel32::MoveFileExW(w "${ROOT}\${NAME}.$PromotionId.new", w "${ROOT}\${NAME}", i 9) i .r0'
  StrCmp $0 0 ${FAIL}
!ifdef EXO_TEST_SHELL_ROOT
  ReadEnvStr $0 "EXO_TEST_LEDGER_BARRIER_AFTER"
  ${If} $0 == "${N}"
    FileOpen $1 "${ROOT}\ledger-test.ready" w
    FileWrite $1 "${N}"
    FileClose $1
    StrCpy $0 1000
    ${DoWhile} $0 > 0
      IfFileExists "${ROOT}\ledger-test.go" publication_resumed_${N}
      Sleep 20
      IntOp $0 $0 - 1
    ${Loop}
    publication_resumed_${N}:
  ${EndIf}
!endif
!macroend

!macro ForgetLedger NAME N FAIL
  Delete "${ROOT}\${NAME}.$6.new"
  Delete "${ROOT}\${NAME}.$6.old"
  Delete "${ROOT}\${NAME}.$6.restore"
!macroend

!macro RestoreLedger NAME N FAIL
  ClearErrors
  ReadINIStr $0 "$7" "ledger" "${NAME}"
  IfErrors ${FAIL}
  ${If} $0 != "${NAME}.$6.old"
  ${AndIf} $0 != "absent"
    Goto ${FAIL}
  ${EndIf}
  IfFileExists "${ROOT}\${NAME}.$6.new" ledger_restored_${N}
  ${If} $0 == "${NAME}.$6.old"
    System::Call 'kernel32::GetFileAttributesW(w "${ROOT}\${NAME}.$6.old") i .r0'
    IntOp $0 $0 & 0x410
    StrCmp $0 0 0 ${FAIL}
    Delete "${ROOT}\${NAME}.$6.restore"
    System::Call 'kernel32::CopyFileW(w "${ROOT}\${NAME}.$6.old", w "${ROOT}\${NAME}.$6.restore", i 1) i .r0'
    StrCmp $0 0 ${FAIL}
    System::Call 'kernel32::MoveFileExW(w "${ROOT}\${NAME}.$6.restore", w "${ROOT}\${NAME}", i 9) i .r0'
    StrCmp $0 0 ${FAIL}
  ${Else}
    System::Call 'kernel32::DeleteFileW(w "${ROOT}\${NAME}") i .r0 ?e'
    Pop $1
    ${If} $0 == 0
      StrCmp $1 2 0 ${FAIL}
    ${EndIf}
  ${EndIf}
  ledger_restored_${N}:
!macroend

!define LEDGER_NAME_CHARS "0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ-"

!macro LedgerDirectory PATH RESULT FAIL
  System::Call 'kernel32::GetFileAttributesW(w "${PATH}") i .r0 ?e'
  Pop $1
  StrCpy ${RESULT} 1
  ${If} $0 == -1
    StrCmp $1 2 0 ${FAIL}
    StrCpy ${RESULT} 0
  ${Else}
    IntOp $0 $0 & 0x410
    IntCmp $0 0x10 0 ${FAIL} ${FAIL}
  ${EndIf}
!macroend

!macro RecoverLedgers PREFIX
Function ${PREFIX}RecoverLedgers
  StrCpy $7 "${ROOT}\${LEDGER_JOURNAL}"
  System::Call 'kernel32::GetFileAttributesW(w r7) i .r0 ?e'
  Pop $1
  ${If} $0 == -1
    StrCmp $1 2 recovered
    StrCmp $1 3 recovered recovery_failed
  ${EndIf}
  IntOp $0 $0 & 0x410
  StrCmp $0 0 0 recovery_failed
  !insertmacro LedgerDirectory "${ROOT}" $8 recovery_failed

  ReadINIStr $6 "$7" "ledger" "nonce"
  StrLen $0 $6
  StrCmp $0 32 0 recovery_failed
  System::Call 'shlwapi::StrSpnW(w r6, w "0123456789abcdef") i .r0'
  StrCmp $0 32 0 recovery_failed

  ReadINIStr $4 "$7" "ledger" "incoming"
  ReadINIStr $5 "$7" "ledger" "previous"
  StrCpy $0 $4 13
  StrCmpS $0 "app.incoming-" 0 recovery_failed
  ClearErrors
  ReadINIStr $3 "$7" "ledger" "policy"
  ClearErrors
  ${If} $3 == "repair"
    StrCpy $0 $5 12
    StrCmpS $0 "app.damaged-" 0 recovery_failed
    StrCpy $1 $5 "" 12
  ${Else}
    StrCmp $3 "" 0 recovery_failed
    StrCpy $0 $5 13
    StrCmpS $0 "app.previous-" 0 recovery_failed
    StrCpy $1 $5 "" 13
  ${EndIf}
  StrCpy $0 $4 "" 13
  StrCmp $0 "" recovery_failed
  StrCmp $1 "" recovery_failed
  System::Call 'shlwapi::StrSpnW(w r0, w "${LEDGER_NAME_CHARS}") i .r2'
  StrLen $0 $0
  StrCmp $0 $2 0 recovery_failed
  System::Call 'shlwapi::StrSpnW(w r1, w "0123456789abcdef-") i .r2'
  StrLen $0 $1
  StrCmp $0 $2 0 recovery_failed

  !insertmacro LedgerDirectory "${ROOT}\$4" $2 recovery_failed
  !insertmacro LedgerDirectory "${ROOT}\$5" $8 recovery_failed
  !insertmacro LedgerDirectory "${ROOT}\app" $9 recovery_failed
  ${If} $8 == 0
    StrCmp $2 1 0 recovery_failed
    StrCmp $9 1 0 recovery_failed
  ${ElseIf} $3 != "repair"
    System::Call 'kernel32::GetFileAttributesW(w "${ROOT}\$5\ExoLauncher.exe") i .r0'
    IntOp $0 $0 & 0x410
    StrCmp $0 0 0 recovery_failed
  ${EndIf}

  !insertmacro LedgerRecords RestoreLedger recovery_failed
  ${If} $8 == 1
    ${If} $9 == 1
      System::Call 'kernel32::MoveFileExW(w "${ROOT}\app", w "${ROOT}\$4", i 8) i .r0'
      StrCmp $0 0 recovery_failed
    ${EndIf}
    System::Call 'kernel32::MoveFileExW(w "${ROOT}\$5", w "${ROOT}\app", i 8) i .r0'
    StrCmp $0 0 recovery_failed
  ${EndIf}
  System::Call 'kernel32::MoveFileExW(w r7, w "$7.$6.done", i 8) i .r0'
  StrCmp $0 0 recovery_failed
  Delete "$7.$6.done"
  Delete "${ROOT}\update-journal.json"
  !insertmacro LedgerRecords ForgetLedger recovery_failed
  recovered:
    StrCpy $0 0
    Return
  recovery_failed:
    StrCpy $0 1
FunctionEnd
!macroend

!insertmacro RecoverLedgers ""
!insertmacro RecoverLedgers "un."

Function PrepareLedgerJournal
  ${GetFileName} "$R9" $4
  ${GetFileName} "$R5" $5
  StrCpy $7 "${ROOT}\${LEDGER_JOURNAL}.$PromotionId.new"
  ClearErrors
  FileOpen $3 "$7" w
  IfErrors journal_failed
  FileWrite $3 "[ledger]$\r$\nnonce=$PromotionId$\r$\nincoming=$4$\r$\nprevious=$5$\r$\n"
  IfErrors journal_failed
  !insertmacro LedgerRecords SaveLedger journal_failed
  System::Call 'kernel32::FlushFileBuffers(p r3) i .r0'
  StrCmp $0 0 journal_failed
  FileClose $3
  StrCpy $3 ""
  System::Call 'kernel32::MoveFileExW(w r7, w "${ROOT}\${LEDGER_JOURNAL}", i 8) i .r0'
  StrCmp $0 0 journal_failed

  StrCpy $7 "${ROOT}\update-journal.json.$PromotionId.new"
  FileOpen $3 "$7" w
  IfErrors journal_failed
  FileWrite $3 '{$\"schema$\":1,$\"version$\":$\"${PRODUCT_VERSION}$\",$\"incoming$\":$\"$4$\",$\"previous$\":$\"$5$\",$\"phase$\":$\"swapping$\",$\"at_utc$\":$\"$\"}'
  IfErrors journal_failed
  System::Call 'kernel32::FlushFileBuffers(p r3) i .r0'
  StrCmp $0 0 journal_failed
  FileClose $3
  StrCpy $3 ""
  System::Call 'kernel32::MoveFileExW(w r7, w "${ROOT}\update-journal.json", i 9) i .r0'
  StrCmp $0 0 journal_failed
  Return

  journal_failed:
    ${If} $3 != ""
      FileClose $3
    ${EndIf}
    Delete "$7"
    StrCpy $0 0
FunctionEnd

Section "Exo Launcher" SecApp
  SectionIn RO
  StrCpy $INSTDIR "${ROOT}\app"
  StrCpy $R8 "${ROOT}"
  StrCpy $R3 "0"
  !insertmacro TakeInstallLock install_busy
  Call RecoverLedgers
  StrCmp $0 0 0 ledger_recovery_failed
  System::Call 'kernel32::GetCurrentProcessId() i .r0'
  ; Starts made by Setup itself can report health while Setup owns the transaction.
  System::Call 'kernel32::SetEnvironmentVariable(t "EXO_FROM_SETUP", t "1")'
  StrCpy $R9 "$R8\app.incoming-$0"
  StrCpy $R5 "$R8\app.previous-$0"

  StrCpy $ManagedRoot 0
  System::Call 'kernel32::GetFileAttributesW(w "$R8") i .r0 ?e'
  Pop $1
  ${If} $0 == -1
    ${If} $1 == 2
    ${OrIf} $1 == 3
      Goto target_ok
    ${EndIf}
    Goto unmanaged_target
  ${EndIf}
  IntOp $0 $0 & 0x410
  IntCmp $0 0x10 0 unmanaged_target unmanaged_target
  StrCmp $LockName "Local\ExoLauncher.Installing" managed_target
  System::Call 'kernel32::GetFileAttributesW(w "$INSTDIR\ExoLauncher.exe") i .r0'
  IntOp $0 $0 & 0x410
  IntCmp $0 0 managed_target
  ; The NSIS FindNext error flag cannot distinguish end of enumeration from a failed listing.
  System::Alloc 592
  Pop $4
  StrCmp $4 0 unmanaged_target
  IntOp $2 $4 + 44 ; WIN32_FIND_DATAW.cFileName
  System::Call 'kernel32::FindFirstFileW(w "$R8\*", p r4) p .r0 ?e'
  Pop $1
  ${If} $0 == -1
    System::Free $4
    StrCmp $1 2 managed_target unmanaged_target
  ${EndIf}
  root_entry:
    System::Call '*$2(&w260 .r3)'
    StrCmp $3 "." next_root_entry
    StrCmp $3 ".." next_root_entry
    StrCpy $1 0
    Goto close_root_listing
  next_root_entry:
    System::Call 'kernel32::FindNextFileW(p r0, p r4) i .r3 ?e'
    Pop $1
    StrCmp $3 0 close_root_listing root_entry
  close_root_listing:
    System::Call 'kernel32::FindClose(p r0)'
    System::Free $4
    StrCmp $1 18 managed_target unmanaged_target
  managed_target:
    StrCpy $ManagedRoot 1
    Goto target_ok
  unmanaged_target:
    StrCpy $R6 "This folder does not contain an Exo installation. Its files were left unchanged."
    !insertmacro Status "$R6"
    !insertmacro ReleaseInstallLock
    Goto install_fail
  target_ok:
!ifndef EXO_TEST_SHELL_ROOT
  Call EnsureWebView2
!endif

  ; Stage to a per-setup folder, then swap — avoids both half-overwriting
  ; locked trees and deleting a pre-existing directory owned by something else.
  IfFileExists "$R9\*.*" staging_collision
  IfFileExists "$R5\*.*" backup_collision
  ; An empty leftover is harmless to remove. Never recursively delete a
  ; pre-existing backup candidate that setup did not create.
  RMDir "$R9"
  RMDir "$R5"
  CreateDirectory "$R9"
  StrCpy $R3 "1"
  SetOutPath "$R9"
  !insertmacro Status "Copying files"
  File /r "${PAYLOAD_DIR}\*.*"
  Goto staging_ready
  staging_collision:
    StrCpy $R6 "Setup could not create a private staging folder. No installed files were changed."
    Goto install_fail
  backup_collision:
    StrCpy $R6 "Setup found an unexpected rollback folder. No installed files were changed."
    Goto install_fail
  staging_ready:

  IfFileExists "$R9\ExoLauncher.exe" 0 missing_payload
  Goto payload_ok
  missing_payload:
    StrCpy $R6 "Install package is incomplete (ExoLauncher.exe missing)."
    Goto install_fail
  payload_ok:
  ; SetOutPath changes setup's current directory. Leave the staged tree before
  ; attempting to rename or remove it, otherwise Windows keeps its root locked.
  SetOutPath "$TEMP"
  InitPluginsDir
  !insertmacro Status "Checking files"
  File /oname=$PLUGINSDIR\Verify-Payload.ps1 "${__FILEDIR__}\installer\Verify-Payload.ps1"
  nsExec::ExecToLog 'powershell.exe -NoProfile -NonInteractive -WindowStyle Hidden -ExecutionPolicy Bypass -File "$PLUGINSDIR\Verify-Payload.ps1" -PayloadRoot "$R9"'
  Pop $0
  ${If} $0 != "0"
    StrCpy $R6 "The extracted installer payload failed verification. No installed files were changed."
    Goto install_fail
  ${EndIf}

  ; A surviving completion worker can act only on the payload it was started for.
  File /oname=$PLUGINSDIR\New-PromotionState.ps1 "${__FILEDIR__}\installer\New-PromotionState.ps1"
!ifdef EXO_TEST_SHELL_ROOT
!ifdef EXO_TEST_PROMOTION_PREPARED_AT
  !define PROMOTION_TEST_CLOCK ' -PreparedAtUtc "${EXO_TEST_PROMOTION_PREPARED_AT}"'
!endif
!endif
!ifndef PROMOTION_TEST_CLOCK
  !define PROMOTION_TEST_CLOCK ""
!endif
!ifdef EXO_TEST_SHELL_ROOT
  ReadEnvStr $0 "EXO_TEST_LEDGER_STAGE_PAUSE"
  ${If} $0 == "1"
    StrCpy $R4 " -TestPause"
  ${Else}
    StrCpy $R4 ""
  ${EndIf}
!else
  StrCpy $R4 ""
!endif
  nsExec::ExecToStack 'powershell.exe -NoProfile -NonInteractive -WindowStyle Hidden -ExecutionPolicy Bypass -File "$PLUGINSDIR\New-PromotionState.ps1" -OutputDirectory "$R8" -RenderInstallRoot "$R8" -RenderPreviousDirectory "$R5" -RenderVersion "${PRODUCT_VERSION}"${PROMOTION_TEST_CLOCK}$R4'
  Pop $0
  Pop $PromotionId
  StrCmp $0 "0" 0 promotion_marker_fail
  StrLen $0 $PromotionId
  StrCmp $0 "32" 0 promotion_marker_fail
  ClearErrors
  FileOpen $1 "$R9\.exo-promotion" w
  IfErrors promotion_marker_fail
  FileWrite $1 "$PromotionId"
  FileClose $1
  IfErrors promotion_marker_fail
  Goto close_app
  promotion_marker_fail:
    StrCpy $R6 "Setup could not record ownership of the staged payload."
    Goto install_fail
  close_app:
  !insertmacro Status "Closing Exo Launcher"
  Call CloseApp
  ${If} $0 != "0"
    StrCpy $R6 "Exo Launcher is still running and could not be stopped safely. Your existing installation was not changed."
    Goto install_fail
  ${EndIf}
  ; Move the complete live tree aside, then atomically promote the complete
  ; incoming tree. Never copy a payload over the live app in place.
  StrCpy $R7 "0"
  IfFileExists "$INSTDIR\ExoLauncher.exe" 0 ledger_prepared
  nsExec::ExecToStack 'powershell.exe -NoProfile -NonInteractive -WindowStyle Hidden -ExecutionPolicy Bypass -File "$PLUGINSDIR\New-PromotionState.ps1" -OutputDirectory "$R8" -RenderInstallRoot "$R8" -RenderPreviousDirectory "$R5" -RenderVersion "${PRODUCT_VERSION}" -StageNonce "$PromotionId"'
  Pop $0
  Pop $1
  StrCmp $0 "0" 0 prepare_health_failed
  Call PrepareLedgerJournal
  StrCmp $0 0 prepare_health_failed
  ledger_prepared:
  IfFileExists "$INSTDIR" 0 no_old
    ClearErrors
    Rename "$INSTDIR" "$R5"
    IfErrors swap_prepare_fail
    StrCpy $R7 "1"
  no_old:
  CreateDirectory "$R8"
  ClearErrors
  Rename "$R9" "$INSTDIR"
  IfErrors swap_commit_fail
  StrCpy $R3 "0"
  IfFileExists "$INSTDIR\ExoLauncher.exe" 0 swap_verify_fail
  Goto swap_ok

  swap_prepare_fail:
    IfFileExists "$R8\${LEDGER_JOURNAL}" prepare_health_failed
    StrCpy $R6 "Exo Launcher's folder is still in use, often by a store launcher Exo opened (Epic Games, Steam, EA app). Quit that launcher from its tray icon, or restart Windows, then update again. Your existing installation was not changed."
    Goto install_fail

  swap_commit_fail:
    IfFileExists "$R8\${LEDGER_JOURNAL}" prepare_health_failed
    ${If} $R7 == "1"
      ; Rename is same-volume and atomic. Remove only an empty failed target;
      ; never recursively delete a path that was not promoted by setup.
      RMDir "$INSTDIR"
      ClearErrors
      Rename "$R5" "$INSTDIR"
      IfErrors rollback_fail
    ${EndIf}
    StrCpy $R6 "The new app could not be installed. Your previous installation was restored."
    Goto install_fail

  swap_verify_fail:
    IfFileExists "$R8\${LEDGER_JOURNAL}" prepare_health_failed
    StrCpy $R6 "The installed app failed verification. Your previous installation was restored."
    RMDir /r "$INSTDIR"
    ${If} $R7 == "1"
      ClearErrors
      Rename "$R5" "$INSTDIR"
      IfErrors rollback_fail
    ${EndIf}
    Goto install_fail

  rollback_fail:
    StrCpy $R6 "Setup could not restore the previous installation automatically. It remains preserved in $R5."
    Goto install_fail

  install_busy:
    StrCpy $R6 "Another Exo update is already running. Your installation was not changed."
    DetailPrint "$R6"
    !insertmacro Status "$R6"
  install_fail:
    ${If} $Transaction == ""
      IfSilent install_abort install_message
    ${EndIf}
    ${If} $R3 == "1"
      RMDir /r "$R9"
    ${EndIf}
    ${If} $ManagedRoot == "0"
      RMDir "$R8"
      IfSilent install_abort install_message
    ${EndIf}
    IfSilent silent_install_fail install_message
  install_message:
    ; The last screen says why, in Exo's own window, instead of a message box.
    StrCpy $Failed 1
    SetErrorLevel 1
    Goto install_done
  silent_install_fail:
    CreateDirectory "$R8"
    FileOpen $R4 "$R8\update-error.log" w
    FileWrite $R4 "$R6$\r$\n"
    FileClose $R4
    ; If setup already stopped the current build and rollback succeeded, put
    ; that build back on screen. Single-instance redirection makes this safe
    ; even when it was never stopped.
    !insertmacro ReleaseInstallLock
    IfFileExists "$R8\${LEDGER_JOURNAL}" install_abort
    ; Through the launcher, as every shortcut is: it finishes an interrupted swap first.
    IfFileExists "${ROOT}\Exo.exe" 0 install_abort_app
    Exec '"${ROOT}\Exo.exe"'
    Goto install_abort
  install_abort_app:
    IfFileExists "$INSTDIR\ExoLauncher.exe" 0 install_abort
    Exec '"$INSTDIR\ExoLauncher.exe"'
  install_abort:
    !insertmacro ReleaseInstallLock
    SetErrorLevel 1
    Abort

  prepare_health_failed:
    Call RecoverLedgers
    StrCmp $0 0 0 ledger_recovery_failed
    StrCpy $6 $PromotionId
    !insertmacro LedgerRecords ForgetLedger ledger_recovery_failed
    StrCpy $R6 "The update could not prepare startup verification. Your previous installation was restored."
    Goto install_fail
  ledger_recovery_failed:
    StrCpy $R6 "Setup could not finish restoring startup verification. Close other programs using the installation and retry."
    !insertmacro Status "$R6"
    IfSilent install_abort install_message
  swap_ok:
  ; Retain the previous payload until the replacement confirms its usable UI.
  ; The helper persists success/failure and restores the prior tree on failure.
  ${If} $R7 == "1"
  ${AndIf} ${FileExists} "$R5\ExoLauncher.exe"
    !insertmacro Status "Starting the new version"
    File /oname=$PLUGINSDIR\Complete-ExoUpdate.ps1 "${__FILEDIR__}\installer\Complete-ExoUpdate.ps1"
    !insertmacro LedgerRecords PublishLedger prepare_health_failed
    System::Call 'kernel32::MoveFileExW(w "$R8\${LEDGER_JOURNAL}", w "$R8\${LEDGER_JOURNAL}.$PromotionId.done", i 8) i .r0'
    StrCmp $0 0 prepare_health_failed
    Delete "$R8\${LEDGER_JOURNAL}.$PromotionId.done"
    Delete "$R8\update-journal.json"
    StrCpy $6 $PromotionId
    !insertmacro LedgerRecords ForgetLedger prepare_health_failed
    !insertmacro ReleaseInstallLock
    nsExec::ExecToLog 'powershell.exe -NoProfile -NonInteractive -WindowStyle Hidden -ExecutionPolicy Bypass -File "$PLUGINSDIR\Complete-ExoUpdate.ps1" -InstallRoot "$R8" -PreviousDirectory "$R5" -Version "${PRODUCT_VERSION}" -PromotionId "$PromotionId"'
    Pop $0
    ${If} $0 != "0"
      StrCpy $R6 "The replacement did not start successfully. The update result and preserved payload are in $R8."
      !insertmacro Status "$R6"
      Goto install_fail
    ${EndIf}
    !insertmacro TakeInstallLock install_busy_after_health
    Call RecoverLedgers
    StrCmp $0 0 0 ledger_recovery_failed
    StrCpy $0 ""
    ClearErrors
    FileOpen $1 "$INSTDIR\.exo-promotion" r
    IfErrors install_busy_after_health
    FileRead $1 $0
    FileClose $1
    StrCmp $0 $PromotionId promotion_still_live
    install_busy_after_health:
      !insertmacro ReleaseInstallLock
      Goto install_busy
    promotion_still_live:
  ${EndIf}
  Delete "$INSTDIR\.exo-promotion"
  StrCpy $6 $PromotionId
  !insertmacro LedgerRecords ForgetLedger prepare_health_failed
  Delete "${ROOT}\update-error.log"

  !insertmacro Status "Finishing"
  ; The recovery launcher: a copy of the update engine at the root, outside the folder every update renames.
  ; Shortcuts point here so a start still works after an interrupted swap.
  SetOutPath "${ROOT}"
  File "/oname=${ROOT}\Exo.exe" "${PAYLOAD_DIR}\exo-installer.exe"
  ; The build's version where the launcher (and the app, which reads `..\VERSION`) reads it: without it a
  ; start cannot name the build it is launching or counting.
  FileOpen $4 "${ROOT}\VERSION" w
  FileWrite $4 "${PRODUCT_VERSION}$\r$\n"
  FileClose $4
  ; CreateShortCut inherits the current output directory. The stable root lets it wait without pinning app\.
  CreateDirectory "${START_MENU}"
  CreateDirectory "${DESKTOP}"
  ; Always rewritten, never only when absent: an install made before the launcher existed still points at
  ; app\ExoLauncher.exe, and an update is where that is repointed.
  Delete "${START_MENU}\$LinkName.lnk"
  CreateShortCut "${START_MENU}\$LinkName.lnk" "${ROOT}\Exo.exe" "" "${ROOT}\Exo.exe" 0
  Push "${START_MENU}\$LinkName.lnk"
  Call SetLinkAppId
  ; Options' switch; a silent update leaves the desktop as it is.
  ${If} $DesktopLink == "1"
    Delete "${DESKTOP}\$LinkName.lnk"
    CreateShortCut "${DESKTOP}\$LinkName.lnk" "${ROOT}\Exo.exe" "" "${ROOT}\Exo.exe" 0
    Push "${DESKTOP}\$LinkName.lnk"
    Call SetLinkAppId
  ${ElseIf} $DesktopLink == "0"
    Delete "${DESKTOP}\$LinkName.lnk"
  ${Else}
    ${If} ${FileExists} "${DESKTOP}\$LinkName.lnk"
      ; A silent update leaves the desktop as it is, but a link made before the launcher existed still points at
      ; app\ExoLauncher.exe: repoint it in place, and never create one the user removed.
      Delete "${DESKTOP}\$LinkName.lnk"
      CreateShortCut "${DESKTOP}\$LinkName.lnk" "${ROOT}\Exo.exe" "" "${ROOT}\Exo.exe" 0
      Push "${DESKTOP}\$LinkName.lnk"
      Call SetLinkAppId
    ${EndIf}
  ${EndIf}
  ; Setup's current directory would hold the app folder open while the last
  ; screen waits (an update or uninstall from there would find it in use).
  SetOutPath "$TEMP"
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  WriteRegStr HKCU "${PRODUCT_DIR_REGKEY}" "" "${ROOT}\Exo.exe"
  WriteRegStr HKCU "${PRODUCT_UNINST_KEY}" "DisplayName" "${PRODUCT_NAME}"
  ; Uninstalling is the installer's own job, with its own confirmation: Exo.exe has no uninstall path and never
  ; deletes user data. The command names the uninstaller next to the selected app.
  WriteRegStr HKCU "${PRODUCT_UNINST_KEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegStr HKCU "${PRODUCT_UNINST_KEY}" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
  WriteRegStr HKCU "${PRODUCT_UNINST_KEY}" "DisplayIcon" "$INSTDIR\ExoLauncher.exe"
  WriteRegStr HKCU "${PRODUCT_UNINST_KEY}" "DisplayVersion" "${PRODUCT_LABEL}"
  WriteRegStr HKCU "${PRODUCT_UNINST_KEY}" "Publisher" "${PRODUCT_PUBLISHER}"
  WriteRegStr HKCU "${PRODUCT_UNINST_KEY}" "URLInfoAbout" "${PRODUCT_WEB}"
  WriteRegStr HKCU "${PRODUCT_UNINST_KEY}" "URLUpdateInfo" "${PRODUCT_WEB}"
  WriteRegStr HKCU "${PRODUCT_UNINST_KEY}" "HelpLink" "${PRODUCT_HELP}"
  WriteRegStr HKCU "${PRODUCT_UNINST_KEY}" "InstallLocation" "$INSTDIR"
!ifdef INSTALLER_REVISION
  ; What this installer does outside the app folder, as a hash (Build-Release.ps1): an in-app update with the same
  ; revision may replace only the files that changed (AppUpdateService.Delta); another revision runs this installer.
  WriteRegStr HKCU "${PRODUCT_UNINST_KEY}" "ExoInstaller" "${INSTALLER_REVISION}"
!else
  DeleteRegValue HKCU "${PRODUCT_UNINST_KEY}" "ExoInstaller"
!endif
  WriteRegDWORD HKCU "${PRODUCT_UNINST_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${PRODUCT_UNINST_KEY}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  IntFmt $0 "0x%08X" $0
  WriteRegDWORD HKCU "${PRODUCT_UNINST_KEY}" "EstimatedSize" "$0"
!ifdef SETUP_SHELL
  ; Exo's setup window stays with the app as its uninstaller, so removing Exo looks like Exo too.
  File "/oname=$INSTDIR\ExoSetup.exe" "${SETUP_SHELL}"
  WriteRegStr HKCU "${PRODUCT_UNINST_KEY}" "UninstallString" '"$INSTDIR\ExoSetup.exe" --uninstall'
!endif

  ; What earlier runs left behind: unfinished staging and backup trees, old receipts, used installers.
  !insertmacro Status "Cleaning up"
  InitPluginsDir
  File /oname=$PLUGINSDIR\Clean-ExoInstall.ps1 "${__FILEDIR__}\installer\Clean-ExoInstall.ps1"
  !insertmacro ReleaseInstallLock
  nsExec::ExecToLog 'powershell.exe -NoProfile -NonInteractive -WindowStyle Hidden -ExecutionPolicy Bypass -File "$PLUGINSDIR\Clean-ExoInstall.ps1" -InstallRoot "${ROOT}"'
  Pop $0

  ; The finish screen owns Launch Exo. A silent in-app update has no screens,
  ; so reopen the newly installed build here (Exo's setup window opens it from its own button).
  StrCmp $NoLaunch 1 install_done
  IfSilent silent_launch install_done
  silent_launch:
    !insertmacro ReleaseInstallLock
    Exec '"${ROOT}\Exo.exe"'
  install_done:
    !insertmacro ReleaseInstallLock
SectionEnd

Section "Uninstall"
  SetAutoClose true
  !insertmacro TakeInstallLock uninstall_busy
  Call un.RecoverLedgers
  StrCmp $0 0 0 uninstall_busy
  !insertmacro CheckInstallMarker uninstall_owned uninstall_unowned
  uninstall_owned:
  !insertmacro Status "Closing Exo Launcher"
  Call un.CloseApp
  ${If} $0 != "0"
    MessageBox MB_OK|MB_ICONSTOP "${PRODUCT_NAME} is still running. Close it, then uninstall again." /SD IDOK
    Goto uninstall_abort
  ${EndIf}
  ; What Exo changed for you goes back (startup apps, Graphics for games) and Windows' records of Exo go
  ; (a taskbar pin, recent apps): Exo does it itself, as its own deep clean does for any app.
!ifndef EXO_TEST_SHELL_ROOT
  ${If} $LockName == "Local\ExoLauncher.Installing"
  IfFileExists "$INSTDIR\ExoLauncher.exe" 0 +3
  nsExec::ExecToLog '"$INSTDIR\ExoLauncher.exe" --uninstall-cleanup'
  Pop $0
  ; Exo's power plan goes with Exo: the plan it replaced comes back first.
  File /oname=$PLUGINSDIR\exo-un-power.ps1 "${__FILEDIR__}\installer\Remove-ExoPowerPlan.ps1"
  nsExec::ExecToLog 'powershell.exe -NoProfile -NonInteractive -WindowStyle Hidden -ExecutionPolicy Bypass -File "$PLUGINSDIR\exo-un-power.ps1" -DataDirectory "${ROOT}"'
  Pop $0
  ${EndIf}
!endif
  !insertmacro Status "Removing files"
  ; Refuse to recursively remove anything except the managed app payload. User data beside app\ stays.
  IfFileExists "$INSTDIR\ExoLauncher.exe" 0 uninstall_registry
  RMDir /r "$INSTDIR"
  uninstall_registry:
  ; The launcher and its version file sit beside app\; the uninstaller removes them without recursing over the root.
  Delete "${ROOT}\Exo.exe"
  Delete "${ROOT}\VERSION"
  ReadRegStr $1 HKCU "${PRODUCT_UNINST_KEY}" "InstallLocation"
  ${If} $1 == $INSTDIR
    Delete "${START_MENU}\$LinkName.lnk"
    Delete "${DESKTOP}\$LinkName.lnk"
    DeleteRegKey HKCU "${PRODUCT_UNINST_KEY}"
    DeleteRegKey HKCU "${PRODUCT_DIR_REGKEY}"
  ${EndIf}
  !insertmacro ReleaseInstallLock
  Goto uninstall_done
  uninstall_unowned:
    MessageBox MB_OK|MB_ICONSTOP "This uninstall command does not name an Exo installation." /SD IDOK
    Goto uninstall_abort
  uninstall_busy:
    MessageBox MB_OK|MB_ICONSTOP "Another Exo update is already running. Your installation was not changed." /SD IDOK
  uninstall_abort:
    !insertmacro ReleaseInstallLock
    SetErrorLevel 1
    Abort
  uninstall_done:
SectionEnd

Function un.onInit
  !insertmacro UseFixtureRegistry bad_uninstall_root
  SetRegView 64
  ; NSIS preserves the original uninstaller directory in $INSTDIR when it relaunches its temporary copy.
  GetFullPathName $INSTDIR "$INSTDIR"
  ${GetFileName} "$INSTDIR" $0
  ${GetParent} "$INSTDIR" $InstallRoot
  StrCmp $0 "app" 0 bad_uninstall_root
  StrCmp $InstallRoot "" bad_uninstall_root
  ${un.GetParameters} $0
  ClearErrors
  ${un.GetOptions} $0 "/ROOT=" $1
  IfErrors uninstall_root_bound
  GetFullPathName $1 "$1"
  StrCmp $1 $InstallRoot 0 bad_uninstall_root
  uninstall_root_bound:
  !insertmacro ResolveInstallIdentity bad_uninstall_root
!ifdef EXO_TEST_ROOT
  StrCmpS $InstallRoot "${EXO_TEST_ROOT}" 0 bad_uninstall_root
!endif
  !insertmacro CheckInstallMarker uninstall_root_ok bad_uninstall_root
  uninstall_root_ok:
  Return
  bad_uninstall_root:
    MessageBox MB_OK|MB_ICONSTOP "This uninstall command does not name the installed app folder." /SD IDOK
    SetErrorLevel 1
    Abort
FunctionEnd

Function un.onGUIInit
  StrCpy $Caption "Uninstall ${PRODUCT_NAME}"
  StrCpy $Title "${PRODUCT_NAME}"
  Call un.ExoGuiInit
FunctionEnd

Function un.onGUIEnd
  Call un.ExoGuiEnd
FunctionEnd

; Exo's question (DESIGN.md › Confirm): the title asks it, the line under it says what stays.
Function un.ConfirmShow
  Call un.ExoHideFrame
  StrCpy $Title "Uninstall ${PRODUCT_NAME}?"
  StrCpy $5 "Your games, settings and accounts stay on this PC."
  StrCpy $6 "Uninstall"
  StrCpy $7 "Cancel"
  Call un.ExoPage
  ${NSD_OnClick} $Close un.ExoCancel
  ${NSD_OnClick} $Button un.ExoNext
  ${NSD_OnClick} $ButtonText un.ExoNext
  ${NSD_OnClick} $Link un.ExoCancel
  ${NSD_CreateTimer} un.ExoHover 30
  nsDialogs::Show
FunctionEnd

Function un.ConfirmLeave
  ${NSD_KillTimer} un.ExoHover
  StrCpy $Title "${PRODUCT_NAME}"
FunctionEnd

Function un.InstShow
  StrCpy $5 "Uninstalling"
  Call un.ExoProgress
FunctionEnd

Function un.CloseApp
  InitPluginsDir
  File /oname=$PLUGINSDIR\exo-un-close.ps1 "${__FILEDIR__}\installer\Close-ExoLauncher.ps1"
  System::Call 'kernel32::GetCurrentProcessId() i .r0'
  nsExec::ExecToLog 'powershell.exe -NoProfile -NonInteractive -WindowStyle Hidden -ExecutionPolicy Bypass -File "$PLUGINSDIR\exo-un-close.ps1" -AppDirectory "$INSTDIR" -DataDirectory "${ROOT}" -SetupProcessId $0'
  Pop $0
FunctionEnd
