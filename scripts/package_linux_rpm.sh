#!/usr/bin/env bash
# === START: [2026-12-09] Сборка RPM-пакета Remote Shell для RHEL / AlmaLinux / Rocky Linux 9 / Fedora ===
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
RPM_TOP="$ROOT_DIR/target/rpmbuild"
rm -rf "$RPM_TOP"
mkdir -p "$DIST_DIR" "$RPM_TOP"/{BUILD,RPMS,SOURCES,SPECS,SRPMS}

cat > "$RPM_TOP/SPECS/remote-shell.spec" << EOF
%define _build_id_links none

Name:           remote-shell
Version:        ${VERSION}
Release:        1%{?dist}
Summary:        Lightweight cross-platform SSH, SFTP and RDP client
License:        MIT
Requires:       libX11, libwayland-client, libxkbcommon, mesa-libGL, gtk3

%description
Remote Shell is a fast native Rust SSH, SFTP and RDP client with splits,
command autocomplete, and encrypted cross-device sync.

%install
mkdir -p %{buildroot}%{_bindir}
mkdir -p %{buildroot}%{_datadir}/applications
mkdir -p %{buildroot}%{_datadir}/icons/hicolor/256x256/apps
install -m 0755 "${ROOT_DIR}/${BIN_PATH}" %{buildroot}%{_bindir}/remote-shell
if [ -f "${ROOT_DIR}/assets/icon_256.png" ]; then
    install -m 0644 "${ROOT_DIR}/assets/icon_256.png" %{buildroot}%{_datadir}/icons/hicolor/256x256/apps/remote-shell.png
fi
cat > %{buildroot}%{_datadir}/applications/remote-shell.desktop << 'DESK'
[Desktop Entry]
Name=Remote Shell
Comment=Lightweight cross-platform SSH, SFTP and RDP client
Exec=remote-shell
Icon=remote-shell
Terminal=false
Type=Application
Categories=Network;RemoteAccess;Utility;
DESK

%files
%{_bindir}/remote-shell
%{_datadir}/applications/remote-shell.desktop
%{_datadir}/icons/hicolor/256x256/apps/remote-shell.png
EOF

rpmbuild --define "_topdir $RPM_TOP" -bb "$RPM_TOP/SPECS/remote-shell.spec"
find "$RPM_TOP/RPMS" -name '*.rpm' -exec cp {} "$DIST_DIR/" \;
echo "Built RPM in $DIST_DIR:"
ls -la "$DIST_DIR"/*.rpm
# === END: [2026-12-09] Сборка RPM-пакета Remote Shell для RHEL / AlmaLinux / Rocky Linux 9 / Fedora ===
