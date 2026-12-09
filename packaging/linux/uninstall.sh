#!/bin/sh
# Remove what install.sh installed (same privileges / PREFIX as for install).
set -e
if [ "$(id -u)" = 0 ]; then prefix=${PREFIX:-/usr/local}; else prefix=${PREFIX:-$HOME/.local}; fi
rm -f "$prefix/bin/rsolar" \
      "$prefix/share/applications/rsolar.desktop" \
      "$prefix/share/icons/hicolor/64x64/apps/rsolar.png" \
      "$prefix/share/icons/hicolor/256x256/apps/rsolar.png"
if [ "$(id -u)" = 0 ]; then
    rm -f /etc/udev/rules.d/99-rsolar.rules
    udevadm control --reload-rules || true
fi
echo "Removed from $prefix (user data in ~/.local/share/rsolar is kept)."
