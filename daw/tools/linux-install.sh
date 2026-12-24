#!/bin/bash
# Put the release build in your home folder's own places (~/.local), so Linux knows Prismo as an
# app and opens .prismo and .wish files with it. No root, and nothing outside ~/.local.
set -eu
cd "$(dirname "$0")/.."
to="${XDG_DATA_HOME:-$HOME/.local/share}"
bin="$HOME/.local/bin"
cargo build --release
install -Dm755 target/release/prismo "$bin/prismo"
id=tech.normalvector.prismo
install -Dm644 share/$id.xml "$to/mime/packages/$id.xml"
mkdir -p "$to/applications"
sed "s|^Exec=prismo|Exec=\"$bin/prismo\"|" share/$id.desktop > "$to/applications/$id.desktop"
icons="$to/icons/hicolor/scalable"
install -Dm644 ../brand/prismo-app-icon.svg "$icons/apps/$id.svg"
install -Dm644 ../brand/prismo-file-project.svg "$icons/mimetypes/application-x-prismo-project.svg"
install -Dm644 ../brand/prismo-file-wish.svg "$icons/mimetypes/text-x-wish.svg"
! command -v update-mime-database > /dev/null || update-mime-database "$to/mime"
! command -v update-desktop-database > /dev/null || update-desktop-database "$to/applications"
echo "installed $bin/prismo"
