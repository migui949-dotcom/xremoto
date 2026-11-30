#!/bin/sh
# Quita xremoto. Tu configuración y sesión (~/.config/xremoto) se conservan;
# bórrala a mano si quieres:  rm -r ~/.config/xremoto
DATA="${XDG_DATA_HOME:-$HOME/.local/share}"
rm -f "$DATA/applications/xremoto.desktop" "$DATA/applications/xremoto-ajustes.desktop" \
      "$DATA/icons/hicolor/scalable/apps/xremoto.svg"
[ -L "$HOME/.local/bin/xremoto" ] && rm -f "$HOME/.local/bin/xremoto"
rm -rf "$HOME/.local/opt/xremoto"
update-desktop-database "$DATA/applications" >/dev/null 2>&1 || true
echo "xremoto desinstalado."
