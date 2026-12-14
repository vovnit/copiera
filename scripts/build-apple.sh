#!/usr/bin/env bash
# Builds the Rust core for Apple platforms and packages it for Xcode:
#
#   apps/apple/Frameworks/CopieraCoreFFI.xcframework   static libraries + C header + module map
#   apps/apple/CopieraKit/Sources/CopieraCore/CopieraCore.swift   generated Swift API
#
# Usage: scripts/build-apple.sh [debug|release]   (default: release)
# Needs Xcode and the Rust targets listed below (`rustup target add ...`).
set -euo pipefail

profile="${1:-release}"
root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"

macos_targets=(aarch64-apple-darwin x86_64-apple-darwin)
ios_targets=(aarch64-apple-ios)
sim_targets=(aarch64-apple-ios-sim x86_64-apple-ios)

cargo_profile() { # macOS gets the speed-optimised profile, iOS the size-optimised one
  case "$profile:$1" in
    debug:*) echo "dev" ;;
    release:mac) echo "release" ;;
    release:ios) echo "release-mobile" ;;
  esac
}
profile_dir() { [[ "$1" == "dev" ]] && echo debug || echo "$1"; }

build() { # $1 = family (mac|ios), rest = targets
  local family="$1"; shift
  local p; p="$(cargo_profile "$family")"
  for t in "$@"; do
    rustup target add "$t" >/dev/null
    cargo build -p copiera-api --profile "$p" --target "$t"
  done
}

export MACOSX_DEPLOYMENT_TARGET=26.0
export IPHONEOS_DEPLOYMENT_TARGET=26.0
build mac "${macos_targets[@]}"
build ios "${ios_targets[@]}" "${sim_targets[@]}"

out="$root/target/apple"
rm -rf "$out" && mkdir -p "$out/headers" "$out/macos" "$out/ios-sim"

# Swift API + C header/modulemap from the host library's metadata.
scripts/gen-bindings.sh swift "$out/bindings" >/dev/null
cp "$out/bindings/CopieraCoreFFI.h" "$out/headers/"
cp "$out/bindings/CopieraCoreFFI.modulemap" "$out/headers/module.modulemap"
mkdir -p apps/apple/CopieraKit/Sources/CopieraCore
cp "$out/bindings/CopieraCore.swift" apps/apple/CopieraKit/Sources/CopieraCore/

mac_dir="$(profile_dir "$(cargo_profile mac)")"
ios_dir="$(profile_dir "$(cargo_profile ios)")"
lipo -create \
  "target/aarch64-apple-darwin/$mac_dir/libcopiera_api.a" \
  "target/x86_64-apple-darwin/$mac_dir/libcopiera_api.a" \
  -output "$out/macos/libcopiera_api.a"
lipo -create \
  "target/aarch64-apple-ios-sim/$ios_dir/libcopiera_api.a" \
  "target/x86_64-apple-ios/$ios_dir/libcopiera_api.a" \
  -output "$out/ios-sim/libcopiera_api.a"

xcf="apps/apple/Frameworks/CopieraCoreFFI.xcframework"
rm -rf "$xcf"
xcodebuild -create-xcframework \
  -library "$out/macos/libcopiera_api.a" -headers "$out/headers" \
  -library "target/aarch64-apple-ios/$ios_dir/libcopiera_api.a" -headers "$out/headers" \
  -library "$out/ios-sim/libcopiera_api.a" -headers "$out/headers" \
  -output "$xcf"
echo "built $xcf"
