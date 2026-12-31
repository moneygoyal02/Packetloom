# The endings list of row 4 (Decision M) against the published lists (Phase 11, subphase 11F)

The list of the engine, `RUNS_WHEN_OPENED` in `crates/download-engine/src/naming.rs` (the file
types that run when they are opened: programs, scripts, installers and shortcuts; Phase 5B, step
8, docs/roadmap.md, D93), compared line by line with the three published lists the plan names
(docs/phase-11-plan.md, section 4.12), on 2026-12-30. The lists were read from their sources by a
script of the day and are copied here as read, so that the comparison can be made again; the
differences are put to the owner in D169, and the list is amended on the owner's word and not
before.

## The sources

- **Chromium**, the file types it handles with care: `components/safe_browsing/content/resources/download_file_types/download_file_types.asciipb`
  of `chromium/src` at `main` (commit `a8614dc35759`, 2026-12-30; the file says `version_id: 70`).
  Every `file_types` entry whose `danger_level` is `DANGEROUS` or `ALLOW_ON_USER_GESTURE` on at
  least one platform is counted; one that is `NOT_DANGEROUS` everywhere is not. 228 endings.
- **Firefox**, the extensions it treats as executable: `sExecutableExts` in
  `xpcom/io/nsLocalFileCommon.cpp` of `mozilla-firefox/firefox` at `main` (commit `f60f4c555857`,
  2026-12-30). 115 endings. (The reputation service's `kBinaryFileExtensions` of
  `toolkit/components/reputationservice/ApplicationReputation.cpp`, 379 endings, is Chromium's
  list carried over, and is not compared a second time.)
- **Windows**, the kinds of file its Attachment Manager labels high risk: the list of the
  support article "Information about the Attachment Manager in Microsoft Windows" (KB 883260) as
  the article carried it until 2025 (the copy of 2025-03-11 at web.archive.org; the article of
  today no longer prints the list). 71 endings.

## Row 4's list (74 endings)

`ahk` `app` `appimage` `appinstaller` `application` `appref-ms` `appx` `appxbundle` `bash` `bat` `chm` `cmd` `com` `command` `cpl` `csh` `deb` `desktop` `diagcab` `exe` `gadget` `hta` `inetloc` `inf` `jar` `jnlp` `js` `jse` `ksh` `library-ms` `lnk` `mpkg` `msc` `msh` `msi` `msix` `msixbundle` `msp` `msu` `pif` `pkg` `pl` `ps1` `psd1` `psm1` `py` `pyw` `pyz` `rb` `reg` `rpm` `run` `scf` `scr` `sct` `search-ms` `searchconnector-ms` `settingcontent-ms` `sh` `terminal` `url` `vb` `vba` `vbe` `vbs` `webloc` `website` `ws` `wsc` `wsf` `wsh` `xbap` `xll` `zsh`

## Chromium (228)

`accda` `accdb` `accde` `accdr` `action` `ad` `ade` `adp` `apk` `app` `applescript` `application` `appref-ms` `appx` `appxbundle` `as` `asp` `asx` `atloc` `bas` `bash` `bat` `bgi` `caction` `cdr` `cer` `cfg` `chi` `chm` `class` `cmd` `com` `command` `configprofile` `cpgz` `cpi` `cpl` `crt` `crx` `csh` `dart` `dc42` `deb` `definition` `der` `desktop` `dex` `diagcab` `diagcfg` `diagpkg` `diskcopy42` `dll` `dmg` `dmgpart` `dng` `drv` `dvdr` `dylib` `efi` `eml` `exe` `fileloc` `fon` `ftploc` `fxp` `gadget` `grp` `hlp` `hta` `htt` `img` `imgpart` `inetloc` `inf` `ini` `ins` `internetconnect` `inx` `iqy` `isp` `isu` `jar` `jnlp` `job` `js` `jse` `ksh` `library-ms` `lnk` `local` `mad` `maf` `mag` `mam` `manifest` `maq` `mar` `mas` `mat` `mau` `mav` `maw` `mda` `mdb` `mde` `mdt` `mdw` `mdz` `mht` `mhtml` `mmc` `mobileconfig` `mof` `mpkg` `msc` `msg` `msh` `msh1` `msh1xml` `msh2` `msh2xml` `mshxml` `msi` `msix` `msixbundle` `msp` `mst` `ndif` `networkconnect` `ocx` `ops` `osas` `osax` `out` `oxt` `paf` `partial` `pax` `pcd` `pet` `pif` `pkg` `pl` `plg` `prf` `prg` `ps1` `ps1xml` `ps2` `ps2xml` `psc1` `psc2` `psm1` `pst` `pup` `py` `pyc` `pyd` `pyo` `pyw` `pyz` `pyzw` `rb` `reg` `rels` `rgs` `rpm` `run` `scf` `scpt` `scptd` `scr` `sct` `search-ms` `seplugin` `service` `settingcontent-ms` `sh` `shar` `shb` `shs` `slk` `slp` `smi` `sparsebundle` `sparseimage` `spl` `swf` `sys` `tcsh` `toast` `u3p` `udif` `url` `vb` `vbe` `vbs` `vbscript` `vdx` `vsd` `vsdm` `vsdx` `vsmacros` `vss` `vssm` `vssx` `vst` `vstm` `vstx` `vsw` `vsx` `vtx` `webloc` `website` `wflow` `workflow` `ws` `wsc` `wsf` `wsh` `xbap` `xip` `xll` `xml` `xnk` `xrm-ms` `xsd` `xsl`

## Firefox (115)

`accda` `accdb` `accde` `accdr` `ad` `ade` `adp` `afploc` `air` `app` `appcontent-ms` `application` `appref-ms` `appx` `appxbundle` `asp` `atloc` `bas` `bat` `cer` `chm` `cmd` `com` `command` `cpl` `crt` `der` `diagcab` `exe` `fileloc` `ftploc` `fxp` `hlp` `hta` `inetloc` `inf` `ins` `isp` `jar` `jnlp` `js` `jse` `library-ms` `lnk` `mad` `maf` `mag` `mam` `maq` `mar` `mas` `mat` `mau` `mav` `maw` `mda` `mdb` `mde` `mdt` `mdw` `mdz` `msc` `msh` `msh1` `msh1xml` `msh2` `msh2xml` `mshxml` `msi` `msix` `msixbundle` `msp` `mst` `ops` `pcd` `pif` `plg` `prf` `prg` `pst` `reg` `scf` `scr` `sct` `search-ms` `searchconnector-ms` `settingcontent-ms` `shb` `shs` `terminal` `url` `vb` `vbe` `vbs` `vdx` `vsd` `vsdm` `vsdx` `vsmacros` `vss` `vssm` `vssx` `vst` `vstm` `vstx` `vsw` `vsx` `vtx` `webloc` `ws` `wsc` `wsf` `wsh` `xll` `xrm-ms`

## Windows (71)

`ade` `adp` `app` `asp` `bas` `bat` `cer` `chm` `cmd` `com` `cpl` `crt` `csh` `exe` `fxp` `hlp` `hta` `inf` `ins` `isp` `its` `js` `jse` `ksh` `lnk` `mad` `maf` `mag` `mam` `maq` `mar` `mas` `mat` `mau` `mav` `maw` `mda` `mdb` `mde` `mdt` `mdw` `mdz` `msc` `msi` `msp` `mst` `ops` `pcd` `pif` `prf` `prg` `pst` `reg` `scf` `scr` `sct` `shb` `shs` `tmp` `url` `vb` `vbe` `vbs` `vsmacros` `vss` `vst` `vsw` `ws` `wsc` `wsf` `wsh`

## The differences

**In all three published lists and not in row 4 (39):**
`ade` `adp` `asp` `bas` `cer` `crt` `fxp` `hlp` `ins` `isp` `mad` `maf` `mag` `mam` `maq` `mar` `mas` `mat` `mau` `mav` `maw` `mda` `mdb` `mde` `mdt` `mdw` `mdz` `mst` `ops` `pcd` `prf` `prg` `pst` `shb` `shs` `vsmacros` `vss` `vst` `vsw`

**In two of the three and not in row 4 (26):**
`accda` `accdb` `accde` `accdr` `ad` `atloc` `der` `fileloc` `ftploc` `msh1` `msh1xml` `msh2` `msh2xml` `mshxml` `plg` `vdx` `vsd` `vsdm` `vsdx` `vssm` `vssx` `vstm` `vstx` `vsx` `vtx` `xrm-ms`

**In Chromium alone and not in row 4 (98):**
`action` `apk` `applescript` `as` `asx` `bgi` `caction` `cdr` `cfg` `chi` `class` `configprofile` `cpgz` `cpi` `crx` `dart` `dc42` `definition` `dex` `diagcfg` `diagpkg` `diskcopy42` `dll` `dmg` `dmgpart` `dng` `drv` `dvdr` `dylib` `efi` `eml` `fon` `grp` `htt` `img` `imgpart` `ini` `internetconnect` `inx` `iqy` `isu` `job` `local` `manifest` `mht` `mhtml` `mmc` `mobileconfig` `mof` `msg` `ndif` `networkconnect` `ocx` `osas` `osax` `out` `oxt` `paf` `partial` `pax` `pet` `ps1xml` `ps2` `ps2xml` `psc1` `psc2` `pup` `pyc` `pyd` `pyo` `pyzw` `rels` `rgs` `scpt` `scptd` `seplugin` `service` `shar` `slk` `slp` `smi` `sparsebundle` `sparseimage` `spl` `swf` `sys` `tcsh` `toast` `u3p` `udif` `vbscript` `wflow` `workflow` `xip` `xml` `xnk` `xsd` `xsl`

**In Firefox alone and not in row 4 (3):** `afploc` `air` `appcontent-ms`

**In Windows alone and not in row 4 (2):** `its` `tmp`

**In row 4 and in none of the three (7):** `ahk` `appimage` `appinstaller` `msu` `psd1` `vba` `zsh` — the endings
of Linux, of macOS and of the newer Windows that the lists do not carry; every other ending of
row 4 is in at least one of the three.

## The reading, by Decision M's own rule

Row 4 takes what starts a program, what a program the system or the user has installed runs,
what installs something, and what sends whoever opens it somewhere else; and leaves out a
document that can hold macros, an archive and the image of a disk, since opening one of those
shows what it holds and runs nothing by itself. Read by that rule, the differences fall into
four kinds:

1. **Kinds the rule covers and the list lacks** (put to the owner to add): `hlp` (WinHelp, with
   macros of its own), `shb` and `shs` (shell scrap objects, which run what they embed), `pcd`
   (a compiled script of Visual Test), `prg` and `fxp` (a FoxPro program, source and compiled),
   `ins` and `isp` (Internet settings, applied when opened), `mst` (a transform of an installer,
   beside `msp`), `ops` (Office profile settings, applied when opened), `vsmacros` (a macro
   project of Visual Studio), `cer`, `crt` and `der` (a certificate: opening one starts the
   import of the system), `xrm-ms` (a licence of Windows, installed when opened),
   `appcontent-ms` (a content package of Windows), `fileloc`, `ftploc`, `afploc` and `atloc`
   (the location files of macOS, beside `webloc` and `inetloc`, which are in), `msh1`, `msh2`,
   `mshxml`, `msh1xml` and `msh2xml` (the first names of PowerShell, beside `msh`, which is in),
   `ps1xml`, `ps2`, `ps2xml`, `psc1` and `psc2` (the other files of PowerShell, beside `ps1`),
   `scpt`, `scptd` and `applescript` (AppleScript), `workflow`, `wflow`, `action` and `caction`
   (Automator), `mobileconfig` and `configprofile` (profiles, installed when opened), `pyzw`
   (beside `pyz`), `tcsh` (beside `csh`), `air` (an installer of Adobe AIR), `crx` and `oxt`
   (extensions, installed after a prompt), `apk` (a package, installed where a phone or an
   emulator is at hand), `pet`, `pup`, `slp`, `paf` and `u3p` (packages of distributions and of
   portable programs, beside `deb`, `rpm` and `run`), `efi` (a program of the firmware).
2. **Documents that can hold macros**, which the rule leaves out as it leaves out `doc` and
   `xls`: the Access family (`mdb`, `mde`, `mda`, `mdt`, `mdw`, `mdz`, `ade`, `adp`, `accda`,
   `accdb`, `accde`, `accdr`, `mad`, `maf`, `mag`, `mam`, `maq`, `mar`, `mas`, `mat`, `mau`,
   `mav`, `maw`, `ad`) and the Visio family (`vsd`, `vsdm`, `vsdx`, `vss`, `vssm`, `vssx`, `vst`,
   `vstm`, `vstx`, `vsw`, `vsx`, `vtx`, `vdx`). All three lists carry most of the Access family,
   since Access runs a macro named `AutoExec` when a database opens, with no protected view in
   the Access of old; for the owner to weigh against the rule.
3. **Archives and images of disks**, which the rule leaves out: `dmg`, `dmgpart`, `img`,
   `imgpart`, `smi`, `sparsebundle`, `sparseimage`, `toast`, `udif`, `ndif`, `dc42`,
   `diskcopy42`, `dvdr`, `cpgz`, `pax`, `xip`, `shar`, `partial`.
4. **What does not run when it is opened**, whatever the lists say of it: libraries and
   drivers a program loads (`dll`, `ocx`, `sys`, `drv`, `pyd`, `dylib`, `cpi`, `fon`, `bgi`,
   `class`, `dex`, `pyc`, `pyo`, `out`), the files Chromium calls dangerous for being dropped
   beside a program (`cfg`, `ini`, `local`, `manifest`, `dng`; `scf` of that set is in row 4 for
   its own reason), text and data (`xml`, `xsd`, `xsl`, `rels`, `asp`, `bas`, `htt`, `inx`,
   `isu`, `rgs`, `mof`, `job`, `grp`, `mmc`, `service`, `definition`, `seplugin`, `osas`, `osax`,
   `internetconnect`, `networkconnect`, `diagcfg`, `diagpkg`, `plg`, `prf`, `pst`, `msg`, `eml`,
   `mht`, `mhtml`, `iqy`, `slk`, `xnk`, `cdr`, `chi`, `dart`, `as`, `asx`, `vbscript`, `swf`,
   `spl`, `its`, `tmp`). Of these, `iqy` (a web query of Excel) and `slk` (a symbolic-link
   spreadsheet) are data that Excel opens with a prompt before it fetches the query's address or
   runs the sheet's DDE; the lists carry them for that reason, and they stay out of row 4 as
   documents a program asks about first, noted here after the audit of `33642b1` (D171 may say
   otherwise).

Nothing of row 4 was amended by this comparison itself; D169 put kind 1 to the owner, with
kind 2 as a question, and the list followed the owner's word.

## The owner's word (D169, 2026-12-30)

Kind 1, the fifty-one, added to `RUNS_WHEN_OPENED` (the list is 125 endings); kinds 2, 3 and 4
kept out by Decision M's rule; the seven of row 4 that no published list carries kept. With the
fifty-one in, every ending of the three lists that is not in row 4 is a document that can hold
macros, an archive or the image of a disk, or a kind that does not run when it is opened.
