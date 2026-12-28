; Offer LibreOffice, which FrontDesk uses only to publish reports.
; Skipped in silent, passive and update runs, when LibreOffice already exists,
; and after a "No". That answer is kept in FrontDesk's registry key, which
; survives updates and is removed when uninstalling with "delete app data".
; A failure here never fails the FrontDesk installation.
!macro NSIS_HOOK_POSTINSTALL
  IfSilent frontdesk_office_done
  StrCmp $PassiveMode 1 frontdesk_office_done
  StrCmp $UpdateMode 1 frontdesk_office_done
  IfFileExists "$PROGRAMFILES64\LibreOffice\program\soffice.exe" frontdesk_office_done
  IfFileExists "$PROGRAMFILES32\LibreOffice\program\soffice.exe" frontdesk_office_done
  ; The error flag stays clear only when the "No" value exists.
  Push $0
  ClearErrors
  ReadRegDWORD $0 SHCTX "${MANUPRODUCTKEY}" "LibreOfficeDeclined"
  Pop $0
  IfErrors 0 frontdesk_office_done
  MessageBox MB_YESNO|MB_ICONQUESTION "FrontDesk needs LibreOffice (free) to publish reports. Everything else works without it.$\r$\n$\r$\nDownload and install LibreOffice now? This can take several minutes." IDNO frontdesk_office_declined

  DetailPrint "Installing LibreOffice..."
  ; winget checks the download's hash. LibreOffice asks for administrator access.
  ExecWait '"$SYSDIR\cmd.exe" /c winget install --id TheDocumentFoundation.LibreOffice --exact --source winget --accept-package-agreements --accept-source-agreements'
  IfFileExists "$PROGRAMFILES64\LibreOffice\program\soffice.exe" frontdesk_office_done
  IfFileExists "$PROGRAMFILES32\LibreOffice\program\soffice.exe" frontdesk_office_done

  MessageBox MB_YESNO|MB_ICONEXCLAMATION "LibreOffice was not installed. FrontDesk is installed and ready to use.$\r$\n$\r$\nOpen the LibreOffice download page?" IDNO frontdesk_office_declined
  ExecShell "open" "https://www.libreoffice.org/download/download-libreoffice/"
  Goto frontdesk_office_done
  frontdesk_office_declined:
  WriteRegDWORD SHCTX "${MANUPRODUCTKEY}" "LibreOfficeDeclined" 1
  frontdesk_office_done:
  ClearErrors
!macroend
