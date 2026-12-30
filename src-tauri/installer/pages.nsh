; The setup window's own look: a cover, a tour of the app, and dark pages after them.
; Included before Tauri's pages, so the pages it asks for can be replaced here.
!include WinMessages.nsh
!include nsDialogs.nsh

!define NIGHT "0D0A24"
!define INK "FFFFFF"
!define INK_2 "D9D4F2"
!define MUI_BGCOLOR ${NIGHT}
!define MUI_TEXTCOLOR ${INK}
!define MUI_INSTFILESPAGE_COLORS "${INK_2} ${NIGHT}"
!define MUI_INSTFILESPAGE_PROGRESSBAR "smooth"
; Windows draws the ticked boxes' text black otherwise, which can't be read here.
!define MUI_FORCECLASSICCONTROLS
!define MUI_CUSTOMFUNCTION_GUIINIT DressWindow
!define MUI_CUSTOMFUNCTION_UNGUIINIT un.DressWindow
SetFont "Segoe UI" 9

Var Page_
Var Picture
Var Bitmap
Var Canvas
Var BigFont
Var HeadFont
Var TextFont
Var Words

; Draws a picture smoothly at the size of a control, whatever the screen's scale is.
!macro PAINT CONTROL FILE
  File "/oname=$PLUGINSDIR\${FILE}" "${TAURIDIR}\installer\${FILE}"
  Push ${CONTROL}
  Push "$PLUGINSDIR\${FILE}"
  Call Paint
!macroend

; Puts what was drawn on the control.
!macro HANG CONTROL
  System::Call 'gdi32::DeleteDC(p $Canvas)'
  SendMessage ${CONTROL} ${STM_SETIMAGE} ${IMAGE_BITMAP} $Bitmap
!macroend

Function Paint
  Exch $0 ; file
  Exch
  Exch $1 ; control
  Push $2
  Push $3
  Push $4
  Push $5
  Push $6
  Push $7
  System::Call 'user32::GetClientRect(p r1, @ r2)'
  System::Call '*$2(i, i, i .r3, i .r4)'
  ; 24 bits, so that no letter can become see-through.
  System::Call '*(i 40, i r3, i r4, &i2 1, &i2 24, i 0, i 0, i 0, i 0, i 0, i 0) p .r2'
  System::Call 'gdi32::CreateDIBSection(p 0, p r2, i 0, *p .r5, p 0, i 0) p .r5'
  System::Free $2
  StrCpy $Bitmap $5
  System::Call 'gdi32::CreateCompatibleDC(p 0) p .r5'
  StrCpy $Canvas $5
  System::Call 'gdi32::SelectObject(p $Canvas, p $Bitmap)'
  System::Call '*(i 1, p 0, i 0, i 0) p .r2'
  System::Call 'gdiplus::GdiplusStartup(*p .r7, p r2, p 0)'
  System::Free $2
  System::Call 'gdiplus::GdipCreateBitmapFromFile(w r0, *p .r2)'
  System::Call 'gdiplus::GdipCreateFromHDC(p $Canvas, *p .r6)'
  System::Call 'gdiplus::GdipSetInterpolationMode(p r6, i 7)'
  System::Call 'gdiplus::GdipSetPixelOffsetMode(p r6, i 2)'
  System::Call 'gdiplus::GdipDrawImageRectI(p r6, p r2, i 0, i 0, i r3, i r4)'
  System::Call 'gdiplus::GdipDeleteGraphics(p r6)'
  System::Call 'gdiplus::GdipDisposeImage(p r2)'
  System::Call 'gdiplus::GdiplusShutdown(p r7)'
  System::Call 'gdi32::SetBkMode(p $Canvas, i 1)'
  Pop $7
  Pop $6
  Pop $5
  Pop $4
  Pop $3
  Pop $2
  Pop $1
  Pop $0
FunctionEnd

; A dark title bar and button strip. Older Windows versions ignore what they don't know.
!macro DARK_BUTTON ID
  GetDlgItem $0 $HWNDPARENT ${ID}
  SetCtlColors $0 "" ${NIGHT}
  System::Call 'uxtheme::SetWindowTheme(p r0, w "DarkMode_Explorer", p 0)'
!macroend

!macro DRESS UN
Function ${UN}DressWindow
  Push $0
  SetCtlColors $HWNDPARENT "" ${NIGHT}
  System::Call 'uxtheme::#135(i 2)'
  System::Call 'dwmapi::DwmSetWindowAttribute(p $HWNDPARENT, i 20, *i 1, i 4)'
  !insertmacro DARK_BUTTON 1
  !insertmacro DARK_BUTTON 2
  !insertmacro DARK_BUTTON 3
  ; The line of text at the bottom, which is greyed out otherwise.
  GetDlgItem $0 $HWNDPARENT 1028
  EnableWindow $0 1
  SetCtlColors $0 "8F88B8" ${NIGHT}
  GetDlgItem $0 $HWNDPARENT 1256
  ShowWindow $0 ${SW_HIDE}
  ; The two white lines. They are shown and hidden by the pages, so they lose their size instead.
  GetDlgItem $0 $HWNDPARENT 1035
  System::Call 'user32::SetWindowPos(p r0, p 0, i 0, i 0, i 0, i 0, i 0x16)'
  GetDlgItem $0 $HWNDPARENT 1045
  System::Call 'user32::SetWindowPos(p r0, p 0, i 0, i 0, i 0, i 0, i 0x16)'
  GetDlgItem $0 $HWNDPARENT 1036
  System::Call 'user32::SetWindowPos(p r0, p 0, i 0, i 0, i 0, i 0, i 0x16)'
  Pop $0
FunctionEnd
!macroend
!insertmacro DRESS ""
!insertmacro DRESS "un."

; Every text and box of the page that is showing.
!macro DARK_PAGE UN
Function ${UN}DarkPage
  Push $0
  Push $1
  Push $2
  Push $3
  FindWindow $0 "#32770" "" $HWNDPARENT
  SetCtlColors $0 ${INK} ${NIGHT}
  StrCpy $1 0
  ${Do}
    FindWindow $1 "" "" $0 $1
    ${If} $1 = 0
      ${ExitDo}
    ${EndIf}
    SetCtlColors $1 ${INK} ${NIGHT}
    System::Call 'user32::GetClassName(p r1, t .r2, i 99)'
    System::Call 'user32::GetWindowLong(p r1, i -16) i .r3'
    IntOp $3 $3 & 0xF
    ${If} $2 == "Button"
    ${AndIf} $3 > 1
      ; Ticks, choices and frames only take a text colour in the plain style.
      System::Call 'uxtheme::SetWindowTheme(p r1, w " ", w " ")'
    ${Else}
      System::Call 'uxtheme::SetWindowTheme(p r1, w "DarkMode_Explorer", p 0)'
    ${EndIf}
    ${If} $2 == "msctls_progress32"
      System::Call 'uxtheme::SetWindowTheme(p r1, w " ", w " ")'
      SendMessage $1 0x409 0 0xFF7B8F
      SendMessage $1 0x2001 0 0x521C24
    ${EndIf}
  ${Loop}
  Pop $3
  Pop $2
  Pop $1
  Pop $0
FunctionEnd
!macroend
!insertmacro DARK_PAGE ""
!insertmacro DARK_PAGE "un."

; Drawn into the picture, as labels over a picture can vanish behind it. A place is given in dialog units.
!macro WORDS X Y WIDTH HEIGHT COLOR FONT TEXT
  !define /math RIGHT_ ${X} + ${WIDTH}
  !define /math BOTTOM_ ${Y} + ${HEIGHT}
  StrCpy $Words "$Words${TEXT}$\r$\n"
  System::Call '*(i ${X}, i ${Y}, i ${RIGHT_}, i ${BOTTOM_}) p .r0'
  System::Call 'user32::MapDialogRect(p $HWNDPARENT, p r0)'
  System::Call 'gdi32::SelectObject(p $Canvas, p ${FONT})'
  System::Call 'gdi32::SetTextColor(p $Canvas, i ${COLOR})'
  System::Call 'user32::DrawText(p $Canvas, t "${TEXT}", i -1, p r0, i 0x810)'
  System::Free $0
  !undef RIGHT_ BOTTOM_
!macroend

!macro SECTION X ROW NAME TEXT
  !define /math TOP_ 47 + ${ROW}
  !define /math LEFT_ ${X} + 24
  !define /math BELOW_ ${TOP_} + 9
  !insertmacro WORDS ${LEFT_} ${TOP_} 126 9 0xFFFFFF $HeadFont "${NAME}"
  !insertmacro WORDS ${LEFT_} ${BELOW_} 126 18 0xF2D4D9 $TextFont "${TEXT}"
  !undef TOP_ LEFT_ BELOW_
!macroend

!macro FULL_PAGE FILE
  ${If} $PassiveMode = 1
    Abort
  ${EndIf}
  nsDialogs::Create 1044
  Pop $Page_
  SetCtlColors $Page_ "" ${NIGHT}
  CreateFont $BigFont "Segoe UI Semibold" 21 600
  CreateFont $HeadFont "Segoe UI Semibold" 9 600
  CreateFont $TextFont "Segoe UI" 9 400
  StrCpy $Words ""
  ${NSD_CreateBitmap} 0 0 100% 100% ""
  Pop $Picture
  !insertmacro PAINT $Picture ${FILE}
!macroend

!macro SHOW_FULL_PAGE
  !insertmacro HANG $Picture
  ; What a screen reader says for the picture.
  SendMessage $Picture ${WM_SETTEXT} 0 "STR:$Words"
  Call muiPageLoadFullWindow
  nsDialogs::Show
  Call muiPageUnloadFullWindow
  System::Call 'gdi32::DeleteObject(p $Bitmap)'
!macroend

!macroundef MUI_PAGE_WELCOME
!macro MUI_PAGE_WELCOME
  !insertmacro MUI_UNSET MUI_PAGE_CUSTOMFUNCTION_PRE
  Page custom CoverPage
  Page custom TourPage
  ; For the page that asks for the folder.
  !define MUI_PAGE_CUSTOMFUNCTION_SHOW DarkPage

  Function CoverPage
    !insertmacro FULL_PAGE welcome.png
    !insertmacro WORDS 16 38 150 50 0xFFFFFF $BigFont "Ultimate$\r$\nToolset"
    !insertmacro WORDS 16 92 112 42 0xF2D4D9 $TextFont "See what your PC is really doing: its heat, power, network, security and drives, all in one place."
    !insertmacro WORDS 16 146 112 34 0xF2D4D9 $TextFont "Free and open source.$\r$\nYour readings stay on this PC.$\r$\nVersion ${VERSION}"
    !insertmacro SHOW_FULL_PAGE
  FunctionEnd

  Function TourPage
    !insertmacro FULL_PAGE tour.png
    !insertmacro WORDS 12 12 300 22 0xFFFFFF $BigFont "What you get"
    !insertmacro SECTION 12 0 "Hardware and power" "Heat, load and clocks, and what the PC draws and costs"
    !insertmacro SECTION 170 0 "Network" "Devices at home, data per app and where it goes"
    !insertmacro SECTION 12 34 "Security" "Unusual programs and startup items, each with the reason"
    !insertmacro SECTION 170 34 "Disk space" "What fills a drive, as blocks, a list or a 3D city"
    !insertmacro SECTION 12 68 "Lighting" "Colours and moving effects for the lights in your PC"
    !insertmacro SECTION 170 68 "OpenWorld" "Planes, ships, weather and earthquakes on a live map"
    !insertmacro SECTION 12 102 "Diagnostics" "A health check of heat, drives, crashes and updates"
    !insertmacro SECTION 170 102 "Test bench" "Try your keyboard, mouse, screen and sound"
    !insertmacro SHOW_FULL_PAGE
  FunctionEnd
!macroend

!macroundef MUI_PAGE_INSTFILES
!macro MUI_PAGE_INSTFILES
  !define MUI_PAGE_CUSTOMFUNCTION_SHOW DarkPage
  !insertmacro MUI_PAGE_INIT
  !insertmacro MUI_PAGEDECLARATION_INSTFILES
!macroend

!macroundef MUI_UNPAGE_CONFIRM
!macro MUI_UNPAGE_CONFIRM
  ; Here because the finish page and its picture exist only from this point on.
  Function DressFinish
    !insertmacro PAINT $mui.FinishPage.Image finish.png
    !insertmacro HANG $mui.FinishPage.Image
  FunctionEnd

  ; Tauri adds a tick box to this page, so the colours come after it.
  Function un.DarkConfirm
    Call un.ConfirmShow
    Call un.DarkPage
  FunctionEnd
  !undef MUI_PAGE_CUSTOMFUNCTION_SHOW
  !define MUI_PAGE_CUSTOMFUNCTION_SHOW un.DarkConfirm
  !insertmacro MUI_UNPAGE_INIT
  !insertmacro MUI_PAGEDECLARATION_CONFIRM
!macroend

!macroundef MUI_UNPAGE_INSTFILES
!macro MUI_UNPAGE_INSTFILES
  !define MUI_PAGE_CUSTOMFUNCTION_SHOW un.DarkPage
  !insertmacro MUI_UNPAGE_INIT
  !insertmacro MUI_PAGEDECLARATION_INSTFILES
!macroend

; Tauri's page about an existing copy has no hook. Setting the focus is the last thing it does before it shows.
!macroundef __NSD_SetFocus
!macro __NSD_SetFocus CONTROL
  System::Call 'user32::SetFocus(p ${CONTROL})'
  Call DarkPage
!macroend

!macro NSIS_HOOK_PREFINISHPAGE
  !define MUI_FINISHPAGE_TITLE "Ready to go"
  !define MUI_FINISHPAGE_TEXT "Ultimate Toolset is installed. Windows asks for administrator rights each time it opens, because it reads data per app.$\r$\n$\r$\nNew versions show up as a button inside the app."
  !define MUI_FINISHPAGE_TEXT_LARGE
  !define MUI_FINISHPAGE_RUN_TEXT "Open Ultimate Toolset"
  !define MUI_PAGE_CUSTOMFUNCTION_SHOW DressFinish
!macroend
