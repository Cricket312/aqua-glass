#!/usr/bin/env bash
# Build dist/AquaGlass-Setup-<version>-x64.exe with NSIS (makensis 3.x; on Debian/Ubuntu
# `apt-get install nsis`, on Windows the NSIS installer adds makensis.exe).
# usage: scripts/build-installer.sh [path/to/aqua-glass.exe]
#        (default: the cross-compiled target/x86_64-pc-windows-gnu/release/aqua-glass.exe)
set -euo pipefail
cd "$(dirname "$0")/.."
VERSION=$(scripts/version.sh)
EXE=${1:-target/x86_64-pc-windows-gnu/release/aqua-glass.exe}
[ -f "$EXE" ] || { echo "missing $EXE (build it with: cargo build --release --target x86_64-pc-windows-gnu)" >&2; exit 1; }
command -v makensis >/dev/null || { echo "makensis not found (install NSIS 3)" >&2; exit 1; }
STAGE=dist/installer-stage
rm -rf "$STAGE" && mkdir -p "$STAGE"
cp "$EXE" "$STAGE/aqua-glass.exe"
cp installer/aqua-glass.ico "$STAGE/"
cp LICENSE "$STAGE/LICENSE.txt"
cp README.md CHANGELOG.md "$STAGE/"
makensis -V2 -DVERSION="$VERSION" -DSTAGE="$PWD/$STAGE" -DOUTDIR="$PWD/dist" installer/aqua-glass.nsi
rm -rf "$STAGE"
OUT="dist/AquaGlass-Setup-$VERSION-x64.exe"
ls -la "$OUT"
sha256sum "$OUT"
