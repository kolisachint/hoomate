#!/usr/bin/env bash
# Usage: scripts/build-android-core.sh [debug|release] [--arm|--x86]      (default: debug, both)
#
# Builds the shared core (crates/hoomate-ffi) for Android phones (arm64) and the emulator (x86_64)
# and generates its Kotlin. --arm or --x86 builds one of them. Outputs, never edited by hand:
#   android/generated/jniLibs/<abi>/libhoomate_ffi.so
#   android/generated/kotlin/dev/hoomate/core/hoomate_ffi.kt     package dev.hoomate.core
# Needs the Android NDK: ANDROID_NDK_HOME, or the newest one in $ANDROID_HOME/ndk. Runs on Linux
# and macOS.
set -euo pipefail
cd "$(dirname "$0")/.."

profile=debug
targets=(aarch64-linux-android x86_64-linux-android)
for arg in "$@"; do
    case "$arg" in
    debug | release) profile=$arg ;;
    --arm) targets=(aarch64-linux-android) ;;
    --x86) targets=(x86_64-linux-android) ;;
    *)
        echo "usage: scripts/build-android-core.sh [debug|release] [--arm|--x86]" >&2
        exit 2
        ;;
    esac
done

ndk="${ANDROID_NDK_HOME:-}"
if [ -z "$ndk" ]; then
    ndk="$(find "${ANDROID_HOME:?set ANDROID_HOME or ANDROID_NDK_HOME}/ndk" -mindepth 1 -maxdepth 1 -type d | sort -V | tail -1)"
fi
tools="$(echo "$ndk"/toolchains/llvm/prebuilt/*/bin)"
[ -x "$tools/llvm-strip" ] || { echo "no NDK tools in $ndk" >&2; exit 1; }

# The oldest Android the app runs on: minSdk in android/app/build.gradle.kts.
api=26
build_flag=
if [ "$profile" = release ]; then build_flag=--release; fi
# The Kotlin is read from the library's names, which llvm-strip takes out afterwards.
export CARGO_PROFILE_RELEASE_STRIP=none

out=android/generated
rm -rf "$out"
for target in "${targets[@]}"; do
    case "$target" in
    aarch64-*) abi=arm64-v8a ;;
    x86_64-*) abi=x86_64 ;;
    esac
    clang="$tools/$target$api-clang"
    name="$(echo "$target" | tr '[:lower:]-' '[:upper:]_')"
    lower="$(echo "$target" | tr - _)"
    # A phone may load memory in pages of 16 KB.
    env "CARGO_TARGET_${name}_LINKER=$clang" "CC_$lower=$clang" "CXX_$lower=$clang++" "AR_$lower=$tools/llvm-ar" \
        cargo rustc -p hoomate-ffi --locked --lib --crate-type cdylib --target "$target" ${build_flag:+"$build_flag"} \
        -- -C link-arg=-Wl,-z,max-page-size=16384
    built="target/$target/$profile/libhoomate_ffi.so"
    # Both carry the same words about the core; they are read before the library is stripped.
    if [ ! -d "$out/kotlin" ]; then
        cargo run -p hoomate-ffi --features bindgen --bin uniffi-bindgen --locked -- \
            generate --language kotlin --no-format --out-dir "$out/kotlin" \
            --config crates/hoomate-ffi/uniffi.toml "$built"
    fi
    mkdir -p "$out/jniLibs/$abi"
    "$tools/llvm-strip" --strip-unneeded -o "$out/jniLibs/$abi/libhoomate_ffi.so" "$built"
done

ls -l "$out"/jniLibs/*/*.so
echo "built $out ($profile)"
