#!/usr/bin/env bash
# === START: [2026-12-14] Сборка не-релоцируемого macOS .pkg установщика в /Applications/Remote Shell.app ===
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)"
VERSION="${VERSION:-0.2.0}"

APP_DIR="target/release/Remote Shell.app"
if [[ ! -d "$APP_DIR" ]]; then
    echo "Error: $APP_DIR not found. Run scripts/bundle_macos.sh first." >&2
    exit 1
fi

rm -rf target/pkg_root target/component.plist
mkdir -p target/pkg_root/Applications target/dist

ditto "$APP_DIR" "target/pkg_root/Applications/Remote Shell.app"
pkgbuild --analyze --root target/pkg_root target/component.plist
plutil -replace 0.BundleIsRelocatable -bool NO target/component.plist

pkgbuild \
    --root target/pkg_root \
    --component-plist target/component.plist \
    --identifier com.remoteshell.app \
    --version "$VERSION" \
    --install-location / \
    target/dist/Remote-Shell-macos-arm64.pkg

rm -rf target/pkg_root target/component.plist
echo "Built pkg: $ROOT_DIR/target/dist/Remote-Shell-macos-arm64.pkg"
# === END: [2026-12-14] Сборка не-релоцируемого macOS .pkg установщика в /Applications/Remote Shell.app ===
