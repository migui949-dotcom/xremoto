//! Recuerda en qué salida de audio (altavoces, cascos, HDMI...) acabó la partida anterior
//! y lleva ahí la siguiente. Funciona con PulseAudio y PipeWire (vía `pactl`); si no hay
//! `pactl` simplemente no hace nada.
//!
//! - Al empezar: si la salida guardada existe, mueve nuestro stream a ella.
//! - Durante la partida: si el usuario mueve el stream (pavucontrol, barra...), se guarda.
//!   No se guarda si el stream cambió porque la salida anterior desapareció (cascos apagados):
//!   así la próxima vez que estén encendidos se vuelve a usarlos.
//! - Los filtros «smart» de WirePlumber (p.ej. un ecualizador) se resuelven a la salida real.

use serde_json::Value;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::Duration;

/// Nombre del nodo/aplicación que pone SDL a nuestro stream.
const NOMBRE: &str = "xremoto";

fn archivo() -> Option<PathBuf> {
    let d = directories::ProjectDirs::from("", "", "xremoto")?;
    Some(d.state_dir().unwrap_or(d.cache_dir()).join("salida_audio"))
}

fn guardada() -> Option<String> {
    let s = std::fs::read_to_string(archivo()?).ok()?;
    let s = s.trim();
    (!s.is_empty()).then(|| s.to_string())
}

fn guardar(nombre: &str) {
    let Some(p) = archivo() else { return };
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Err(e) = std::fs::write(&p, format!("{nombre}\n")) {
        log::warn!("no se pudo guardar la salida de audio: {e}");
    }
}

fn pactl_json(que: &str) -> Option<Vec<Value>> {
    let out = Command::new("pactl")
        .args(["-f", "json", "list", que])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    serde_json::from_slice::<Value>(&out.stdout).ok()?.as_array().cloned()
}

struct Salida {
    indice: u64,
    /// Nombre de la salida real (resuelto si es un filtro smart).
    real: String,
}

fn salidas() -> Option<Vec<Salida>> {
    Some(
        pactl_json("sinks")?
            .iter()
            .filter_map(|s| {
                let indice = s["index"].as_u64()?;
                let nombre = s["name"].as_str()?.to_string();
                let p = &s["properties"];
                // filter.smart.target = '{ node.name = "alsa_output..." }'
                let real = p["filter.smart.target"]
                    .as_str()
                    .and_then(|t| t.split('"').nth(1))
                    .map(str::to_string)
                    .unwrap_or(nombre);
                Some(Salida { indice, real })
            })
            .collect(),
    )
}

/// (índice del sink-input, índice del sink) de nuestro stream; el más reciente si hay varios.
fn nuestro_stream() -> Option<(u64, u64)> {
    pactl_json("sink-inputs")?
        .iter()
        .filter(|s| {
            let p = &s["properties"];
            p["node.name"] == NOMBRE || p["application.name"] == NOMBRE
        })
        .filter_map(|s| Some((s["index"].as_u64()?, s["sink"].as_u64()?)))
        .max_by_key(|(i, _)| *i)
}

fn salida_actual(sv: &[Salida]) -> Option<(u64, String)> {
    let (si, sink) = nuestro_stream()?;
    Some((si, sv.iter().find(|s| s.indice == sink)?.real.clone()))
}

/// Lanza el hilo vigilante. Llamar justo después de abrir el dispositivo de audio.
pub fn vigilar() {
    let _ = std::thread::Builder::new().name("salida-audio".into()).spawn(|| {
        // Esperar a que el stream aparezca (SDL lo crea al abrir el dispositivo).
        let mut inicio = None;
        for _ in 0..40 {
            if let Some(sv) = salidas() {
                if let Some(a) = salida_actual(&sv) {
                    inicio = Some((a, sv));
                    break;
                }
            } else {
                log::info!("sin pactl: no se recordará la salida de audio");
                return;
            }
            std::thread::sleep(Duration::from_millis(250));
        }
        let Some(((stream, actual), sv)) = inicio else {
            log::info!("no encontré el stream de audio para recordar la salida");
            return;
        };

        let mut referencia = actual.clone();
        if let Some(g) = guardada() {
            if g != actual && sv.iter().any(|s| s.real == g) {
                let ok = Command::new("pactl")
                    .args(["move-sink-input", &stream.to_string(), &g])
                    .stdin(Stdio::null())
                    .stderr(Stdio::null())
                    .status()
                    .map(|s| s.success())
                    .unwrap_or(false);
                if ok {
                    log::info!("salida de audio: {g} (la de la última partida)");
                    referencia = g;
                } else {
                    log::warn!("no se pudo mover el audio a {g}");
                }
            } else if g == actual {
                log::info!("salida de audio: {actual}");
            } else {
                log::info!("salida de audio: {actual} (la de la última partida, {g}, no está conectada)");
            }
        } else {
            log::info!("salida de audio: {actual}");
        }

        loop {
            std::thread::sleep(Duration::from_secs(2));
            let Some(sv) = salidas() else { continue };
            let Some((_, ahora)) = salida_actual(&sv) else { continue };
            if ahora == referencia {
                continue;
            }
            if sv.iter().any(|s| s.real == referencia) {
                log::info!("salida de audio cambiada a {ahora}; se usará en la próxima partida");
                guardar(&ahora);
            } else {
                log::info!("la salida {referencia} desapareció; audio en {ahora} (no se guarda)");
            }
            referencia = ahora;
        }
    });
}
