#!/usr/bin/env bash
# Usage: scripts/package-ios-ipa.sh OUT_DIR
#
# Builds the iPhone app for devices in Release, unsigned, and packs it as OUT_DIR/Hoomate-ios-unsigned.ipa.
# An unsigned .ipa does not install by itself: a signing tool (Sideloadly, AltStore) signs it with your
# Apple ID on the way to your iPhone. A free Apple ID gives a 7-day signature; a paid developer account
# is needed for TestFlight or a longer signature. Run on macOS with Xcode and xcodegen.
set -euo pipefail
cd "$(dirname "$0")/.."

out=$1
mkdir -p "$out"
scripts/build-ios-core.sh release --device-only
(cd ios && xcodegen generate)

derived=ios/build/Device
xcodebuild -project ios/Hoomate.xcodeproj -scheme Hoomate -configuration Release \
    -sdk iphoneos -destination 'generic/platform=iOS' \
    -derivedDataPath "$derived" \
    COMPILER_INDEX_STORE_ENABLE=NO \
    CODE_SIGNING_ALLOWED=NO CODE_SIGNING_REQUIRED=NO CODE_SIGN_IDENTITY="" \
    build

built="$derived/Build/Products/Release-iphoneos/Hoomate.app"
test -x "$built/Hoomate" || { echo "no app at $built" >&2; exit 1; }
work=$(mktemp -d)
mkdir -p "$work/Payload"
cp -R "$built" "$work/Payload/"
ipa="$PWD/$out/Hoomate-ios-unsigned.ipa"
rm -f "$ipa"
(cd "$work" && zip -qry "$ipa" Payload)
echo "$out/Hoomate-ios-unsigned.ipa"
