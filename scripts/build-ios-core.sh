#!/usr/bin/env bash
# Usage: scripts/build-ios-core.sh [debug|release] [--device-only|--sim-only]   (default: debug, both)
#
# Builds the shared core (crates/hoomate-ffi) for the iPhone and the iPhone simulator, generates the
# Swift bindings and packs the libraries into ios/Frameworks/HoomateCore.xcframework. A single-slice
# build (--sim-only in CI, --device-only for a device build) skips the other target: each job links
# only the slice it runs. Outputs:
#   ios/Generated/HoomateCore.swift     the Swift API (module HoomateCore)
#   ios/Frameworks/HoomateCore.xcframework
#   ios/Vendor/                         Inkuno's Swift package and fonts (scripts/fetch-inkuno-package.sh)
# The C header and the modulemap (module HoomateCoreFFI) are in target/ios-core/headers. Run it on macOS
# with Xcode installed. The ios/ outputs are generated: never edit them by hand.
# Adapted from Inkuno's scripts/build-ios-core.sh (MIT, same author).
set -euo pipefail
cd "$(dirname "$0")/.."

# Inkuno's Swift package, at the commit whose inkuno-ffi this library links.
scripts/fetch-inkuno-package.sh

profile=debug
slices=all
for arg in "$@"; do
    case "$arg" in
    debug | release) profile=$arg ;;
    --device-only) slices=device ;;
    --sim-only) slices=sim ;;
    *)
        echo "usage: scripts/build-ios-core.sh [debug|release] [--device-only|--sim-only]" >&2
        exit 2
        ;;
    esac
done

# xcode-select points at the Command Line Tools on the build machine: use the full Xcode.
if [ -z "${DEVELOPER_DIR:-}" ] && [ -d /Applications/Xcode.app/Contents/Developer ]; then
    export DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer
fi
export IPHONEOS_DEPLOYMENT_TARGET=17.0

# An empty build_flag passes no argument (bash 3.2, the one macOS ships, rejects "${array[@]}" when empty).
build_flag=
profile_dir=debug
if [ "$profile" = release ]; then
    build_flag=--release
    profile_dir=release
fi

device=aarch64-apple-ios
simulator=aarch64-apple-ios-sim
targets=()
case "$slices" in
all) targets=("$device" "$simulator") ;;
device) targets=("$device") ;;
sim) targets=("$simulator") ;;
esac
for target in "${targets[@]}"; do
    cargo build -p hoomate-ffi --locked --lib --target "$target" ${build_flag:+"$build_flag"}
done

# The bindings are generated from the simulator library when it is built, else the device one: both
# carry the same metadata.
bindings_target=$simulator
if [ "$slices" = device ]; then
    bindings_target=$device
fi
work=target/ios-core
bindings="$work/bindings"
headers="$work/headers"
rm -rf "$bindings" "$headers"
mkdir -p "$bindings" "$headers" ios/Generated
cargo run -p hoomate-ffi --features bindgen --bin uniffi-bindgen --locked -- \
    generate --language swift --out-dir "$bindings" \
    --config crates/hoomate-ffi/uniffi.toml \
    "target/$bindings_target/$profile_dir/libhoomate_ffi.a"

install -m644 "$bindings/HoomateCore.swift" ios/Generated/HoomateCore.swift
install -m644 "$bindings/HoomateCoreFFI.h" "$headers/HoomateCoreFFI.h"
# The modulemap is named module.modulemap so that xcodebuild and Clang find it in the headers folder.
install -m644 "$bindings/HoomateCoreFFI.modulemap" "$headers/module.modulemap"

# Only this path is replaced; the framework is rebuilt from scratch.
xcframework=ios/Frameworks/HoomateCore.xcframework
rm -rf "$xcframework"
mkdir -p ios/Frameworks
xcframework_args=()
for target in "${targets[@]}"; do
    xcframework_args+=(-library "target/$target/$profile_dir/libhoomate_ffi.a" -headers "$headers")
done
xcodebuild -create-xcframework "${xcframework_args[@]}" -output "$xcframework"

echo "built $xcframework ($slices) and ios/Generated/HoomateCore.swift ($profile)"
