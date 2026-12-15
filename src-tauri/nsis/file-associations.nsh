; Register Lattice.tex in .tex\OpenWithProgids so users who already picked
; another default .tex editor still see Lattice in Explorer's "Open with" menu.
!macro NSIS_HOOK_POSTINSTALL
  WriteRegStr HKCU "Software\Classes\.tex\OpenWithProgids" "Lattice.tex" ""
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  DeleteRegValue HKCU "Software\Classes\.tex\OpenWithProgids" "Lattice.tex"
  DeleteRegKey /ifempty HKCU "Software\Classes\.tex\OpenWithProgids"
!macroend
