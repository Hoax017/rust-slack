#!/bin/sh
# Builds "Fast Slack.app" and a drag-to-Applications DMG in dist/ (this Mac's architecture only).
set -eu
cd "$(dirname "$0")/.."
APP="dist/Fast Slack.app"
CARGO="${CARGO:-$HOME/.cargo/bin/cargo}"

"$CARGO" build --release --bin fast_slack

rm -rf dist && mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources" dist/icon.iconset
cp target/release/fast_slack "$APP/Contents/MacOS/fast_slack"

for size in 16 32 128 256 512; do
    sips -z $size $size packaging/icon.png --out "dist/icon.iconset/icon_${size}x${size}.png" >/dev/null
    double=$((size * 2))
    sips -z $double $double packaging/icon.png --out "dist/icon.iconset/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns dist/icon.iconset -o "$APP/Contents/Resources/icon.icns"
rm -rf dist/icon.iconset

cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleName</key><string>Fast Slack</string>
  <key>CFBundleDisplayName</key><string>Fast Slack</string>
  <key>CFBundleIdentifier</key><string>com.fastslack.poc</string>
  <key>CFBundleExecutable</key><string>fast_slack</string>
  <key>CFBundleIconFile</key><string>icon</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>0.1.0</string>
  <key>CFBundleVersion</key><string>1</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSMicrophoneUsageDescription</key><string>Parler dans les huddles Slack et enregistrer des messages.</string>
  <key>NSCameraUsageDescription</key><string>Partager la caméra dans les huddles Slack et enregistrer des clips.</string>
</dict></plist>
PLIST
# Not notarised, so other Macs need a manual "Open anyway". packaging/.identity
# (not in Git) names the signing certificate; else a local self-signed
# certificate named "Fast Slack Local" keeps Keychain approvals across builds
# (no name or email in it); without it the signature is ad hoc.
IDENTITY="-"
if [ -f packaging/.identity ]; then
    IDENTITY="$(cat packaging/.identity)"
elif security find-identity -p codesigning | grep -q '"Fast Slack Local"'; then
    IDENTITY="Fast Slack Local"
fi
codesign --force --timestamp=none -s "$IDENTITY" "$APP"
echo "signature : $IDENTITY"

# Writable image first, so Finder can store the window layout.
STAGE=dist/stage
mkdir -p $STAGE/.background
cp -R "$APP" $STAGE/
ln -s /Applications $STAGE/Applications
swift packaging/make_dmg_bg.swift packaging/logo.png $STAGE/.background/bg.png
hdiutil create -quiet -volname "Fast Slack" -srcfolder $STAGE -fs HFS+ -format UDRW dist/rw.dmg
hdiutil attach -quiet -noautoopen dist/rw.dmg
osascript <<'SCRIPT' || echo "(mise en page Finder ignorée)"
tell application "Finder"
  tell disk "Fast Slack"
    open
    set current view of container window to icon view
    set toolbar visible of container window to false
    set bounds of container window to {200, 120, 860, 608}
    set opts to icon view options of container window
    set arrangement of opts to not arranged
    set icon size of opts to 104
    set background picture of opts to file ".background:bg.png"
    set position of item "Fast Slack.app" of container window to {170, 320}
    set position of item "Applications" of container window to {490, 320}
    update without registering applications
    delay 1
    close
  end tell
end tell
SCRIPT
sync
hdiutil detach -quiet "/Volumes/Fast Slack"
hdiutil convert -quiet dist/rw.dmg -format UDZO -o "dist/Fast Slack.dmg"
rm -rf $STAGE dist/rw.dmg
echo "OK : dist/Fast Slack.dmg"
