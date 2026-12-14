#!/usr/bin/env bash
# === START: [2026-12-14] Сборка macOS .dmg образа (Remote Shell.app + симлинк Applications) ===
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

APP_DIR="target/release/Remote Shell.app"
if [[ ! -d "$APP_DIR" ]]; then
    echo "Error: $APP_DIR not found. Run scripts/bundle_macos.sh first." >&2
    exit 1
fi

DMG_ROOT="target/dmg_root"
DMG_OUT="target/dist/Remote-Shell-macos-arm64.dmg"

rm -rf "$DMG_ROOT" "$DMG_OUT"
mkdir -p "$DMG_ROOT" target/dist

ditto "$APP_DIR" "$DMG_ROOT/Remote Shell.app"
xattr -cr "$DMG_ROOT/Remote Shell.app" 2>/dev/null || true
ln -s /Applications "$DMG_ROOT/Applications"

# До 3 попыток на случай временного Resource busy со стороны Spotlight на CI раннере
created=0
for attempt in 1 2 3; do
    if hdiutil create \
        -volname "Remote Shell" \
        -srcfolder "$DMG_ROOT" \
        -ov \
        -format UDZO \
        "$DMG_OUT"; then
        created=1
        break
    fi
    echo "hdiutil create attempt $attempt failed, retrying..." >&2
    sleep 2
done

rm -rf "$DMG_ROOT"

if [[ "$created" -ne 1 ]]; then
    echo "Error: failed to create $DMG_OUT" >&2
    exit 1
fi

echo "Built dmg: $ROOT_DIR/$DMG_OUT"
# === END: [2026-12-14] Сборка macOS .dmg образа (Remote Shell.app + симлинк Applications) ===
