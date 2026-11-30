//! Aviso cuando el vídeo se decodifica por software: detecta la gráfica y la distro
//! y sugiere el paquete del controlador VA-API / NVIDIA.

#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Gpu {
    Intel,
    Amd,
    Nvidia,
}

#[derive(Debug, PartialEq, Clone, Copy)]
enum Distro {
    Debian,
    Fedora,
    Arch,
    Suse,
    Otra,
}

pub fn gpus() -> Vec<Gpu> {
    let mut out = Vec::new();
    let Ok(dir) = std::fs::read_dir("/sys/class/drm") else { return out };
    for e in dir.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if !name.starts_with("card") || name.contains('-') {
            continue;
        }
        let v = std::fs::read_to_string(e.path().join("device/vendor")).unwrap_or_default();
        let g = match v.trim() {
            "0x8086" => Gpu::Intel,
            "0x1002" => Gpu::Amd,
            "0x10de" => Gpu::Nvidia,
            _ => continue,
        };
        if !out.contains(&g) {
            out.push(g);
        }
    }
    out
}

fn distro() -> Distro {
    let os = std::fs::read_to_string("/etc/os-release").unwrap_or_default();
    let field = |k: &str| {
        os.lines()
            .find_map(|l| l.strip_prefix(k))
            .map(|v| v.trim_matches('"').to_lowercase())
            .unwrap_or_default()
    };
    let ids = format!("{} {}", field("ID="), field("ID_LIKE="));
    let has = |w: &str| ids.split_whitespace().any(|x| x == w);
    if has("debian") || has("ubuntu") {
        Distro::Debian
    } else if has("fedora") || has("rhel") || has("nobara") {
        Distro::Fedora
    } else if has("arch") {
        Distro::Arch
    } else if has("suse") || has("opensuse") || ids.contains("opensuse") {
        Distro::Suse
    } else {
        Distro::Otra
    }
}

fn command(gpu: Gpu, d: Distro) -> Option<String> {
    let c = match (gpu, d) {
        // (los comandos de abajo se muestran precedidos de «Instala su controlador de vídeo:»)
        (Gpu::Intel, Distro::Debian) => "sudo apt install intel-media-va-driver\n    (Intel anterior a 2015: sudo apt install i965-va-driver)",
        (Gpu::Intel, Distro::Fedora) => "sudo dnf install intel-media-driver",
        (Gpu::Intel, Distro::Arch) => "sudo pacman -S intel-media-driver",
        (Gpu::Intel, Distro::Suse) => "sudo zypper install intel-media-driver",
        (Gpu::Amd, Distro::Debian) => "sudo apt install mesa-va-drivers",
        (Gpu::Amd, Distro::Fedora) => "sudo dnf install mesa-va-drivers-freeworld   (de RPM Fusion)",
        (Gpu::Amd, Distro::Arch) => "sudo pacman -S libva-mesa-driver",
        (Gpu::Amd, Distro::Suse) => "sudo zypper install libva-vdpau-driver Mesa-libva",
        (Gpu::Nvidia, _) => return Some("Instala el controlador propietario de NVIDIA de tu distribución\n(el controlador libre «nouveau» no sirve para esto).".into()),
        (_, Distro::Otra) => return None,
    };
    Some(format!("Instala su controlador de vídeo:\n\n    {c}"))
}

/// Texto del aviso, o None si no hay nada útil que sugerir.
pub fn message() -> String {
    let gpus = gpus();
    let d = distro();
    let mut s = String::from(
        "El vídeo se está decodificando con el procesador porque no se ha podido usar la gráfica.\n\
         Funciona, pero en ordenadores modestos puede ir a tirones y gasta más batería.\n\n",
    );
    if gpus.is_empty() {
        s.push_str("No se ha detectado la gráfica. Si va lento, baja la calidad a «Media» o «Baja» en Ajustes.");
        return s;
    }
    // Si hay NVIDIA + otra (portátiles híbridos), la integrada es la que importa para VA-API.
    let main = gpus.iter().copied().find(|g| *g != Gpu::Nvidia).unwrap_or(gpus[0]);
    let name = match main {
        Gpu::Intel => "Intel",
        Gpu::Amd => "AMD",
        Gpu::Nvidia => "NVIDIA",
    };
    match command(main, d) {
        Some(c) => s.push_str(&format!("Gráfica detectada: {name}. {c}\n\nDespués vuelve a abrir xremoto.")),
        None => s.push_str(&format!(
            "Gráfica detectada: {name}. Instala el controlador VA-API de tu distribución para {name} y vuelve a abrir xremoto."
        )),
    }
    s.push_str("\n\nSi va lento mientras tanto, baja la calidad a «Media» o «Baja» en Ajustes.");
    s
}

/// Muestra el aviso. Devuelve true si el usuario pidió no volver a verlo.
pub fn show() -> bool {
    use sdl2::messagebox::{ButtonData, MessageBoxButtonFlag, MessageBoxFlag, show_message_box};
    let buttons = [
        ButtonData { flags: MessageBoxButtonFlag::RETURNKEY_DEFAULT, button_id: 0, text: "Entendido" },
        ButtonData { flags: MessageBoxButtonFlag::NOTHING, button_id: 1, text: "No volver a avisar" },
    ];
    matches!(
        show_message_box(MessageBoxFlag::WARNING, &buttons, "xremoto — vídeo sin aceleración", &message(), None, None),
        Ok(sdl2::messagebox::ClickedButton::CustomButton(b)) if b.button_id == 1
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cada_combinacion_tiene_instrucciones() {
        for g in [Gpu::Intel, Gpu::Amd, Gpu::Nvidia] {
            for d in [Distro::Debian, Distro::Fedora, Distro::Arch, Distro::Suse] {
                let c = command(g, d).expect("debe haber instrucción");
                assert!(!c.is_empty());
            }
        }
        assert!(command(Gpu::Intel, Distro::Debian).unwrap().contains("intel-media-va-driver"));
        assert!(command(Gpu::Amd, Distro::Otra).is_none());
        assert!(command(Gpu::Nvidia, Distro::Otra).is_some());
    }
}
