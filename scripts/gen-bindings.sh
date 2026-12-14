#!/usr/bin/env bash
# Generates UniFFI bindings for the copiera-api library.
#
#   scripts/gen-bindings.sh swift  <out-dir>
#   scripts/gen-bindings.sh kotlin <out-dir>
#   scripts/gen-bindings.sh csharp [<out-dir>]
#
# `csharp` uses uniffi-bindgen-cs (see scripts/build-windows.ps1 for the pinned version) and also
# copies the host library to apps/windows/Copiera.Core/runtimes/<rid>/native/, so the Windows
# solution's libraries and tests build and run on Linux and macOS. Windows uses build-windows.ps1.
# Bindings are generated from the compiled library's metadata, so they always match the Rust API;
# naming options come from crates/api/uniffi.toml, which uniffi finds on its own.
set -euo pipefail

lang="${1:?usage: gen-bindings.sh swift|kotlin|csharp <out-dir>}"
root="$(cd "$(dirname "$0")/.." && pwd)"
if [[ "$lang" == csharp ]]; then
  out="${2:-$root/apps/windows/Copiera.Core/Generated}"
else
  out="${2:?usage: gen-bindings.sh swift|kotlin|csharp <out-dir>}"
fi
cd "$root"

cargo build --quiet -p copiera-api
arch="$(uname -m | sed 's/x86_64/x64/; s/aarch64/arm64/')"
case "$(uname -s)" in
  Darwin) lib="target/debug/libcopiera_api.dylib" rid="osx-$arch" ;;
  MINGW* | MSYS* | CYGWIN*) lib="target/debug/copiera_api.dll" rid="win-$arch" ;;
  *) lib="target/debug/libcopiera_api.so" rid="linux-$arch" ;;
esac

mkdir -p "$out"
if [[ "$lang" == csharp ]]; then
  rm -f "$out"/*.cs
  uniffi-bindgen-cs --library "$lib" --out-dir "$out" --no-format
  native="$root/apps/windows/Copiera.Core/runtimes/$rid/native"
  mkdir -p "$native"
  cp "$lib" "$native/"
else
  cargo run --quiet -p uniffi-bindgen -- generate \
    --library "$lib" \
    --language "$lang" \
    --out-dir "$out" \
    --no-format
fi
echo "generated $lang bindings in $out"
