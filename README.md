<div align="center">

<img src="empaquetar/xremoto.svg" width="110" alt="">

# xremoto

**Juega a tu Xbox desde cualquier PC con Linux, con el mínimo retardo.**

<a href="https://github.com/migui949-dotcom/xremoto/releases/latest/download/xremoto-linux-x86_64.tar.gz"><img src="https://img.shields.io/badge/⬇_Descargar-xremoto_para_Linux-107C10?style=for-the-badge" alt="Descargar xremoto para Linux" height="48"></a>

<sub>Linux de 64 bits · Ubuntu 22.04+, Linux Mint 21+, Debian 12+, Fedora, Arch, openSUSE…</sub>

<img src="docs/capturas/partida.png" width="760" alt="xremoto mostrando el inicio de la Xbox">

</div>

---

## ⬇️ Descargar e instalar (2 minutos)

1. **Descarga** el archivo pulsando el botón verde de arriba
   (o en la página de [**Releases**](https://github.com/migui949-dotcom/xremoto/releases/latest), apartado *Assets*:
   `xremoto-linux-x86_64.tar.gz`).
2. **Descomprímelo**: clic derecho sobre el archivo → *Extraer aquí*. Aparece la carpeta `xremoto`.
3. **Instala**: entra en la carpeta, clic derecho en un hueco vacío → *Abrir en terminal*, y escribe:
   ```sh
   ./instalar.sh
   ```
   No pide contraseña: se instala solo para tu usuario.
4. Abre **xremoto** desde el menú de aplicaciones y pulsa **Iniciar sesión**.

¿Prefieres la terminal? Todo de una vez:

```sh
curl -fLO https://github.com/migui949-dotcom/xremoto/releases/latest/download/xremoto-linux-x86_64.tar.gz
tar -xzf xremoto-linux-x86_64.tar.gz && ./xremoto/instalar.sh
```

### 🔄 Actualizar

Desde la v0.4.0, xremoto avisa al abrirse cuando hay una versión nueva: pulsa **Actualizar** y luego **Reiniciar xremoto**. También desde la terminal: `xremoto actualizar`.
Si tienes una versión anterior a la 0.4.0, descárgala e instálala otra vez como arriba (una sola vez; tus ajustes y tu sesión se conservan).
Para no buscar actualizaciones: `buscar_actualizaciones = false` en `~/.config/xremoto/config.toml`.

---

## 🎮 Primeros pasos

### 1. Prepara la Xbox (una sola vez)

- **Ajustes › Dispositivos y conexiones › Funciones remotas** → activa *Habilitar funciones remotas*.
- **Ajustes › General › Modo de energía** → *Suspensión* (así xremoto puede encenderla a distancia).

### 2. Inicia sesión

Abre **xremoto**; en la pestaña **Inicio** pulsa **Iniciar sesión**. Se abre el navegador: introduce el código
que te muestra la app y entra con la cuenta de Microsoft de tu Xbox.

<img src="docs/capturas/login.png" width="560" alt="Pestaña Inicio sin sesión iniciada">

Cuando termines verás tus consolas. Elige una (o déjalo en *Automática*) y pulsa **▶ Jugar**.

<img src="docs/capturas/cuenta.png" width="560" alt="Pestaña Inicio con la consola y el botón Jugar">

### 3. ¡A jugar!

A partir de ahora: abre **xremoto** y pulsa **▶ Jugar** (el botón está en todas las pestañas). Si la consola está en reposo, se enciende sola.
Al salir de la partida vuelves a la ventana de xremoto. ¿Prisa? Clic derecho en el icono del menú → **Jugar directamente**.

| Tecla | Acción |
|---|---|
| **F8** | Abrir los ajustes sin salir de la partida (controles y ratón se aplican al guardar) |
| **F11** | Pantalla completa |
| **F12** | Soltar / capturar el ratón |
| **F9 / F10** | Bajar / subir la sensibilidad del ratón (se guarda) |
| **Ctrl + Mayús + Q** | Salir |

Funcionan los mandos (hasta 4, con vibración) y también **teclado y ratón**: el ratón mueve la cámara (stick derecho).

---

## ⚙️ Ajustes

Todo se configura en la misma ventana de xremoto, en sus pestañas. Los cambios se guardan con **Guardar** y se aplican al pulsar **Jugar**.

### Teclas a tu gusto

Pulsa **+** junto a cualquier botón del mando y después la tecla o el botón del ratón que quieras. **✕** la quita.

<img src="docs/capturas/controles.png" width="560" alt="Pestaña Controles con la asignación de teclas">

### Calidad según tu conexión

¿WiFi flojo o juegas fuera de casa? Baja la calidad: menos datos = menos cortes. Siempre a 60 fps.

| Nivel | Resolución | Datos | Para |
|---|---|---|---|
| Máxima | 1080p | sin límite (~15–20 Mbps) | cable o WiFi muy bueno |
| Alta | 1080p | 10 Mbps | |
| Media | 720p | 6 Mbps | WiFi normal |
| Baja | 720p | 3 Mbps | conexión mala o fuera de casa |
| Mínima | 720p | 1,5 Mbps | último recurso |

<img src="docs/capturas/calidad.png" width="560" alt="Pestaña Vídeo y audio con los niveles de calidad">

---

## ❓ Problemas frecuentes

- **«Xbox Live no puede contactar con la consola»** → enciéndela a mano una vez y revisa el *Modo de energía* (paso 1).
- **No aparece ninguna consola** → activa *Funciones remotas* en la Xbox y pulsa *Actualizar lista*.
- **Netflix / YouTube se ven en negro** → la Xbox bloquea las apps de vídeo en el juego remoto (protección anticopia). Velas directamente en el PC.
- **Tirones por WiFi** → baja la calidad a *Media* o *Baja*, y si sigue, sube *Búfer de reordenado* a 30.
- **Aviso «vídeo sin aceleración»** → xremoto detecta tu gráfica y te dice qué controlador instalar para que decodifique la gráfica en vez del procesador.
- **Jugar fuera de casa** (otra red, datos del móvil) → en la Xbox, *Ajustes › General › Configuración de red* debe mostrar **NAT: Abierta** (activa UPnP en el router). Pon la calidad en *Media* o *Baja*.
- **Algo falla y quieres reportarlo** → el registro de la última partida está en `~/.cache/xremoto/ultimo.log`.
- **El instalador avisa de que falta libva** → instala el paquete que indica (`libva2` en Ubuntu/Debian, `libva` en Fedora/Arch).

## 🗑️ Desinstalar

```sh
~/.local/opt/xremoto/desinstalar.sh
```

---

<details>
<summary><b>Para desarrolladores: compilar desde el código</b></summary>

```sh
./ffmpeg/build.sh            # una vez: FFmpeg mínimo y estático en ffmpeg/out (~1 min)
cargo build --release        # necesita SDL2 y libva (-devel), clang/libclang, git y curl
./empaquetar/build-portable.sh   # paquete portable (contenedor Ubuntu 22.04, podman o docker)
```

- WebRTC con [str0m](https://github.com/algesten/str0m), sin búferes extra; la entrada se envía en cuanto cambia.
- Vídeo H.264 con FFmpeg propio: NVDEC (NVIDIA), VAAPI (Intel/AMD) o software.
- Interfaz de ajustes con [egui](https://github.com/emilk/egui). Configuración en `~/.config/xremoto/`.
- Protocolo basado en el trabajo de [Greenlight](https://github.com/unknownskl/greenlight) / xbox-xcloud-player.

</details>

<sub>Proyecto no oficial, sin relación con Microsoft ni respaldado por ella. Xbox es una marca registrada de Microsoft Corporation.<br>Licencia [MIT](LICENSE).</sub>
