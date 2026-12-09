#!/usr/bin/env bash
# === START: [2026-12-09] Сборка DEB-пакета и tar.gz архива Remote Shell для Linux x86_64 ===
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

VERSION="$(grep -E '^version\s*=' Cargo.toml | head -n1 | sed -E 's/.*"([^"]+)".*/\1/')"
VERSION="${VERSION:-0.2.0}"

BIN_PATH="target/release/remote-shell"
if [[ ! -f "$BIN_PATH" ]]; then
    echo "Release binary not found at $BIN_PATH" >&2
    exit 1
fi

DIST_DIR="target/dist"
PKG_DIR="target/deb-stage/remote-shell_${VERSION}_amd64"
rm -rf "$PKG_DIR"
mkdir -p "$DIST_DIR" \
    "$PKG_DIR/DEBIAN" \
    "$PKG_DIR/usr/bin" \
    "$PKG_DIR/usr/share/applications" \
    "$PKG_DIR/usr/share/icons/hicolor/256x256/apps"

cp "$BIN_PATH" "$PKG_DIR/usr/bin/remote-shell"
chmod 755 "$PKG_DIR/usr/bin/remote-shell"

if [[ -f "assets/icon_256.png" ]]; then
    cp "assets/icon_256.png" "$PKG_DIR/usr/share/icons/hicolor/256x256/apps/remote-shell.png"
fi

cat > "$PKG_DIR/usr/share/applications/remote-shell.desktop" << 'EOF'
[Desktop Entry]
Name=Remote Shell
Comment=Lightweight cross-platform SSH, SFTP and RDP client
Exec=remote-shell
Icon=remote-shell
Terminal=false
Type=Application
Categories=Network;RemoteAccess;Utility;
EOF

cat > "$PKG_DIR/DEBIAN/control" << EOF
Package: remote-shell
Version: ${VERSION}
Section: net
Priority: optional
Architecture: amd64
Maintainer: Remote Shell <noreply@remoteshell.app>
Depends: libc6, libgcc-s1, libx11-6, libwayland-client0, libxkbcommon0, libgl1, libgtk-3-0
Description: Lightweight cross-platform SSH, SFTP and RDP client
 Remote Shell is a fast native Rust SSH/SFTP/RDP client with splits,
 command autocomplete, and encrypted cross-device sync.
EOF

dpkg-deb --build --root-owner-group "$PKG_DIR" "$DIST_DIR/remote-shell_${VERSION}_amd64.deb"
echo "Built DEB: $DIST_DIR/remote-shell_${VERSION}_amd64.deb"

TAR_STAGE="target/tar-stage"
rm -rf "$TAR_STAGE"
mkdir -p "$TAR_STAGE"
cp "$BIN_PATH" "$TAR_STAGE/remote-shell"
chmod 755 "$TAR_STAGE/remote-shell"
cp "$PKG_DIR/usr/share/applications/remote-shell.desktop" "$TAR_STAGE/remote-shell.desktop"
if [[ -f "assets/icon_256.png" ]]; then
    cp "assets/icon_256.png" "$TAR_STAGE/remote-shell.png"
fi
tar -C "$TAR_STAGE" -czf "$DIST_DIR/Remote-Shell-linux-x86_64.tar.gz" .
echo "Built tar.gz: $DIST_DIR/Remote-Shell-linux-x86_64.tar.gz"
# === END: [2026-12-09] Сборка DEB-пакета и tar.gz архива Remote Shell для Linux x86_64 ===
