#!/bin/bash
# Make target/Prismo.app from the release build, so macOS treats Prismo as an app: its own name,
# windows and menus, and its own say on the microphone (asked for when you first record) and on
# Bluetooth (asked for when you first look for a keyboard).
set -eu
cd "$(dirname "$0")/.."
version="$(sed -n 's/^version *= *"\(.*\)"/\1/p' Cargo.toml | head -1)"
app=target/Prismo.app
cargo build --release
rm -rf "$app"
mkdir -p "$app/Contents/MacOS"
cp target/release/prismo "$app/Contents/MacOS/prismo"
cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleName</key><string>Prismo</string>
<key>CFBundleDisplayName</key><string>Prismo</string>
<key>CFBundleIdentifier</key><string>tech.normalvector.prismo.daw</string>
<key>CFBundleExecutable</key><string>prismo</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>$version</string>
<key>CFBundleVersion</key><string>$version</string>
<key>NSHighResolutionCapable</key><true/>
<key>NSMicrophoneUsageDescription</key><string>Prismo records from the input you choose.</string>
<key>NSLocalNetworkUsageDescription</key><string>Prismo keeps time with other music apps and boxes on your network, by Ableton Link.</string>
<key>NSBluetoothAlwaysUsageDescription</key><string>Prismo plays from MIDI keyboards over Bluetooth.</string>
</dict></plist>
PLIST
# signed for this Mac only, as one piece
codesign --force --sign - "$app"
echo "made $app"
