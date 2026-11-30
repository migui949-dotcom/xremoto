#!/usr/bin/env bash
# Compila el binario portable dentro de un contenedor Ubuntu 22.04 y genera dist/*.tar.gz
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
VER="$(grep -m1 '^version' "$ROOT/Cargo.toml" | cut -d'"' -f2)"
NAME="xbox-mirror"
TARBALL="xbox-mirror-linux-x86_64.tar.gz"   # nombre fijo: el enlace «latest/download» no cambia
ENGINE="$(command -v podman || command -v docker)"

"$ENGINE" build -q -t xremoto-build "$ROOT/empaquetar" >/dev/null
"$ENGINE" volume create xremoto-cargo >/dev/null 2>&1 || true
"$ENGINE" run --rm \
    -v "$ROOT:/src:z" -v xremoto-cargo:/root/.cargo/registry \
    -w /src \
    -e CARGO_TARGET_DIR=/src/target-portable \
    -e FFMPEG_SRC=/src/ffmpeg/portable/src -e FFMPEG_OUT=/src/ffmpeg/portable/out -e FFMPEG_TOOLS=/src/ffmpeg/portable/tools \
    -e FFMPEG_DIR=/src/ffmpeg/portable/out -e FFMPEG_PKG_CONFIG_PATH=/src/ffmpeg/portable/out/lib/pkgconfig \
    -e BINDGEN_EXTRA_CLANG_ARGS= \
    xremoto-build bash -c '
        set -e
        [ -f ffmpeg/portable/out/lib/libavcodec.a ] || ./ffmpeg/build.sh
        cargo build --release --features portable
        strip target-portable/release/xremoto'

DIST="$ROOT/dist/$NAME"
rm -rf "$DIST" && mkdir -p "$DIST"
cp "$ROOT/target-portable/release/xremoto" "$DIST/"
cp "$ROOT/empaquetar/"{instalar.sh,desinstalar.sh,LEEME.txt,xbox-mirror.svg} "$DIST/"
chmod +x "$DIST/"*.sh "$DIST/xremoto"
echo "$VER" > "$DIST/VERSION"
tar -C "$ROOT/dist" -czf "$ROOT/dist/$TARBALL" "$NAME"
echo "$ROOT/dist/$TARBALL (v$VER)"
