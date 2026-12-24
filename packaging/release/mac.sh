#!/usr/bin/env bash
# Makes KalaSuite-macOS.dmg: ten .app programs that run on Apple Silicon and Intel Macs.
# They are ad-hoc signed only. Without a paid Apple account macOS asks the user to allow each app once.
set -euo pipefail
cd "$(dirname "$0")/../.."; V=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
S=$(mktemp -d); K="$S/dmg/KalaSuite"; mkdir -p "$K" dist
while IFS='|' read -r id name about cats; do
  A="$K/$name.app/Contents"; mkdir -p "$A/MacOS" "$A/Resources"
  lipo -create -output "$A/MacOS/$id" "target/aarch64-apple-darwin/release/$id" "target/x86_64-apple-darwin/release/$id"
  cp packaging/fonts/* LICENSE-APACHE NOTICE "$A/Resources/"
  I="$S/$id.iconset"; mkdir "$I"
  for n in 16 32 128 256; do
    sips -z $n $n "apps/$id/packaging/store300.png" --out "$I/icon_${n}x${n}.png" >/dev/null
    sips -z $((n*2)) $((n*2)) "apps/$id/packaging/store300.png" --out "$I/icon_${n}x${n}@2x.png" >/dev/null
  done
  iconutil -c icns "$I" -o "$A/Resources/app.icns"
  cat >"$A/Info.plist" <<P
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleName</key><string>$name</string><key>CFBundleDisplayName</key><string>$name</string>
<key>CFBundleIdentifier</key><string>online.kanakprabhakar.kalasuite.$id</string>
<key>CFBundleExecutable</key><string>$id</string><key>CFBundleIconFile</key><string>app</string>
<key>CFBundlePackageType</key><string>APPL</string><key>CFBundleShortVersionString</key><string>$V</string>
<key>CFBundleVersion</key><string>$V</string><key>LSMinimumSystemVersion</key><string>11.0</string>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
P
  codesign --force --sign - "$K/$name.app"
  codesign --verify --strict "$K/$name.app"
done < packaging/release/apps.tsv
ln -s /Applications "$S/dmg/Applications"
hdiutil create -volname KalaSuite -srcfolder "$S/dmg" -format UDZO -ov dist/KalaSuite-macOS.dmg
ls -lh dist
