#!/bin/sh
# Installs Fieldmouse for you alone, in ~/.local.
#   ./install.sh                            install or update
#   ./install.sh uninstall                  remove it (your profiles stay in ~/.config/fieldmouse)
#   sudo PREFIX=/usr/local ./install.sh     for everybody
#   DESTDIR=pkg PREFIX=/usr ./install.sh    for packages
set -eu
cd "$(dirname "$0")"

ID=io.github.dsk1ra.Fieldmouse
PREFIX=${PREFIX:-$HOME/.local}
TO=${DESTDIR:-}$PREFIX
RULE=70-fieldmouse.rules
ADMIN=
[ "$(id -u)" = 0 ] || ADMIN=sudo

refresh() {
    [ -z "${DESTDIR:-}" ] || return 0
    update-desktop-database -q "$TO/share/applications" 2>/dev/null || true
    gtk-update-icon-cache -qtf "$TO/share/icons/hicolor" 2>/dev/null || true
}

if [ "${1:-}" = uninstall ]; then
    [ ! -x "$TO/bin/fieldmouse" ] || "$TO/bin/fieldmouse" tray off || true
    rm -f "$TO/bin/fieldmouse" "$TO/bin/fieldmouse-app" "$TO/share/applications/$ID.desktop" \
        "$TO/share/metainfo/$ID.metainfo.xml" "$TO/share/icons/hicolor/scalable/apps/$ID.svg" \
        "$TO/share/icons/hicolor/symbolic/apps/$ID-symbolic.svg"
    refresh
    if [ -e "/etc/udev/rules.d/$RULE" ]; then
        echo "Removing the udev rule:"
        $ADMIN rm "/etc/udev/rules.d/$RULE"
    fi
    echo "Fieldmouse is removed."
    exit
fi

if [ -d bin ]; then
    from=bin # a release archive
elif command -v cargo >/dev/null && pkg-config --exists "libadwaita-1 >= 1.7" 2>/dev/null; then
    cargo build --release --locked
    from=target/release
elif [ -x target/release/fieldmouse-app ]; then
    from=target/release
else
    echo "To build Fieldmouse you need Rust 1.92 or newer, GTK 4.18 and libadwaita 1.7:" >&2
    echo "  Fedora:  sudo dnf install cargo gtk4-devel libadwaita-devel" >&2
    echo "  Arch:    sudo pacman -S --needed rust gtk4 libadwaita" >&2
    echo "  Debian:  sudo apt install cargo libgtk-4-dev libadwaita-1-dev" >&2
    exit 1
fi

install -Dm755 "$from/fieldmouse" "$TO/bin/fieldmouse"
install -Dm755 "$from/fieldmouse-app" "$TO/bin/fieldmouse-app"
install -Dm644 "data/$ID.svg" "$TO/share/icons/hicolor/scalable/apps/$ID.svg"
install -Dm644 "data/$ID-symbolic.svg" "$TO/share/icons/hicolor/symbolic/apps/$ID-symbolic.svg"
install -Dm644 "data/$ID.metainfo.xml" "$TO/share/metainfo/$ID.metainfo.xml"
install -Dm644 "data/$ID.desktop" "$TO/share/applications/$ID.desktop"
case $PREFIX in
    /usr | /usr/local) ;;
    *) sed -i "s|^Exec=fieldmouse-app|Exec=$PREFIX/bin/fieldmouse-app|" "$TO/share/applications/$ID.desktop" ;;
esac
refresh

if [ -n "${DESTDIR:-}" ]; then
    install -Dm644 "data/$RULE" "$TO/lib/udev/rules.d/$RULE"
elif ! cmp -s "data/$RULE" "/etc/udev/rules.d/$RULE"; then
    echo "Your account needs access to the mouse's receiver. This installs a udev rule for it:"
    $ADMIN install -Dm644 "data/$RULE" "/etc/udev/rules.d/$RULE"
    $ADMIN udevadm control --reload
    $ADMIN udevadm trigger --subsystem-match=hidraw
fi
echo "Fieldmouse is installed. Find it in your apps, or run: fieldmouse --help"
