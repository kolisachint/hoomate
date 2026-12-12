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

# The icon: the iPhone app's 1024 px icon, scaled into an .icns.
icon=ios/Hoomate/Assets.xcassets/AppIcon.appiconset/Icon-1024.png
set_dir="$work/Hoomate.iconset"
mkdir -p "$set_dir"
for size in 16 32 128 256 512; do
    sips -z "$size" "$size" "$icon" --out "$set_dir/icon_${size}x${size}.png" >/dev/null
    double=$((size * 2))
    sips -z "$double" "$double" "$icon" --out "$set_dir/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns "$set_dir" -o "$app/Contents/Resources/Hoomate.icns"

codesign --force --deep --sign - "$app"
codesign --verify --deep --strict "$app"

zip="$out/Hoomate-macos-$arch.zip"
rm -f "$zip"
ditto -c -k --keepParent "$app" "$zip"
echo "$zip"
