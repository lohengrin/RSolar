#!/bin/sh
# Install RSolar from the release tarball.
#   sudo ./install.sh      -> /usr/local plus the udev rule
#   ./install.sh           -> ~/.local (the udev rule must then be installed by hand)
set -e
here=$(cd "$(dirname "$0")" && pwd)
if [ "$(id -u)" = 0 ]; then prefix=${PREFIX:-/usr/local}; else prefix=${PREFIX:-$HOME/.local}; fi

install -Dm755 "$here/rsolar" "$prefix/bin/rsolar"
install -Dm644 "$here/icon-256.png" "$prefix/share/icons/hicolor/256x256/apps/rsolar.png"
install -Dm644 "$here/icon-64.png" "$prefix/share/icons/hicolor/64x64/apps/rsolar.png"
install -Dm644 "$here/rsolar.desktop" "$prefix/share/applications/rsolar.desktop"
sed -i "s|^Exec=.*|Exec=$prefix/bin/rsolar|" "$prefix/share/applications/rsolar.desktop"
echo "Installed to $prefix"

if [ "$(id -u)" = 0 ]; then
    install -Dm644 "$here/99-rsolar.rules" /etc/udev/rules.d/99-rsolar.rules
    udevadm control --reload-rules || true
    udevadm trigger --subsystem-match=hidraw --action=add || true
    echo "udev rule installed; unplug and replug the receiver."
else
    echo "To let your user access the receiver, run as root:"
    echo "  sudo install -Dm644 '$here/99-rsolar.rules' /etc/udev/rules.d/99-rsolar.rules"
    echo "  sudo udevadm control --reload-rules && sudo udevadm trigger"
    echo "then unplug and replug the receiver."
fi
case ":$PATH:" in *":$prefix/bin:"*) ;; *) echo "Note: $prefix/bin is not in your PATH." ;; esac
