#!/bin/sh
# Installs Affice for the current user: the binary in ~/.local/bin, the menu entry and the icon.
set -e
here=$(cd "$(dirname "$0")" && pwd)
prefix=${PREFIX:-$HOME/.local}
install -Dm755 "$here/affice" "$prefix/bin/affice"
install -Dm644 "$here/affice.desktop" "$prefix/share/applications/affice.desktop"
install -Dm644 "$here/affice.png" "$prefix/share/icons/hicolor/256x256/apps/affice.png"
echo "Installed Affice to $prefix/bin/affice"
