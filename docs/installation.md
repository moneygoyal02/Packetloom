# Installing Packetloom

| | |
|---|---|
| What this is | How Packetloom is installed, upgraded and removed on Windows, Linux and macOS; what each installer does and does not do; how the browser extension and its bridge are registered; how the tools for media are put in place on Linux and macOS; and what is unsigned until the owner's certificates land |
| Written | Phase 12, subphase 12D, 2027-01-02 (the bundles of 12B as ci #152 and #153 built them; `docs/phase-12-plan.md`, sections 3, 4.2 and 4.5; `docs/roadmap.md`, D172, D173 and D174). The package names are those of ci #153; the `.deb`'s name and dependencies are what Tauri's bundler 2.13 writes into its control file; the subcommands and the first-start registration are 12D's |
| Status of the packages | Built by the workflow on every run and kept with the run for seven days; **unsigned** on every system until the owner's certificates (section 5). Windows is supported; Linux and macOS are built and tested by the jobs, not supported (`README.md`, the status) |
| Where your data lives | Unchanged by any of this: the `README.md` section of that name. No installer and no uninstaller touches your downloads, your database or your settings, with one exception you tick yourself (section 2) |

## 1. What is installed, on each system

| | Windows | Linux | macOS |
|---|---|---|---|
| The package | `Packetloom_<version>_x64-setup.exe`: the NSIS installer, for the current user, needing no administrator. Beside it `Packetloom_<version>_x64_en-US.msi`, the same programs as an MSI for an administrator who deploys to a machine; it is built as an artefact and not install-tested by a job | `Packetloom_<version>_amd64.deb` for Debian and Ubuntu and what derives from them; `Packetloom-<version>-1.x86_64.rpm` for Fedora and its kin, built by the workflow and **not yet installed by any job**; `Packetloom_<version>_amd64.AppImage`, which runs from wherever it is put, on any distribution with the libraries below | `Packetloom_<version>_aarch64.dmg`: the bundle `Packetloom.app` on an image, for Apple silicon, macOS 14 or later (`docs/roadmap.md`, D167) |
| Where it goes | `%LOCALAPPDATA%\Packetloom` (the installer's default; another folder with `/D=`); a shortcut in the Start menu and one on the desktop; the uninstaller `uninstall.exe` beside the programs; an entry in "Apps" of Settings | The `.deb` and the `.rpm`: the four programs in `/usr/bin`, the extension's packages in `/usr/lib/Packetloom/extensions`, `Packetloom.desktop` in `/usr/share/applications`, the icons under `/usr/share/icons/hicolor`. The AppImage: nothing; it runs where it is, and holds the same layout inside (`usr/bin`, `usr/lib/Packetloom`) | `Packetloom.app`, which you drag to Applications, or to any folder: the four programs in `Contents/MacOS`, the extension's packages in `Contents/Resources/extensions` |
| The four programs | `packetloom.exe` (the window), `packetloom-engine.exe` (the engine, a process of its own), `packetloom-cli.exe` (the command-line client), `packetloom-bridge.exe` (what a browser starts for the extension), side by side | The same four without the suffix, side by side in `/usr/bin` | The same four in `Contents/MacOS` |
| The extension's packages | `extensions\chrome`, `extensions\edge`, `extensions\firefox` beside the programs | `/usr/lib/Packetloom/extensions/<browser>` | `Contents/Resources/extensions/<browser>` |
| What the system must have | Windows 10 or 11, 64-bit; Microsoft's WebView2 runtime, which every current Windows 10 and 11 has. Where a machine has none, the installer fetches the bootstrapper from Microsoft's site: the one address the installer reaches, and only then | A desktop session (X11 or Wayland); the `.deb` names `libwebkit2gtk-4.1-0`, `libgtk-3-0` and `libayatana-appindicator3-1` (the tray) as its dependencies, which `apt` installs with it (Tauri's bundler writes them from what the build machine had; `dpkg-deb -I` shows them); the AppImage carries GTK and WebKitGTK inside it and needs FUSE 2 to run as a file, or runs extracted (section 2) | macOS 14 or later on Apple silicon. An Intel Mac gets no bundle from this workflow |
| Your data | `%LOCALAPPDATA%\in.moneygoyal.packetloom`: the database and the settings (below `data`), the log, the manifests of the bridge (`data\browsers`); your downloads where you chose | `~/.local/share/in.moneygoyal.packetloom`, `~/.local/state/in.moneygoyal.packetloom`, `~/.cache/in.moneygoyal.packetloom` (or what `XDG_DATA_HOME`, `XDG_STATE_HOME` and `XDG_CACHE_HOME` name); your downloads where you chose | `~/Library/Application Support/in.moneygoyal.packetloom`, `~/Library/Logs/in.moneygoyal.packetloom`, `~/Library/Caches/in.moneygoyal.packetloom`; your downloads where you chose |

Everything is per user. No installer writes to the machine's hive, to `/usr` on your behalf beyond what `dpkg` or `rpm` does as root with the package's own files, or to `/Applications` for other users; the bridge's registration, the shortcuts and the keys are the user's own (`docs/roadmap.md`, D172, point C).

## 2. Installing, upgrading, removing

### 2.1 Windows

**Install.** Double-click the installer and follow its pages, or, from a script, run it silently: `Packetloom_<version>_x64-setup.exe /S`, with `/D=C:\another\folder` as the last argument where another folder is wanted (no quotes around the path, even with spaces: NSIS reads `/D=` to the end of the line). The installer copies the programs and the extension's packages, writes the shortcuts and the entry in "Apps", and registers the bridge with the browsers it finds for you (section 3). Nothing needs an administrator.

**Upgrade.** Run the newer installer over the installed one. A running Packetloom is asked to quit in order first: its downloads at work are paused and queued again, the engine ends after the window, and they resume at the next start; the installer waits for both processes before it copies a file. In the installer's own pages you may choose "uninstall before installing" (the default, which runs the old uninstaller first: your data stays, unless you tick its box) or "do not uninstall" (the files are replaced in place). A silent upgrade (`/S`) replaces the files in place and asks nothing. Downgrading to an older version is refused silently and asks in the pages.

**Remove.** "Apps" in Settings, or `uninstall.exe /S` from the folder of the programs. The uninstaller asks the running program to quit in order, takes the bridge's registration back from every browser it registered, removes the programs, the shortcuts, the entry in "Apps" and the keys it wrote under `HKEY_CURRENT_USER\Software`. **It leaves your data**: the database, the settings, the log and your downloads. The one exception is the box "delete the application's data" on its page, which a silent uninstall never ticks; tick it and the folder `%LOCALAPPDATA%\in.moneygoyal.packetloom` goes with the programs. Your downloaded files are never touched by either. A copy that was installed and never run has no data: the manifests go with the registration, and the folder `%LOCALAPPDATA%\in.moneygoyal.packetloom`, which held nothing but them, goes too (a folder that holds anything stays).

**The MSI.** `msiexec /i Packetloom_<version>_x64_en-US.msi /qn` installs for the machine, which needs an administrator, and registers nothing with the browsers at install: an MSI has no hook of ours. The first start of Packetloom by each user registers the bridge for the browsers it finds (section 3). The MSI is built so that a deployment has it; the jobs test the NSIS installer alone.

### 2.2 Linux

**The `.deb`.** `sudo apt install ./Packetloom_<version>_amd64.deb` (which brings the libraries the package names, WebKitGTK 4.1 and GTK 3 among them), or `sudo dpkg -i Packetloom_<version>_amd64.deb` followed by `sudo apt --fix-broken install` where a library is missing. Upgrade by installing the newer package the same way, with Packetloom closed (a running copy keeps the old engine open until it quits; quit it from the tray first, or the next start finds the new programs anyway). Remove with `sudo apt remove packetloom` (the package's name, as Tauri's bundler writes it from the product's), or `sudo dpkg -r packetloom`; `--purge` removes the package's configuration as well, of which there is none. The package has **no script of its own**: nothing runs as root but `dpkg`'s own copy of the files, and nothing is registered with any browser at install (section 3 says what is, and when). Your data in your home folder is not touched by any of this.

**The `.rpm`.** `sudo dnf install ./Packetloom-<version>-1.x86_64.rpm` on Fedora and its kin. The workflow builds it on every run and no job has installed it yet: it is offered as what it is, the same programs packaged for `rpm`, with the same layout as the `.deb` and the same absence of scripts. Say so in an issue if it does not install.

**The AppImage.** `chmod +x Packetloom_<version>_amd64.AppImage` and run it. It mounts itself with FUSE 2 (`libfuse2` on Ubuntu 22.04 and later, where it is no longer installed by default: `sudo apt install libfuse2t64` or `libfuse2`); without FUSE, `./Packetloom_<version>_amd64.AppImage --appimage-extract-and-run` runs it extracted, which is what the workflow's runners do. Upgrade by replacing the file; remove by deleting it. The AppImage is not integrated into the menu by itself; a tool such as AppImageLauncher does that, and is not needed.

### 2.3 macOS

**Install.** Open `Packetloom_<version>_aarch64.dmg` and drag `Packetloom.app` to Applications, or to any folder of yours. The image carries no licence sheet (the licences are in the repository and in the bundle). The first start is refused by Gatekeeper until the bundle is signed and notarised (section 5 says how to open it anyway).

**Upgrade.** Quit Packetloom (the tray's Quit, or `packetloom --quit` from a terminal; its downloads at work are paused and resume at the next start), replace the bundle with the newer one, start it.

**Remove.** Before the bundle goes to the Trash, take the bridge's registration back on the Browsers page, or run `/Applications/Packetloom.app/Contents/MacOS/packetloom-engine unregister-browsers`: the manifests in your Library would otherwise name a program that is gone, and each browser would say the bridge is missing until they are removed (section 3). Then move `Packetloom.app` to the Trash. Your data under `~/Library` stays (section 1's table; section 7 removes it by hand).

## 3. The browser extension and the bridge

The extension lives in your browser and speaks to Packetloom through the bridge, a small program the browser starts by itself, never the other way round (`README.md`; `docs/api.md`, section 1.18 and on). For the browser to find the bridge, a manifest naming it must be where the browser looks: on Windows a value under `HKEY_CURRENT_USER\Software\<vendor>\NativeMessagingHosts\in.moneygoyal.packetloom` pointing at a file in Packetloom's data folder; on Linux and macOS a file `in.moneygoyal.packetloom.json` in the browser's own folder for such hosts. That is the registration. It is always yours alone, per user: Packetloom registers for the user who runs it and for nobody else (`docs/roadmap.md`, D172, point C).

**Who registers, on each system** (D174, the first amendment):

| | Registered by | Taken back by |
|---|---|---|
| Windows, the NSIS installer | The installer, at the end of every install and upgrade, for the browsers it finds installed for you: Chrome, Edge, Brave, Firefox (the first start registers as well, which changes nothing: the same manifests) | The uninstaller, before it removes the programs |
| Windows, the MSI | Packetloom itself, once, at its first start from that place, as on Linux and macOS; or `packetloom-engine.exe register-browsers` by hand | The Browsers page, or `packetloom-engine.exe unregister-browsers`, before an uninstall |
| Linux, the `.deb` and the `.rpm`; the AppImage; macOS, the `.dmg` | Packetloom itself, once, at its first start from that place, for the browsers it finds; the Browsers page says so and shows each browser's state | The Browsers page, or `packetloom-engine unregister-browsers` run from the folder of the programs (`/usr/bin`, the AppImage extracted, `Contents/MacOS`), before the package is purged, the AppImage deleted or the bundle trashed |

`packetloom-engine register-browsers` and `unregister-browsers` are the same registration the Browsers page makes, without the window: `--browser chrome|edge|brave|firefox` limits them to one or several browsers; without it, every browser found. They print one line per browser (registered, removed, skipped where no sign of the browser is found, or failed with the system's words) and end with 0 unless a browser failed. They start no service and need no running Packetloom.

**After a purge or a deletion without taking the registration back** (Linux, macOS): each browser still finds a manifest that names `/usr/bin/packetloom-bridge`, or a bridge inside a bundle that is gone. The browser cannot start it, the extension says the bridge is missing, and nothing else happens: no error reaches you but that word. Either install Packetloom again, whose first start rewrites the manifests, or delete the files by hand (section 7 names them).

**Loading the extension.** The extension is not in any store yet (`docs/roadmap.md`, D152): it is loaded unpacked from the folder installed beside the programs (section 1's table).

- Chrome, Edge, Brave: open `chrome://extensions` (`edge://extensions`, `brave://extensions`), switch on developer mode, choose "Load unpacked" and pick the browser's folder under `extensions` (`chrome` for Chrome and Brave, `edge` for Edge). The extension's identifier is fixed by its key (`fgjcnmflifiimjdbalikfhmbafimdcbf`), so the bridge's manifest, which names that identifier, matches whatever machine it is loaded on.
- Firefox: `about:debugging#/runtime/this-firefox`, "Load Temporary Add-on", pick `manifest.json` in the `firefox` folder. A temporary add-on is gone when Firefox closes; a permanent one needs the owner's signing by Mozilla, which is not done yet.

Then open the Browsers page of Packetloom: it shows, for each browser, whether the bridge is registered and whether the extension has reached it.

## 4. The tools for media: yt-dlp, FFmpeg and Deno

Packetloom downloads media from a page through yt-dlp, turns and joins the streams with FFmpeg and FFprobe, and runs the scripts some sites require through a JavaScript runtime, Deno (`docs/roadmap.md`, D135; `README.md`, Phase 8). None of the three is in any package of Packetloom's (D172, point D): they are fetched on request on Windows, and put in place by you on Linux and macOS.

**Windows.** The Media page offers each tool; on your word Packetloom fetches it from the project's own release on GitHub, at the version it is pinned to, checks the file against the digest the project published, and keeps it under its own data folder (`%LOCALAPPDATA%\in.moneygoyal.packetloom\tools\<tool>\<version>`). Nothing is fetched without your word, and the installer fetches none of it. The pins today: yt-dlp 2026.12.12, Deno 2.9.10 (to be re-decided by October 2027, when its maintenance ends), FFmpeg 9.1 (an LGPL build of the FFmpeg-Builds project; the re-pin dated in `docs/roadmap.md`, section 2.1). A copy of your own on the `PATH` is used as well, where it is new enough (the floors below).

**Linux and macOS.** The fetch is built for the Windows assets alone (`crates/media-manager/src/tools/pins.rs`). Put the three on your `PATH`, or name your own copies on the Media page, at or above the versions Packetloom accepts:

| Tool | The lowest version used | How to put it in place |
|---|---|---|
| yt-dlp | 2025.12.00 | `pipx install yt-dlp` (any distribution, macOS with pipx), `brew install yt-dlp` (macOS), or the binary from the project's releases made executable on your `PATH`; the distribution's own package where it is recent enough (`apt` often is not: check `yt-dlp --version`) |
| FFmpeg and FFprobe | 4.4 | `sudo apt install ffmpeg` (Debian, Ubuntu), `sudo dnf install ffmpeg` (Fedora, with RPM Fusion), `brew install ffmpeg` (macOS); both programs come together. Which build you use is yours: Packetloom's own rule of "LGPL, never GPL" is for what it would bundle, which is nothing, not for your copy |
| A JavaScript runtime | Deno 2.9.8; or Node.js 22.0.0, or QuickJS-NG 0.12.0, where one of those is found instead | `curl -fsSL https://deno.land/install.sh \| sh` or `brew install deno`; Node 22 from your distribution or `nodejs.org`; QuickJS-NG from its releases. yt-dlp asks for Deno 2.9.8 or later for its own scripts; the other two are accepted for what they can do |

Packetloom looks for each on the `PATH` it starts with (a program started from the menu gets the session's `PATH`, which may lack `~/.local/bin` or Homebrew's folder: name the copy on the Media page then) and shows what it found, with its version, on that page; `packetloom-cli --json request tools.list` prints the same answer of the engine (`docs/api.md`, section 1.30). A copy below the floor is reported as too old and not used.

## 5. Unsigned programs, until the owner's certificates

Nothing of Packetloom is signed yet (`docs/roadmap.md`, D172, point A): no Authenticode signature on Windows, no Developer ID and no notarisation on macOS, no signature on the Linux packages. The systems say so in their own ways, and each can be answered; the SHA-256 of each bundle is printed on the summary page of the run of the workflow that built it (`scripts/bundle.ps1`), so that what you run can be compared with what was built.

- **Windows.** SmartScreen shows "Windows protected your PC" for the installer: "More info", then "Run anyway". The same for the first start of an unsigned program downloaded from a browser, whose mark of the web the installer's own files do not carry (they were written by the installer, not downloaded). Nothing else is needed; no setting is changed.
- **macOS.** Gatekeeper refuses a bundle from an unidentified developer: "Packetloom.app cannot be opened because the developer cannot be verified", or, on macOS 15, "Apple could not verify ... is free of malware". Open System Settings, Privacy & Security, scroll to the refusal, "Open Anyway", and confirm once; or, in a terminal, `xattr -d com.apple.quarantine /Applications/Packetloom.app` before the first start. The programs inside are signed with the signature of nobody (the linker's ad-hoc signature, which Apple silicon requires of every program), which is what the refusal reads.
- **Linux.** A `.deb` or `.rpm` installed from a file is not checked against any key; `apt` says "WARNING: The following packages cannot be authenticated" only for a repository, which this is not. The AppImage is a file; `chmod +x` is the whole of it.

When the signing lands (Phase 12, subphase 12G, on the owner's certificate and account): the installer of Windows signed, the bundle of macOS signed with a Developer ID and notarised, so that the warnings above go; and the updater, off by default, verifies what it fetches against the owner's key (D172, point E).

## 6. What reaches the network

The program reaches what `README.md` says and nothing else: the source of each of your downloads (or the proxy you named), the projects' releases on GitHub for a tool you asked for (Windows), and the update check's one address only if you switch it on (`docs/roadmap.md`, row 36; off by default). The Windows installer reaches Microsoft's site for the WebView2 bootstrapper where a machine has no runtime, and nothing else; the packages of Linux and the image of macOS reach nothing. There is no telemetry, no account and no project server.

## 7. Removing everything by hand

What each system keeps of Packetloom, for a removal by hand or a check that the uninstall left nothing:

| | Windows | Linux | macOS |
|---|---|---|---|
| The programs | `%LOCALAPPDATA%\Packetloom` (or the folder chosen with `/D=`) | `/usr/bin/packetloom*`, `/usr/lib/Packetloom`, `/usr/share/applications/Packetloom.desktop`, `/usr/share/icons/hicolor/*/apps/packetloom.png` (the package's, removed by `apt remove`); the AppImage file | `Packetloom.app` |
| The installer's keys and shortcuts | `HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Uninstall\Packetloom`, `HKEY_CURRENT_USER\Software\Money Goyal\Packetloom`; the shortcuts in the Start menu and on the desktop (the uninstaller removes all of these) | none | none |
| Your data | `%LOCALAPPDATA%\in.moneygoyal.packetloom` (its `data` folder holds the database, the manifests of the bridge below `browsers`, and the file `browsers-registered-from`, the mark of the first start's registration: the bridge it registered) | `~/.local/share/in.moneygoyal.packetloom`, `~/.local/state/in.moneygoyal.packetloom`, `~/.cache/in.moneygoyal.packetloom` | `~/Library/Application Support/in.moneygoyal.packetloom`, `~/Library/Logs/in.moneygoyal.packetloom`, `~/Library/Caches/in.moneygoyal.packetloom`; and what the system keeps by the identifier: `~/Library/Preferences/in.moneygoyal.packetloom.plist`, `~/Library/Saved Application State/in.moneygoyal.packetloom.savedState`, `~/Library/WebKit/in.moneygoyal.packetloom`, `~/Library/HTTPStorages/in.moneygoyal.packetloom*` |
| The bridge's manifests | The values `HKEY_CURRENT_USER\Software\Google\Chrome\NativeMessagingHosts\in.moneygoyal.packetloom` (Chrome and Brave), `...\Software\Microsoft\Edge\NativeMessagingHosts\in.moneygoyal.packetloom`, `...\Software\Mozilla\NativeMessagingHosts\in.moneygoyal.packetloom`, each pointing at a file under `%LOCALAPPDATA%\in.moneygoyal.packetloom\data\browsers` | `~/.config/google-chrome/NativeMessagingHosts/in.moneygoyal.packetloom.json`, `~/.config/microsoft-edge/NativeMessagingHosts/...`, `~/.config/BraveSoftware/Brave-Browser/NativeMessagingHosts/...`, `~/.mozilla/native-messaging-hosts/in.moneygoyal.packetloom.json` | `~/Library/Application Support/Google/Chrome/NativeMessagingHosts/in.moneygoyal.packetloom.json`, `.../Microsoft Edge/NativeMessagingHosts/...`, `.../BraveSoftware/Brave-Browser/NativeMessagingHosts/...`, `.../Mozilla/NativeMessagingHosts/...` |
| The engine's door while it runs | A named pipe, gone with the process | `$XDG_RUNTIME_DIR/in.moneygoyal.packetloom/`, gone at logout | `/tmp/in.moneygoyal.packetloom.<your uid>/`, cleared by the system |
| The tools fetched on request | `%LOCALAPPDATA%\in.moneygoyal.packetloom\tools` | none (yours, on the `PATH`) | none (yours, on the `PATH`) |

Your downloaded files are wherever you put them and are never part of any of this.

