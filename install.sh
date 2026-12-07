#!/usr/bin/env bash
# Install PedalMate for the current user, with an app-menu entry and icon.
#
#   ./install.sh              install, or update to this version
#   ./install.sh --uninstall  remove the program, menu entry and icons
#                             (your settings and rides are kept)
#
# It also installs `pedalmate-update`, which updates to the newest release
# with one command.
#
# In the downloaded PedalMate-*-linux-x64.tar.gz this installs the ready-built
# program. In a copy of the source code it builds it first, which needs Rust;
# run it again after `git pull` to update.
set -euo pipefail
cd "$(dirname "$0")"

bin="$HOME/.local/bin/pedalmate"
icons="$HOME/.local/share/icons/hicolor"
apps="$HOME/.local/share/applications"

case "${1:-}" in
    "") ;;
    --uninstall)
        rm -f "$bin" "$bin-update" "$apps/pedalmate.desktop" "$icons/scalable/apps/pedalmate.svg"
        for size in 48 64 128 256; do
            rm -f "$icons/${size}x${size}/apps/pedalmate.png"
        done
        gtk-update-icon-cache -q "$icons" 2>/dev/null || true
        update-desktop-database "$apps" 2>/dev/null || true
        echo "PedalMate removed. Your settings and rides are still in ~/.local/share/pedalmate/."
        exit 0
        ;;
    *)
        echo "Usage: ./install.sh [--uninstall]" >&2
        exit 2
        ;;
esac

if [ -f Cargo.toml ]; then
    cargo build --release
    program="${CARGO_TARGET_DIR:-target}/release/pedalmate"
else
    program=./pedalmate
fi
install -Dm755 "$program" "$bin"
install -Dm755 packaging/linux/pedalmate-update "$bin-update"

# Desktop menus do not always search ~/.local/bin, so use the full path.
for size in 48 64 128 256; do
    install -Dm644 "packaging/icons/pedalmate-$size.png" "$icons/${size}x${size}/apps/pedalmate.png"
done
install -Dm644 packaging/icons/pedalmate.svg "$icons/scalable/apps/pedalmate.svg"
gtk-update-icon-cache -q "$icons" 2>/dev/null || true

mkdir -p "$apps"
sed "s|^Exec=.*|Exec=$bin|" packaging/pedalmate.desktop > "$apps/pedalmate.desktop"
update-desktop-database "$apps" 2>/dev/null || true

echo
echo "PedalMate installed. Open it from your app menu, or run: $bin"
echo "To update to a new release later, run: pedalmate-update"
