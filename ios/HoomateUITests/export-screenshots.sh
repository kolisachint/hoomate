#!/usr/bin/env bash
# Runs the iPhone UI walk against a demo host and copies its screenshots to one folder.
#
# Usage: ios/HoomateUITests/export-screenshots.sh [output-dir]     (default: /tmp/hoomate-ios/shots)
#
# Builds the hoomate CLI and the Rust core, starts `hoomate host --demo` (scripts/demo-host.sh), and
# runs HoomateUITests on the iPhone 17 simulator (SIMULATOR overrides the name). The result bundle is
# kept at ios/build/HoomateUITests.xcresult. The screenshots are exported even when the walk fails;
# the exit status is the test's.
set -euo pipefail

ios_dir="$(cd "$(dirname "$0")/.." && pwd)"
root="$(cd "$ios_dir/.." && pwd)"
out_dir="${1:-/tmp/hoomate-ios/shots}"
bundle="$ios_dir/build/HoomateUITests.xcresult"
simulator="${SIMULATOR:-iPhone 17}"
export DEVELOPER_DIR="${DEVELOPER_DIR:-/Applications/Xcode.app/Contents/Developer}"

cd "$root"
cargo build -p hoomate-cli
scripts/build-ios-core.sh debug --sim-only
demo="$(scripts/demo-host.sh)"
pairing="$(echo "$demo" | head -1)"
host_pid="$(echo "$demo" | tail -1)"
trap 'kill "$host_pid" 2>/dev/null || true' EXIT

cd "$ios_dir"
rm -rf "$bundle"
mkdir -p build
xcodegen generate >/dev/null
status=0
TEST_RUNNER_HOOMATE_PAIRING="$pairing" xcodebuild -project Hoomate.xcodeproj -scheme Hoomate \
    -derivedDataPath build/DerivedData \
    -destination "platform=iOS Simulator,name=$simulator" \
    -resultBundlePath "$bundle" \
    CODE_SIGNING_ALLOWED=NO test || status=$?

export_dir="$(mktemp -d)"
xcrun xcresulttool export attachments --path "$bundle" --output-path "$export_dir" >/dev/null
python3 "$root/scripts/copy-ui-screenshots.py" "$export_dir" "$out_dir"
rm -rf "$export_dir"
exit "$status"
