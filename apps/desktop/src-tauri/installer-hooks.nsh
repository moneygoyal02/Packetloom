; The hooks of the NSIS installer of Windows (Phase 12, subphase 12D; docs/phase-12-plan.md,
; section 4.5; docs/roadmap.md, D172, point C, and D174), inserted by the template of Tauri's
; CLI 2.13.0 where its `!ifmacrodef NSIS_HOOK_*` lines stand: PREINSTALL at the top of
; `Section Install`, before `CheckIfAppIsRunning` and the copy of the files; POSTINSTALL after
; the shortcuts and the registry keys; PREUNINSTALL at the top of `Section Uninstall`, before
; `CheckIfAppIsRunning` and before any file is deleted; POSTUNINSTALL after the files, the
; shortcuts and the keys are gone. `cargo xtask check-architecture` holds this file to those four
; macros, to the two programs it may start and to the one key it may remove.
;
; What the template does by itself, and what these hooks add:
; - The template's `CheckIfAppIsRunning` registers the main program with the Restart Manager and,
;   in a silent install, shuts it down by force. It knows nothing of the engine, a process of its
;   own, which holds `packetloom-engine.exe` open: the copy of the files would meet a file in use.
;   So the hooks ask the program to quit in order first (`--quit --now`: without the question,
;   every download at work paused and queued again, the engine taken down with the shell; with no
;   shell running, an engine left at work at the user's endpoint is asked to end) and wait for
;   both processes of this user to be gone, so that the template's check finds nothing running.
; - The template leaves `HKCU\Software\${MANUFACTURER}\${PRODUCTNAME}` (`${MANUPRODUCTKEY}`: the
;   folder it installed into as the default value) behind a silent uninstall (read at 12B). The
;   post-uninstall hook removes it, and the manufacturer's key where it holds nothing else, but
;   not while updating (`$UpdateMode`, set by `/UPDATE`, the updater's word of 12G): the template
;   keeps the shortcuts and the user's state then as well. The user's data, below
;   `%LOCALAPPDATA%\in.moneygoyal.packetloom`, is touched by no hook: the template's own box
;   "delete the application's data" is the one thing that removes it, and that is the user's.
; - The old uninstaller is run in place (`_?=`) by the reinstall page alone, in an interactive
;   install when the user chooses "uninstall before installing" (and in a passive one for a
;   reinstall of the same version); never in a silent install, where the files are overwritten
;   in place, and never in update mode. In that run its `$UpdateMode` is 0 and it does everything
;   a real uninstall does. So the quit in order is PREINSTALL's as well as PREUNINSTALL's, the
;   registration is made by POSTINSTALL of every install and taken back by PREUNINSTALL of every
;   real uninstall, and the two meet whatever the path: `unregister-browsers` before the files
;   go, `register-browsers` once the new files are in place.
; - `nsis_tauri_utils::FindProcessCurrentUser` pushes 0 when a process of the name runs for this
;   user and 1 when none does (nsis_tauri_utils 0.6.1, read at its source and against the cached
;   plugin on the development machine, 2027-01-02).
; - `$UpdateMode`, `${MANUPRODUCTKEY}`, `${MANUKEY}`, `${MAINBINARYNAME}` and `$INSTDIR` are the
;   template's own and are in scope where the macros are inserted.

!include "LogicLib.nsh"

; Asks a running copy of the user's to quit in order and waits up to thirty seconds for the shell
; and the engine to be gone. The launch that carries the word ends as soon as the running program
; has heard it (the second launch is handed to the first), or, with no program running, when an
; engine at the user's endpoint has ended: the wait is for the processes themselves.
!macro PACKETLOOM_QUIT_AND_WAIT
  ; The labels are named once per insertion, as the template names its own (`${__LINE__}` read
  ; at one line of the macro, not at each label's).
  !define PACKETLOOM_WAIT_ID ${__LINE__}
  ${If} ${FileExists} "$INSTDIR\${MAINBINARYNAME}.exe"
    nsExec::ExecToLog '"$INSTDIR\${MAINBINARYNAME}.exe" --quit --now'
    Pop $0
    DetailPrint "--quit --now ended with $0"
    StrCpy $1 0
    packetloom_wait_${PACKETLOOM_WAIT_ID}:
      nsis_tauri_utils::FindProcessCurrentUser "${MAINBINARYNAME}.exe"
      Pop $2
      nsis_tauri_utils::FindProcessCurrentUser "packetloom-engine.exe"
      Pop $3
      ${If} $2 <> 0
      ${AndIf} $3 <> 0
        Goto packetloom_gone_${PACKETLOOM_WAIT_ID}
      ${EndIf}
      IntOp $1 $1 + 1
      ${If} $1 >= 60
        DetailPrint "a process of the program is still running after thirty seconds; the installer's own check meets it"
        Goto packetloom_gone_${PACKETLOOM_WAIT_ID}
      ${EndIf}
      Sleep 500
      Goto packetloom_wait_${PACKETLOOM_WAIT_ID}
    packetloom_gone_${PACKETLOOM_WAIT_ID}:
  ${EndIf}
  !undef PACKETLOOM_WAIT_ID
!macroend

!macro NSIS_HOOK_PREINSTALL
  !insertmacro PACKETLOOM_QUIT_AND_WAIT
!macroend

!macro NSIS_HOOK_POSTINSTALL
  ; The bridge registered with the browsers of this user, for the browsers found; nothing for
  ; one that is not there; the exit code is logged and does not fail the installation (a
  ; browser's folder that refuses a write is the user's to look at, said in the installer's log
  ; and on the Browsers page).
  nsExec::ExecToLog '"$INSTDIR\packetloom-engine.exe" register-browsers'
  Pop $0
  DetailPrint "register-browsers ended with $0"
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  !insertmacro PACKETLOOM_QUIT_AND_WAIT
  ; Before the files go: the engine is still there to take the registration back.
  ${If} ${FileExists} "$INSTDIR\packetloom-engine.exe"
    nsExec::ExecToLog '"$INSTDIR\packetloom-engine.exe" unregister-browsers'
    Pop $0
    DetailPrint "unregister-browsers ended with $0"
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  ; The key of the publisher with the install folder as its value, which the template leaves
  ; behind a silent uninstall; not while updating, when the template keeps the user's state too.
  ${If} $UpdateMode <> 1
    DeleteRegKey HKCU "${MANUPRODUCTKEY}"
    DeleteRegKey /ifempty HKCU "${MANUKEY}"
  ${EndIf}
!macroend
