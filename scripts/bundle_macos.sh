#!/usr/bin/env bash
# === START: [2026-12-08] Сборка macOS .app-бандла Remote Shell.app (com.remoteshell.app) с AppIcon.icns ===
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

if [[ ! -f "assets/AppIcon.icns" ]]; then
    python3 scripts/make_icon.py
fi

cargo build --release

APP_DIR="target/release/Remote Shell.app"
rm -rf "$APP_DIR"
mkdir -p "$APP_DIR/Contents/MacOS" "$APP_DIR/Contents/Resources"

cp "target/release/remote-shell" "$APP_DIR/Contents/MacOS/Remote Shell"
chmod +x "$APP_DIR/Contents/MacOS/Remote Shell"
cp "assets/AppIcon.icns" "$APP_DIR/Contents/Resources/AppIcon.icns"

# === START: [2026-12-14] Динамическая версия из Cargo.toml и снятие xattr перед codesign ===
VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)"
VERSION="${VERSION:-0.2.0}"

cat > "$APP_DIR/Contents/Info.plist" << EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleDevelopmentRegion</key>
    <string>ru</string>
    <key>CFBundleExecutable</key>
    <string>Remote Shell</string>
    <key>CFBundleIconFile</key>
    <string>AppIcon</string>
    <key>CFBundleIdentifier</key>
    <string>com.remoteshell.app</string>
    <key>CFBundleInfoDictionaryVersion</key>
    <string>6.0</string>
    <key>CFBundleName</key>
    <string>Remote Shell</string>
    <key>CFBundleDisplayName</key>
    <string>Remote Shell</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleShortVersionString</key>
    <string>$VERSION</string>
    <key>CFBundleVersion</key>
    <string>$VERSION</string>
    <key>LSMinimumSystemVersion</key>
    <string>12.0</string>
    <key>NSHighResolutionCapable</key>
    <true/>
</dict>
</plist>
EOF

xattr -cr "$APP_DIR" 2>/dev/null || true
codesign --force --deep --sign - "$APP_DIR"
# === END: [2026-12-14] Динамическая версия из Cargo.toml и снятие xattr перед codesign ===
echo "Built bundle: $ROOT_DIR/$APP_DIR"
# === END: [2026-12-08] Сборка macOS .app-бандла Remote Shell.app (com.remoteshell.app) с AppIcon.icns ===
