#!/usr/bin/env bash
# Installs a development build of Cesar for the current user (no sudo):
# icons into ~/.local/share/icons/hicolor and a menu entry pointing at target/release/cesar.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
DATA="${XDG_DATA_HOME:-$HOME/.local/share}"

cargo build --release --manifest-path "$ROOT/Cargo.toml"

for dir in "$ROOT"/resources/icons/hicolor/*/apps; do
  size="$(basename "$(dirname "$dir")")"
  for icon in "$dir"/app.cesar.Cesar*.png "$dir"/app.cesar.Cesar*.svg; do
    [ -e "$icon" ] && install -Dm644 "$icon" "$DATA/icons/hicolor/$size/apps/$(basename "$icon")"
  done
done

install -Dm644 "$ROOT/data/app.cesar.Cesar.desktop" "$DATA/applications/app.cesar.Cesar.desktop"
sed -i "s|^Exec=cesar|Exec=$ROOT/target/release/cesar|" "$DATA/applications/app.cesar.Cesar.desktop"

install -Dm755 "$ROOT/target/release/cesar-mcp" "$HOME/.local/bin/cesar-mcp"

gtk-update-icon-cache -q -t "$DATA/icons/hicolor" 2>/dev/null || true
update-desktop-database -q "$DATA/applications" 2>/dev/null || true
echo "Cesar instalado: procure \"Cesar\" no menu (Meta)."
echo "Agentes: claude mcp add cesar -- $HOME/.local/bin/cesar-mcp"
