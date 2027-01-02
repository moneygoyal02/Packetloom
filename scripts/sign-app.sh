#!/usr/bin/env bash
# The bundle of 12B signed with the signature of nobody ("-", ad hoc) and the entitlements of one
# reading of the App Sandbox, from the inside out (Phase 12, subphase 12C; docs/phase-12-plan.md,
# section 4.4; docs/roadmap.md, D172, point J). Ad-hoc signing is enough for the kernel to enforce
# the sandbox: the entitlements travel in the signature, whoever signed. Never `--deep`: a deep
# signature would give every nested program the outer entitlements, and the engine must carry
# `inherit` alone while the client and the bridge carry none.
#
# Usage: sign-app.sh <Packetloom.app> <with-net|no-net> <folder of the entitlements>
#
# Ends with 0 when every signature was made and the bundle verifies strictly; the entitlements of
# each program are printed back as the kernel will read them.
set -euo pipefail

if [ "$#" -ne 3 ]; then
  echo "usage: sign-app.sh <Packetloom.app> <with-net|no-net> <folder of the entitlements>" >&2
  exit 2
fi
app="$1"
reading="$2"
entitlements="$3"
case "$reading" in
  with-net|no-net) ;;
  *) echo "the reading is with-net or no-net, not '$reading'" >&2; exit 2 ;;
esac
macos="$app/Contents/MacOS"
for needed in "$macos/packetloom" "$macos/packetloom-engine" "$macos/packetloom-cli" "$macos/packetloom-bridge" \
  "$entitlements/sandbox-$reading.entitlements" "$entitlements/sandbox-inherit.entitlements"; do
  if [ ! -e "$needed" ]; then
    echo "not there: $needed" >&2
    exit 1
  fi
done

# 1. The sidecars, innermost first. The engine inherits its parent's sandbox; the client and the
#    bridge are plain, with an identifier of their own so that codesign does not name them by their
#    file.
codesign --force --sign - --entitlements "$entitlements/sandbox-inherit.entitlements" \
  --identifier in.moneygoyal.packetloom.engine "$macos/packetloom-engine"
codesign --force --sign - --identifier in.moneygoyal.packetloom.cli "$macos/packetloom-cli"
codesign --force --sign - --identifier in.moneygoyal.packetloom.bridge "$macos/packetloom-bridge"

# 2. Frameworks and nested helpers, if the bundle had any. Tauri bundles none of ours (wry is a
#    library of the main program, WebKit is the system's); listed so that a later bundle with one is
#    not forgotten.
if [ -d "$app/Contents/Frameworks" ]; then
  find "$app/Contents/Frameworks" -depth \( -name "*.framework" -o -name "*.dylib" \) -print0 \
    | while IFS= read -r -d '' nested; do
        codesign --force --sign - "$nested"
      done
fi

# 3. The bundle last: the main program and the bundle's seal (Info.plist, Resources, the sidecars
#    by their hashes) with the reading's entitlements.
codesign --force --sign - --entitlements "$entitlements/sandbox-$reading.entitlements" "$app"

# 4. Read back what was signed: the seal whole, and the entitlements of each program.
codesign --verify --strict --verbose=2 "$app"
for program in "$app" "$macos/packetloom-engine" "$macos/packetloom-cli" "$macos/packetloom-bridge"; do
  echo "== $program"
  codesign -d --entitlements :- "$program" 2>/dev/null || true
done
