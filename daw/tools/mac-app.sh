#!/bin/bash
# Make target/Prismo.app from the release build, so macOS treats Prismo as an app: its own name,
# windows and menus, and its own say on the microphone (asked for when you first record) and on
# Bluetooth (asked for when you first look for a keyboard).
set -eu
cd "$(dirname "$0")/.."
version="$(sed -n 's/^version *= *"\(.*\)"/\1/p' Cargo.toml | head -1)"
app=target/Prismo.app
# say what's missing before the build does, in many more words
command -v cargo >/dev/null || { echo "Prismo is built with Rust. Get it from https://rustup.rs, open a new Terminal window, and run this again."; exit 1; }
xcode-select -p >/dev/null 2>&1 || { echo "Apple's command line tools are needed. Run:  xcode-select --install"; echo "and when that's done, run this again."; exit 1; }
need="$(sed -n 's/^rust-version *= *"1\.\([0-9]*\).*/\1/p' Cargo.toml)"
have="$(rustc --version | sed 's/^rustc 1\.\([0-9]*\).*/\1/')"
if [ "$have" -lt "$need" ]; then
  echo "Prismo needs Rust 1.$need or newer, and this Mac has 1.$have. Run:  rustup update stable"
  echo "and then run this again."
  exit 1
fi
echo "Building Prismo. The first time takes a while; after that it's quick."
cargo build --release
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp target/release/prismo "$app/Contents/MacOS/prismo"
cp share/*.icns "$app/Contents/Resources/"
cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleName</key><string>Prismo</string>
<key>CFBundleDisplayName</key><string>Prismo</string>
<key>CFBundleIdentifier</key><string>tech.normalvector.prismo.daw</string>
<key>CFBundleExecutable</key><string>prismo</string>
<key>CFBundleIconFile</key><string>Prismo</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>$version</string>
<key>CFBundleVersion</key><string>$version</string>
<key>NSHighResolutionCapable</key><true/>
<key>NSMicrophoneUsageDescription</key><string>Prismo records from the input you choose.</string>
<key>NSLocalNetworkUsageDescription</key><string>Prismo keeps time with other music apps and boxes on your network, by Ableton Link.</string>
<key>NSBluetoothAlwaysUsageDescription</key><string>Prismo plays from MIDI keyboards over Bluetooth.</string>
<key>UTExportedTypeDeclarations</key><array>
<dict>
<key>UTTypeIdentifier</key><string>tech.normalvector.prismo.project</string>
<key>UTTypeDescription</key><string>Prismo project</string>
<key>UTTypeConformsTo</key><array><string>public.json</string></array>
<key>UTTypeIconFile</key><string>project</string>
<key>UTTypeTagSpecification</key><dict>
<key>public.filename-extension</key><array><string>prismo</string></array>
<key>public.mime-type</key><array><string>application/x-prismo-project</string></array>
</dict></dict>
<dict>
<key>UTTypeIdentifier</key><string>tech.normalvector.prismo.wish</string>
<key>UTTypeDescription</key><string>Wish script</string>
<key>UTTypeConformsTo</key><array><string>public.script</string></array>
<key>UTTypeIconFile</key><string>wish</string>
<key>UTTypeTagSpecification</key><dict>
<key>public.filename-extension</key><array><string>wish</string></array>
<key>public.mime-type</key><array><string>text/x-wish</string></array>
</dict></dict>
</array>
<key>CFBundleDocumentTypes</key><array>
<dict>
<key>CFBundleTypeName</key><string>Prismo project</string>
<key>LSItemContentTypes</key><array><string>tech.normalvector.prismo.project</string></array>
<key>CFBundleTypeRole</key><string>Editor</string>
<key>LSHandlerRank</key><string>Owner</string>
<key>CFBundleTypeIconFile</key><string>project</string>
</dict>
<dict>
<key>CFBundleTypeName</key><string>Wish script</string>
<key>LSItemContentTypes</key><array><string>tech.normalvector.prismo.wish</string></array>
<key>CFBundleTypeRole</key><string>Editor</string>
<key>LSHandlerRank</key><string>Owner</string>
<key>CFBundleTypeIconFile</key><string>wish</string>
</dict>
<dict>
<key>CFBundleTypeName</key><string>Ableton Live set</string>
<key>CFBundleTypeExtensions</key><array><string>als</string></array>
<key>CFBundleTypeRole</key><string>Viewer</string>
<key>LSHandlerRank</key><string>Alternate</string>
</dict>
<dict>
<key>CFBundleTypeName</key><string>Sound or MIDI file</string>
<key>LSItemContentTypes</key><array><string>public.audio</string><string>public.midi-audio</string></array>
<key>CFBundleTypeRole</key><string>Viewer</string>
<key>LSHandlerRank</key><string>Alternate</string>
</dict>
</array>
</dict></plist>
PLIST
# signed for this Mac only, as one piece
plutil -lint "$app/Contents/Info.plist"
codesign --force --sign - "$app"
echo "made $app"
# so a double click on a .prismo or .wish file finds it
/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister -f "$app" || true
