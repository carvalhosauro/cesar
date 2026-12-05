#!/usr/bin/env bash
# Installs a development build of Cesar for the current user (no sudo):
# icons into ~/.local/share/icons/hicolor and a menu entry pointing at target/release/cesar.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
DATA="${XDG_DATA_HOME:-$HOME/.local/share}"

cargo build --release --manifest-path "$ROOT/Cargo.toml"

for dir in "$ROOT"/resources/icons/hicolor/*/apps; do
  size="$(basename "$(dirname "$dir")")"
  install -Dm644 "$dir/app.cesar.Cesar.png" "$DATA/icons/hicolor/$size/apps/app.cesar.Cesar.png"
  install -Dm644 "$dir/app.cesar.Cesar.Window.png" "$DATA/icons/hicolor/$size/apps/app.cesar.Cesar.Window.png"
done

install -Dm644 "$ROOT/data/app.cesar.Cesar.desktop" "$DATA/applications/app.cesar.Cesar.desktop"
sed -i "s|^Exec=cesar|Exec=$ROOT/target/release/cesar|" "$DATA/applications/app.cesar.Cesar.desktop"

gtk-update-icon-cache -q -t "$DATA/icons/hicolor" 2>/dev/null || true
update-desktop-database -q "$DATA/applications" 2>/dev/null || true
echo "Cesar instalado: procure \"Cesar\" no menu (Meta)."
