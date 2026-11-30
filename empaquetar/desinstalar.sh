#!/bin/sh
# Quita Xbox Mirror. Tu configuración y sesión (~/.config/xremoto) se conservan;
# bórrala a mano si quieres:  rm -r ~/.config/xremoto
DATA="${XDG_DATA_HOME:-$HOME/.local/share}"
rm -f "$DATA/applications/xbox-mirror.desktop" "$DATA/applications/xbox-mirror-ajustes.desktop" \
      "$DATA/icons/hicolor/scalable/apps/xbox-mirror.svg"
[ -L "$HOME/.local/bin/xremoto" ] && rm -f "$HOME/.local/bin/xremoto"
rm -rf "$HOME/.local/opt/xbox-mirror"
update-desktop-database "$DATA/applications" >/dev/null 2>&1 || true
echo "Xbox Mirror desinstalado."
