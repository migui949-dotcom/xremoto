#!/bin/sh
# Instala Xbox Mirror para tu usuario (no necesita contraseña de administrador).
set -e
D="$(cd "$(dirname "$0")" && pwd)"
DATA="${XDG_DATA_HOME:-$HOME/.local/share}"
APP="$HOME/.local/opt/xbox-mirror"
BIN="$HOME/.local/bin"

mkdir -p "$APP" "$BIN" "$DATA/applications" "$DATA/icons/hicolor/scalable/apps"
install -m 755 "$D/xremoto" "$APP/xremoto"
ln -sf "$APP/xremoto" "$BIN/xremoto"
install -m 644 "$D/xbox-mirror.svg" "$DATA/icons/hicolor/scalable/apps/xbox-mirror.svg"
install -m 755 "$D/desinstalar.sh" "$APP/desinstalar.sh"

cat > "$DATA/applications/xbox-mirror.desktop" <<DESK
[Desktop Entry]
Type=Application
Name=Xbox Mirror
GenericName=Juego remoto de Xbox
Comment=Juega a tu Xbox desde este PC con el mínimo retardo
Exec=$APP/xremoto jugar
Icon=xbox-mirror
Terminal=false
Categories=Game;
Keywords=xbox;remote;stream;xremoto;
StartupWMClass=xremoto
Actions=ajustes;

[Desktop Action ajustes]
Name=Ajustes (cuenta, teclas, calidad)
Exec=$APP/xremoto ajustes
DESK

cat > "$DATA/applications/xbox-mirror-ajustes.desktop" <<DESK
[Desktop Entry]
Type=Application
Name=Xbox Mirror — Ajustes
Comment=Cuenta, consola, teclas, ratón, calidad y audio de Xbox Mirror
Exec=$APP/xremoto ajustes
Icon=xbox-mirror
Terminal=false
Categories=Game;
StartupWMClass=xremoto-ajustes
DESK

update-desktop-database "$DATA/applications" >/dev/null 2>&1 || true
gtk-update-icon-cache -q "$DATA/icons/hicolor" >/dev/null 2>&1 || true

echo
echo "  ✓ Xbox Mirror instalado."
if ! (ldconfig -p 2>/dev/null | grep -q 'libva.so.2'); then
    echo
    echo "  ⚠ Falta libva (vídeo por la gráfica). Instálala con el gestor de paquetes:"
    echo "      Ubuntu/Debian/Mint:  sudo apt install libva2 libva-drm2"
    echo "      Fedora:              sudo dnf install libva"
    echo "      Arch:                sudo pacman -S libva"
fi
echo
echo "  Abre «Xbox Mirror — Ajustes» desde el menú de aplicaciones para iniciar sesión."
echo
