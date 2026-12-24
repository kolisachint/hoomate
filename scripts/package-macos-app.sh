#!/usr/bin/env bash
# Usage: scripts/package-macos-app.sh TARGET VERSION OUT_DIR
#
# Wraps the release build of the desktop app (target/TARGET/release/hoomate-desktop) in Hoomate.app,
# with the CLI (`hoomate`) beside it in Contents/MacOS, signs it ad hoc (no Apple account needed; Apple
# silicon refuses to run unsigned code) and zips it as OUT_DIR/Hoomate-macos-<arch>.zip. Run on macOS.
# The app is not notarized: the first open needs right-click > Open, or
#   xattr -dr com.apple.quarantine /Applications/Hoomate.app
set -euo pipefail
cd "$(dirname "$0")/.."

target=$1
version=${2#v}
out=$3
case "${target%%-*}" in
aarch64) arch=arm64 ;;
*) arch=${target%%-*} ;;
esac
release="target/$target/release"
work=$(mktemp -d)
app="$work/Hoomate.app"

mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources" "$out"
cp "$release/hoomate-desktop" "$release/hoomate" "$app/Contents/MacOS/"
sed "s/@VERSION@/$version/g" packaging/macos/Info.plist > "$app/Contents/Info.plist"
printf 'APPL????' > "$app/Contents/PkgInfo"

# The icon, built by assets/brand/build.py.
cp assets/brand/macos/Hoomate.icns "$app/Contents/Resources/Hoomate.icns"

codesign --force --deep --sign - "$app"
codesign --verify --deep --strict "$app"

zip="$out/Hoomate-macos-$arch.zip"
rm -f "$zip"
ditto -c -k --keepParent "$app" "$zip"
echo "$zip"
