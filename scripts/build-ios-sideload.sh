#!/usr/bin/env bash
# Builds apps/apple/build/Copiera-Sideload.ipa for AltStore or SideStore, which re-sign it with
# your Apple ID when they install it. Each bundle is ad-hoc signed with its entitlements so they
# know what to request (the App Group the extensions share with the app).
#
# Usage: scripts/build-ios-sideload.sh   (needs Xcode, XcodeGen and the Rust iOS targets)
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
apple="$root/apps/apple"
out="$apple/build"

"$root/scripts/build-apple.sh" release
cd "$apple"
xcodegen
xcodebuild -project Copiera.xcodeproj -scheme Copiera-iOS-Sideload -configuration Release \
  -destination 'generic/platform=iOS' -derivedDataPath "$out/DerivedData" \
  CODE_SIGNING_ALLOWED=NO build

app="$out/DerivedData/Build/Products/Release-iphoneos/CopieraSideload.app"
if [[ -d "$app/Frameworks" ]]; then
  for framework in "$app"/Frameworks/*; do
    [[ -e "$framework" ]] || continue
    codesign --force --sign - "$framework"
  done
fi
codesign --force --sign - --entitlements ShareExtension/CopieraShare.entitlements "$app/PlugIns/CopieraShare.appex"
codesign --force --sign - --entitlements Keyboard/CopieraKeyboard.entitlements "$app/PlugIns/CopieraKeyboard.appex"
codesign --force --sign - --entitlements ClipboardReader/CopieraClipboardReader.entitlements \
  "$app/PlugIns/CopieraClipboardReader.appex"
codesign --force --sign - --entitlements iOS-Sideload/Copiera.entitlements "$app"

rm -rf "$out/ipa" "$out/Copiera-Sideload.ipa"
mkdir -p "$out/ipa/Payload"
cp -R "$app" "$out/ipa/Payload/"
(cd "$out/ipa" && zip -qry ../Copiera-Sideload.ipa Payload)
rm -rf "$out/ipa"
echo "$out/Copiera-Sideload.ipa"
