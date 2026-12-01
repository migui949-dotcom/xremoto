//! Actualización automática: mira la última release en GitHub y, si es más nueva,
//! descarga el paquete portable y sustituye el binario instalado.

use anyhow::{Context, Result, anyhow, bail};
use std::path::{Path, PathBuf};

const REPO: &str = "https://github.com/migui949-dotcom/xremoto";
const PAQUETE: &str = "xremoto-linux-x86_64.tar.gz";
pub const ACTUAL: &str = env!("CARGO_PKG_VERSION");

fn cliente() -> reqwest::blocking::Client {
    reqwest::blocking::Client::builder()
        .user_agent(concat!("xremoto/", env!("CARGO_PKG_VERSION")))
        .timeout(std::time::Duration::from_secs(120))
        .build()
        .expect("cliente http")
}

/// Versión de la última release («0.3.1»). Usa la redirección de /releases/latest
/// a /releases/tag/vX (sin la API de GitHub, que tiene límite de peticiones).
pub fn ultima() -> Result<String> {
    let r = cliente().get(format!("{REPO}/releases/latest")).send()?.error_for_status()?;
    let url = r.url().clone();
    let tag = url.path_segments().and_then(|mut s| s.next_back()).unwrap_or_default();
    let v = tag.trim_start_matches('v');
    if parse(v).is_none() {
        bail!("respuesta inesperada de GitHub: {url}");
    }
    Ok(v.to_string())
}

fn parse(v: &str) -> Option<(u32, u32, u32)> {
    let mut it = v.trim().split('.').map(|p| p.parse::<u32>().ok());
    Some((it.next()??, it.next()??, it.next().unwrap_or(Some(0))?))
}

pub fn es_mas_nueva(v: &str) -> bool {
    matches!((parse(v), parse(ACTUAL)), (Some(a), Some(b)) if a > b)
}

/// Binario que se sustituiría, o None si es una compilación de desarrollo (cargo).
pub fn destino() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?.canonicalize().ok()?;
    if exe.components().any(|c| c.as_os_str() == "target" || c.as_os_str() == "target-portable") {
        return None;
    }
    Some(exe)
}

/// Descarga la versión `v` y sustituye el binario en ejecución (Linux permite
/// reemplazarlo con rename aunque esté abierto). Devuelve la ruta instalada.
pub fn instalar(v: &str) -> Result<PathBuf> {
    let exe = destino().ok_or_else(|| anyhow!("es una compilación de desarrollo; actualiza con git pull + cargo build"))?;
    let tmp = std::env::temp_dir().join(format!("xremoto-actualizacion-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp)?;
    let r = descargar_y_poner(v, &exe, &tmp);
    let _ = std::fs::remove_dir_all(&tmp);
    r.map(|()| exe)
}

fn descargar_y_poner(v: &str, exe: &Path, tmp: &Path) -> Result<()> {
    let url = format!("{REPO}/releases/download/v{v}/{PAQUETE}");
    log::info!("descargando {url}");
    let bytes = cliente().get(&url).send()?.error_for_status()?.bytes()?;
    let tgz = tmp.join(PAQUETE);
    std::fs::write(&tgz, &bytes)?;

    let ok = std::process::Command::new("tar").arg("-xzf").arg(&tgz).arg("-C").arg(tmp).status().context("no se pudo ejecutar tar")?;
    if !ok.success() {
        bail!("el paquete descargado está dañado");
    }
    let nuevo = tmp.join("xremoto").join("xremoto");
    let out = std::process::Command::new(&nuevo).arg("--version").output().context("el binario nuevo no arranca")?;
    let ver = String::from_utf8_lossy(&out.stdout);
    if !out.status.success() || !ver.contains(v) {
        bail!("el binario descargado no es la versión {v} ({})", ver.trim());
    }

    // Copia junto al destino (mismo sistema de archivos) y rename atómico encima
    let dir = exe.parent().ok_or_else(|| anyhow!("ruta del programa rara"))?;
    let staging = dir.join(".xremoto.nuevo");
    std::fs::copy(&nuevo, &staging).with_context(|| format!("sin permiso para escribir en {}", dir.display()))?;
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&staging, std::fs::Permissions::from_mode(0o755))?;
    std::fs::rename(&staging, exe).inspect_err(|_| {
        let _ = std::fs::remove_file(&staging);
    })?;
    log::info!("actualizado a {v}: {}", exe.display());
    Ok(())
}
