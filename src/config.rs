//! Configuración en ~/.config/xremoto/config.toml (se crea con valores por defecto).

use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

pub fn config_dir() -> PathBuf {
    directories::ProjectDirs::from("", "", "xremoto")
        .map(|d| d.config_dir().to_path_buf())
        .unwrap_or_else(|| PathBuf::from(".xremoto"))
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Config {
    /// Consola por defecto (nombre o serverId). Vacío = la primera encendida.
    pub console: String,
    pub locale: String,
    pub video: Video,
    pub audio: Audio,
    pub input: Input,
    /// Al abrir xremoto, mirar en GitHub si hay versión nueva.
    pub buscar_actualizaciones: bool,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Video {
    pub fullscreen: bool,
    /// Sincronía vertical: evita tearing pero añade hasta 1 frame de retardo.
    pub vsync: bool,
    /// "auto" (prueba aceleración por hardware y cae a software), "software", "vaapi", "cuda"
    pub decoder: String,
    /// Hilos de decodificación por software (0 = auto). Se usa threading por slices, sin retardo.
    pub threads: usize,
    /// Pide un keyframe cada N segundos (0 = solo cuando se pierden paquetes).
    pub keyframe_interval: u64,
    /// Tamaño del búfer de reordenado de paquetes de vídeo (menos = menos retardo, más artefactos con pérdidas).
    pub reorder_packets: usize,
    /// Kbps máximos anunciados en el SDP (0 = lo que decida la consola).
    pub max_bitrate_kbps: u32,
    /// "1080p" o "720p" (720p gasta bastante menos conexión).
    pub resolution: String,
    /// Escalado: "linear" (suave) o "nearest" (más nítido / más barato).
    pub scale_quality: String,
    /// Avisar si el vídeo acaba decodificándose por software.
    pub avisar_software: bool,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Audio {
    pub enabled: bool,
    /// Latencia objetivo de audio en ms; si la cola supera el doble se descarta audio viejo.
    pub latency_ms: u32,
    pub volume: f32,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Input {
    /// Teclado y ratón como mando virtual.
    pub keyboard_mouse: bool,
    pub vibration: bool,
    /// Zona muerta de los sticks del mando físico (0..1).
    pub deadzone: f32,
    /// Sensibilidad del ratón -> stick derecho.
    pub mouse_sensitivity: f32,
    /// Exponente de la curva del ratón (1 = lineal, <1 = más respuesta en movimientos pequeños).
    pub mouse_curve: f32,
    /// Fracción mínima del stick cuando hay movimiento (vence la zona muerta del juego).
    pub mouse_anti_deadzone: f32,
    /// Ventana (ms) para medir la velocidad del ratón; al dejar de moverlo, el stick
    /// vuelve al centro en este tiempo (sin «cola»).
    pub mouse_window_ms: f32,
    /// Ratón y teclado nativos (sin stick): solo en juegos que los admiten en Xbox.
    pub native_mkb: bool,
    /// Multiplicador del movimiento en modo nativo.
    pub native_mouse_scale: f32,
    /// Captura el ratón al arrancar (si no, haz clic en la ventana).
    pub grab_mouse: bool,
    /// Tecla -> botón/eje. Nombres de tecla de SDL (p.ej. "W", "Space", "Left Shift", "Mouse1").
    /// Destinos: A B X Y LB RB LT RT LS RS View Menu Nexus Up Down Left Right
    ///           LeftX- LeftX+ LeftY- LeftY+ RightX- RightX+ RightY- RightY+
    pub keys: BTreeMap<String, String>,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            console: String::new(),
            locale: "es-ES".into(),
            video: Video::default(),
            audio: Audio::default(),
            input: Input::default(),
            buscar_actualizaciones: true,
        }
    }
}

impl Default for Video {
    fn default() -> Self {
        Video {
            fullscreen: false,
            vsync: false,
            decoder: "auto".into(),
            threads: 0,
            keyframe_interval: 0,
            reorder_packets: 15,
            max_bitrate_kbps: 0,
            resolution: "1080p".into(),
            scale_quality: "linear".into(),
            avisar_software: true,
        }
    }
}

impl Default for Audio {
    fn default() -> Self {
        Audio { enabled: true, latency_ms: 40, volume: 1.0 }
    }
}

impl Default for Input {
    fn default() -> Self {
        let keys: &[(&str, &str)] = &[
            ("W", "LeftY-"), ("S", "LeftY+"), ("A", "LeftX-"), ("D", "LeftX+"),
            ("Up", "Up"), ("Down", "Down"), ("Left", "Left"), ("Right", "Right"),
            ("Space", "A"), ("Return", "A"), ("Left Ctrl", "B"), ("Backspace", "B"),
            ("R", "X"), ("E", "Y"), ("F", "Y"),
            ("Q", "LB"), ("Tab", "RB"),
            ("Mouse1", "RT"), ("Mouse2", "LT"), ("Mouse3", "RS"),
            ("Left Shift", "LS"), ("C", "RS"),
            ("Escape", "Menu"), ("M", "Menu"), ("V", "View"), ("Home", "Nexus"),
            ("1", "Left"), ("2", "Up"), ("3", "Right"), ("4", "Down"),
        ];
        Input {
            keyboard_mouse: true,
            vibration: true,
            deadzone: 0.10,
            mouse_sensitivity: 2.5,
            mouse_curve: 0.65,
            mouse_anti_deadzone: 0.2,
            mouse_window_ms: 12.0,
            native_mkb: false,
            native_mouse_scale: 1.0,
            grab_mouse: true,
            keys: keys.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(),
        }
    }
}

impl Video {
    pub fn dims(&self) -> (u32, u32) {
        if self.resolution.trim() == "720p" { (1280, 720) } else { (1920, 1080) }
    }
}

impl Config {
    pub fn path() -> PathBuf {
        config_dir().join("config.toml")
    }

    /// Desactiva el aviso de decodificación por software (conserva el resto del archivo).
    pub fn save_no_software_warning() -> Result<()> {
        let p = Self::path();
        let mut doc: toml::Table = toml::from_str(&std::fs::read_to_string(&p)?)?;
        if let Some(toml::Value::Table(v)) = doc.get_mut("video") {
            v.insert("avisar_software".into(), toml::Value::Boolean(false));
        }
        std::fs::write(&p, toml::to_string_pretty(&doc)?)?;
        Ok(())
    }

    /// Guarda solo la sensibilidad del ratón (conserva el resto del archivo tal cual).
    pub fn save_mouse_sensitivity(v: f32) -> Result<()> {
        let p = Self::path();
        let text = std::fs::read_to_string(&p)?;
        let mut doc: toml::Table = toml::from_str(&text)?;
        if let Some(toml::Value::Table(input)) = doc.get_mut("input") {
            input.insert("mouse_sensitivity".into(), toml::Value::Float(((v * 100.0).round() / 100.0) as f64));
        }
        std::fs::write(&p, toml::to_string_pretty(&doc)?)?;
        Ok(())
    }

    pub fn load() -> Result<Config> {
        let p = Self::path();
        match std::fs::read_to_string(&p) {
            Ok(s) => Ok(toml::from_str(&s)?),
            Err(_) => {
                let c = Config::default();
                std::fs::create_dir_all(config_dir())?;
                std::fs::write(&p, toml::to_string_pretty(&c)?)?;
                Ok(c)
            }
        }
    }
}
