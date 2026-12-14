#!/usr/bin/env bash
# Builds libcopiera_api.so for Android ABIs into <out-dir>/<abi>/ (the jniLibs layout).
#
#   scripts/build-android.sh [debug|release] <out-dir>
#
# Needs the Android NDK (ANDROID_NDK_HOME, or ndk/ inside ANDROID_HOME) and
# cargo-ndk (`cargo install cargo-ndk`). Called by apps/android/core's Gradle build.
set -euo pipefail

profile="${1:-debug}"
out="${2:?usage: build-android.sh [debug|release] <out-dir>}"
root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"

abis=(arm64-v8a armeabi-v7a x86_64)
targets=(aarch64-linux-android armv7-linux-androideabi x86_64-linux-android)
rustup target add "${targets[@]}" >/dev/null

cargo_profile=$([[ "$profile" == release ]] && echo release-mobile || echo dev)
args=()
for abi in "${abis[@]}"; do args+=(-t "$abi"); done
# API 29 = minSdk. 16 KB page alignment is required for Android 15+ devices.
RUSTFLAGS="${RUSTFLAGS:-} -C link-arg=-Wl,-z,max-page-size=16384" \
  cargo ndk "${args[@]}" --platform 29 -o "$out" build -p copiera-api --profile "$cargo_profile"
echo "built Android libraries in $out"
