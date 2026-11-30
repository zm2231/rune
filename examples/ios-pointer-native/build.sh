#!/usr/bin/env bash
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
out="${TMPDIR:-/tmp}/pointer-probe/PointerProbe.app"
rm -rf "$out"
mkdir -p "$out"
sdk=$(xcrun --sdk iphonesimulator --show-sdk-path)
xcrun --sdk iphonesimulator swiftc -parse-as-library -target arm64-apple-ios17.0-simulator -sdk "$sdk" -swift-version 5 -O \
  -module-name PointerProbe "$here/PointerProbe.swift" -o "$out/PointerProbe"
cp "$here/Info.plist" "$out/Info.plist"
codesign --force --sign - "$out"
echo "$out"
