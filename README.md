# xremoto (Xbox Mirror)

Cliente nativo en Rust para jugar a tu Xbox (juego remoto / xHome) desde cualquier PC con Linux, con el mínimo retardo.

- WebRTC con [str0m](https://github.com/algesten/str0m), sin búferes extra; la entrada se envía en cuanto cambia.
- Vídeo H.264 con FFmpeg propio, mínimo y estático: NVDEC (NVIDIA), VAAPI (Intel/AMD) o software.
- Mandos (hasta 4, con vibración) y teclado/ratón como mando virtual (ratón → stick derecho).
- Panel de ajustes (egui) para teclas, ratón, vídeo y audio.

## Compilar

```sh
./ffmpeg/build.sh          # una vez: compila FFmpeg en ffmpeg/out (~1 min)
cargo build --release
```

Necesita SDL2 y libva (con sus `-devel`), clang/libclang, git y curl.

## Uso

```sh
xremoto login              # inicia sesión con tu cuenta Microsoft (o: login --greenlight)
xremoto consolas           # lista tus consolas
xremoto                    # conecta (enciende la consola si está en reposo)
xremoto ajustes            # panel de ajustes
```

Teclas: F11 pantalla completa · F12 soltar/capturar ratón · F9/F10 sensibilidad del ratón · Ctrl+Shift+Q salir.

Configuración en `~/.config/xremoto/config.toml`; sesión en `~/.config/xremoto/tokens.json` (permisos 600).

Protocolo basado en el trabajo de [Greenlight](https://github.com/unknownskl/greenlight) / xbox-xcloud-player.
