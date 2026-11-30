#!/bin/sh
# Instala xremoto para tu usuario (no necesita contraseña de administrador).
set -e
D="$(cd "$(dirname "$0")" && pwd)"
DATA="${XDG_DATA_HOME:-$HOME/.local/share}"
APP="$HOME/.local/opt/xremoto"
BIN="$HOME/.local/bin"

# Limpia la instalación con el nombre antiguo («Xbox Mirror», v0.1.0) si existe
rm -rf "$HOME/.local/opt/xbox-mirror"
rm -f "$DATA/applications/xbox-mirror.desktop" "$DATA/applications/xbox-mirror-ajustes.desktop" \
      "$DATA/icons/hicolor/scalable/apps/xbox-mirror.svg"

mkdir -p "$APP" "$BIN" "$DATA/applications" "$DATA/icons/hicolor/scalable/apps"
install -m 755 "$D/xremoto" "$APP/xremoto"
ln -sf "$APP/xremoto" "$BIN/xremoto"
install -m 644 "$D/xremoto.svg" "$DATA/icons/hicolor/scalable/apps/xremoto.svg"
install -m 755 "$D/desinstalar.sh" "$APP/desinstalar.sh"

cat > "$DATA/applications/xremoto.desktop" <<DESK
[Desktop Entry]
Type=Application
Name=xremoto
GenericName=Juego remoto de Xbox
Comment=Juega a tu Xbox desde este PC con el mínimo retardo
Exec=$APP/xremoto jugar
Icon=xremoto
Terminal=false
Categories=Game;
Keywords=xbox;remote;stream;xremoto;
StartupWMClass=xremoto
Actions=ajustes;

[Desktop Action ajustes]
Name=Ajustes (cuenta, teclas, calidad)
Exec=$APP/xremoto ajustes
DESK

cat > "$DATA/applications/xremoto-ajustes.desktop" <<DESK
[Desktop Entry]
Type=Application
Name=xremoto — Ajustes
Comment=Cuenta, consola, teclas, ratón, calidad y audio de xremoto
Exec=$APP/xremoto ajustes
Icon=xremoto
Terminal=false
Categories=Game;
StartupWMClass=xremoto-ajustes
DESK

update-desktop-database "$DATA/applications" >/dev/null 2>&1 || true
gtk-update-icon-cache -q "$DATA/icons/hicolor" >/dev/null 2>&1 || true

echo
echo "  ✓ xremoto instalado."
if ! (ldconfig -p 2>/dev/null | grep -q 'libva.so.2'); then
    echo
    echo "  ⚠ Falta libva (vídeo por la gráfica). Instálala con el gestor de paquetes:"
    echo "      Ubuntu/Debian/Mint:  sudo apt install libva2 libva-drm2"
    echo "      Fedora:              sudo dnf install libva"
    echo "      Arch:                sudo pacman -S libva"
fi
echo
echo "  Abre «xremoto — Ajustes» desde el menú de aplicaciones para iniciar sesión."
echo
