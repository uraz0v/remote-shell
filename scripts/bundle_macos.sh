#!/usr/bin/env bash
# === START: [2026-11-27] Сборка macOS .app-бандла Urazov SSH.app с AppIcon.icns ===
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

if [[ ! -f "assets/AppIcon.icns" ]]; then
    python3 scripts/make_icon.py
fi

cargo build --release

APP_DIR="target/release/Urazov SSH.app"
rm -rf "$APP_DIR"
mkdir -p "$APP_DIR/Contents/MacOS" "$APP_DIR/Contents/Resources"

cp "target/release/ssh-client" "$APP_DIR/Contents/MacOS/Urazov SSH"
chmod +x "$APP_DIR/Contents/MacOS/Urazov SSH"
cp "assets/AppIcon.icns" "$APP_DIR/Contents/Resources/AppIcon.icns"

cat > "$APP_DIR/Contents/Info.plist" << 'EOF'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleDevelopmentRegion</key>
    <string>ru</string>
    <key>CFBundleExecutable</key>
    <string>Urazov SSH</string>
    <key>CFBundleIconFile</key>
    <string>AppIcon</string>
    <key>CFBundleIdentifier</key>
    <string>com.urazov.ssh</string>
    <key>CFBundleInfoDictionaryVersion</key>
    <string>6.0</string>
    <key>CFBundleName</key>
    <string>Urazov SSH</string>
    <key>CFBundleDisplayName</key>
    <string>Urazov SSH</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleShortVersionString</key>
    <string>0.1.0</string>
    <key>CFBundleVersion</key>
    <string>1</string>
    <key>LSMinimumSystemVersion</key>
    <string>12.0</string>
    <key>NSHighResolutionCapable</key>
    <true/>
</dict>
</plist>
EOF

codesign --force --deep --sign - "$APP_DIR"
echo "Built bundle: $ROOT_DIR/$APP_DIR"
# === END: [2026-11-27] Сборка macOS .app-бандла Urazov SSH.app с AppIcon.icns ===
