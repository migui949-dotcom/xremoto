#!/usr/bin/env bash
# Compila un FFmpeg mínimo y estático para xremoto (no toca el sistema).
# Solo: decodificadores H.264/HEVC/Opus + aceleración VAAPI (Intel/AMD) y NVDEC (NVIDIA).
set -euo pipefail

HERE="$(cd "$(dirname "$0")" && pwd)"
SRC="${FFMPEG_SRC:-$HERE/src}"
OUT="${FFMPEG_OUT:-$HERE/out}"
TOOLS="${FFMPEG_TOOLS:-$HERE/tools}"
JOBS="$(nproc)"

FFMPEG_VER=8.0.1
NASM_VER=2.16.03
NVHDR_TAG=n13.0.19.0

mkdir -p "$SRC" "$OUT" "$TOOLS"
export PATH="$TOOLS/bin:$PATH"

fetch() { # url destino
    [ -f "$2" ] || curl -fL --retry 3 -o "$2.part" "$1" && mv -f "$2.part" "$2" 2>/dev/null || true
    [ -f "$2" ] || { echo "no se pudo descargar $1" >&2; exit 1; }
}

# 1) nasm (ensamblador para las rutinas SIMD del decodificador)
if ! command -v nasm >/dev/null; then
    echo ">> nasm $NASM_VER"
    fetch "https://www.nasm.us/pub/nasm/releasebuilds/$NASM_VER/nasm-$NASM_VER.tar.xz" "$SRC/nasm.tar.xz"
    rm -rf "$SRC/nasm" && mkdir "$SRC/nasm" && tar -xf "$SRC/nasm.tar.xz" -C "$SRC/nasm" --strip-components=1
    (cd "$SRC/nasm" && ./configure --prefix="$TOOLS" >/dev/null && make -j"$JOBS" >/dev/null && make install >/dev/null)
fi

# 2) cabeceras de NVDEC/CUDA (solo cabeceras; el driver se carga en tiempo de ejecución)
if [ ! -f "$OUT/include/ffnvcodec/dynlink_cuda.h" ]; then
    echo ">> nv-codec-headers $NVHDR_TAG"
    rm -rf "$SRC/nv-codec-headers"
    git clone -q --depth 1 --branch "$NVHDR_TAG" https://github.com/FFmpeg/nv-codec-headers.git "$SRC/nv-codec-headers"
    make -C "$SRC/nv-codec-headers" PREFIX="$OUT" install >/dev/null
fi

# 3) FFmpeg
echo ">> FFmpeg $FFMPEG_VER"
fetch "https://ffmpeg.org/releases/ffmpeg-$FFMPEG_VER.tar.xz" "$SRC/ffmpeg.tar.xz"
rm -rf "$SRC/ffmpeg" && mkdir "$SRC/ffmpeg" && tar -xf "$SRC/ffmpeg.tar.xz" -C "$SRC/ffmpeg" --strip-components=1
cd "$SRC/ffmpeg"
PKG_CONFIG_PATH="$OUT/lib/pkgconfig:${PKG_CONFIG_PATH:-}" ./configure \
    --prefix="$OUT" \
    --enable-static --disable-shared --enable-pic \
    --disable-programs --disable-doc --disable-network --disable-autodetect \
    --disable-avdevice --disable-avfilter \
    --disable-everything \
    --enable-decoder=h264,hevc,opus \
    --enable-parser=h264,hevc,opus \
    --enable-vaapi --enable-ffnvcodec --enable-nvdec \
    --enable-hwaccel=h264_vaapi,hevc_vaapi,h264_nvdec,hevc_nvdec \
    --enable-swscale --enable-swresample \
    --extra-cflags="-O3" >/dev/null
make -j"$JOBS" >/dev/null
make install >/dev/null
echo ">> listo: $OUT"
