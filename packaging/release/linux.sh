#!/usr/bin/env bash
# Makes the two Linux downloads from target/release: one .deb (Ubuntu, Debian, Mint) and one .tar.gz with
# install.sh (Fedora, Arch and the rest). WHY: one file should install all ten apps, without a store.
set -euo pipefail
cd "$(dirname "$0")/../.."; V=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
OUT="$PWD/dist"; S=$(mktemp -d); mkdir -p "$OUT"
stage() { # $1 = folder for programs, $2 = menu entries, $3 = icons, $4 = path that menu entries start the programs from
  mkdir -p "$1" "$2" "$3"
  cp packaging/fonts/NotoSansDevanagari-Regular.ttf packaging/fonts/NotoSans-copyright.txt LICENSE-APACHE NOTICE "$1/"
  while IFS='|' read -r id name about cats; do
    install -m755 "target/release/$id" "$1/$id"; cp "apps/$id/packaging/store300.png" "$3/kalasuite-$id.png"
    printf '[Desktop Entry]\nType=Application\nName=%s\nComment=%s\nExec="%s/%s"\nIcon=kalasuite-%s\nTerminal=false\nCategories=%s\n' \
      "$name" "$about" "$4" "$id" "$id" "$cats" >"$2/kalasuite-$id.desktop"
  done < packaging/release/apps.tsv
}
# --- .deb: programs go to /opt/kalasuite, so names such as "patra" cannot clash with system commands.
D="$S/deb"; I=usr/share/icons/hicolor/256x256/apps
stage "$D/opt/kalasuite" "$D/usr/share/applications" "$D/$I" /opt/kalasuite
mkdir -p "$D/DEBIAN"
cat >"$D/DEBIAN/control" <<C
Package: kalasuite
Version: $V
Architecture: amd64
Maintainer: Kanak Prabhakar <kanakprabhakar72@gmail.com>
Section: graphics
Priority: optional
Installed-Size: $(du -sk "$D" | cut -f1)
Depends: libc6 (>= 2.35), libgcc-s1, libx11-6, libx11-xcb1, libxcursor1, libxi6, libxrandr2, libxkbcommon0, libxkbcommon-x11-0, libwayland-client0, libwayland-cursor0, libwayland-egl1, libgl1, libegl1
Recommends: xdg-desktop-portal, pulseaudio-utils
Homepage: https://kanakprabhakar.online/kalasuite
Description: Ten small offline creative apps with an AI assistant
 Photo, vector, slides, writing, beats, painting, flipbook, layout, CAD and PDF.
C
dpkg-deb --root-owner-group -Zxz --build "$D" "$OUT/KalaSuite-Linux.deb" >/dev/null
# --- .tar.gz: install.sh copies everything into the user's own home folder, so it needs no admin password.
T="$S/KalaSuite"; stage "$T/apps" "$T/menu" "$T/icons" @HERE@
cat >"$T/install.sh" <<'I_END'
#!/usr/bin/env bash
# Installs all ten KalaSuite apps for this user. Remove them later with:  ./install.sh --remove
set -euo pipefail
cd "$(dirname "$(readlink -f "$0")")"
data="${XDG_DATA_HOME:-$HOME/.local/share}"; to="$data/kalasuite"; menu="$data/applications"; icons="$data/icons/hicolor/256x256/apps"
if [ "${1:-}" = --remove ]; then rm -rf -- "$to"; rm -f -- "$menu"/kalasuite-*.desktop "$icons"/kalasuite-*.png; echo "KalaSuite removed."; exit; fi
mkdir -p "$to" "$menu" "$icons"
cp -f apps/* "$to/"; cp -f icons/* "$icons/"
for f in menu/*.desktop; do sed "s|@HERE@|$to|" "$f" >"$menu/$(basename "$f")"; done
update-desktop-database "$menu" 2>/dev/null || true
echo "Done. Look for Prakash Photo, Patra PDF and the other eight apps in your app menu."
I_END
chmod 755 "$T/install.sh"
tar -C "$S" --owner=0 --group=0 -czf "$OUT/KalaSuite-Linux.tar.gz" KalaSuite
rm -rf -- "$S"; ls -lh "$OUT"
