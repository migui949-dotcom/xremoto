//! Panel de ajustes (egui): asignación de teclas, ratón, mando, vídeo y audio.

use crate::config::{Config, Input};
use anyhow::{Result, anyhow};
use eframe::egui::{self, Color32, RichText};

/// (destino en config, etiqueta, grupo)
const TARGETS: &[(&str, &str, &str)] = &[
    ("A", "A", "Botones"),
    ("B", "B", "Botones"),
    ("X", "X", "Botones"),
    ("Y", "Y", "Botones"),
    ("LB", "LB (bumper izq.)", "Botones"),
    ("RB", "RB (bumper dcho.)", "Botones"),
    ("LT", "LT (gatillo izq.)", "Botones"),
    ("RT", "RT (gatillo dcho.)", "Botones"),
    ("LS", "Clic stick izq.", "Botones"),
    ("RS", "Clic stick dcho.", "Botones"),
    ("View", "Vista", "Botones"),
    ("Menu", "Menú ☰", "Botones"),
    ("Nexus", "Botón Xbox", "Botones"),
    ("Up", "Cruceta ↑", "Cruceta"),
    ("Down", "Cruceta ↓", "Cruceta"),
    ("Left", "Cruceta ←", "Cruceta"),
    ("Right", "Cruceta →", "Cruceta"),
    ("LeftY-", "Stick izq. ↑", "Stick izquierdo"),
    ("LeftY+", "Stick izq. ↓", "Stick izquierdo"),
    ("LeftX-", "Stick izq. ←", "Stick izquierdo"),
    ("LeftX+", "Stick izq. →", "Stick izquierdo"),
    ("RightY-", "Stick dcho. ↑", "Stick derecho (además del ratón)"),
    ("RightY+", "Stick dcho. ↓", "Stick derecho (además del ratón)"),
    ("RightX-", "Stick dcho. ←", "Stick derecho (además del ratón)"),
    ("RightX+", "Stick dcho. →", "Stick derecho (además del ratón)"),
];

fn target_label(t: &str) -> String {
    TARGETS
        .iter()
        .find(|(k, ..)| k.eq_ignore_ascii_case(t))
        .map(|(_, l, _)| l.to_string())
        .unwrap_or_else(|| t.to_string())
}

/// Nombre bonito de una tecla (nombre SDL) para mostrar.
fn key_label(k: &str) -> String {
    match k {
        "Mouse1" => "Clic izq.".into(),
        "Mouse2" => "Clic dcho.".into(),
        "Mouse3" => "Clic rueda".into(),
        "Mouse4" => "Ratón atrás".into(),
        "Mouse5" => "Ratón adelante".into(),
        "WheelUp" => "Rueda ↑".into(),
        "WheelDown" => "Rueda ↓".into(),
        "Space" => "Espacio".into(),
        "Return" => "Intro".into(),
        "Escape" => "Esc".into(),
        "Backspace" => "Retroceso".into(),
        "Left Shift" => "Mayús izq.".into(),
        "Right Shift" => "Mayús dcha.".into(),
        "Left Ctrl" => "Ctrl izq.".into(),
        "Right Ctrl" => "Ctrl dcho.".into(),
        "Left Alt" => "Alt".into(),
        "Up" => "Flecha ↑".into(),
        "Down" => "Flecha ↓".into(),
        "Left" => "Flecha ←".into(),
        "Right" => "Flecha →".into(),
        "Home" => "Inicio".into(),
        "End" => "Fin".into(),
        "Delete" => "Supr".into(),
        "Insert" => "Insert".into(),
        o => o.to_string(),
    }
}

/// Convierte una tecla de egui al nombre de scancode de SDL que usa el juego.
fn sdl_name(k: egui::Key) -> Option<String> {
    use egui::Key::*;
    Some(
        match k {
            Enter => "Return",
            Minus => "-",
            Equals | Plus => "=",
            Comma => ",",
            Period => ".",
            Slash => "/",
            Backslash => "\\",
            Semicolon => ";",
            Quote => "'",
            Backtick => "`",
            OpenBracket => "[",
            CloseBracket => "]",
            Copy | Cut | Paste => return None,
            other => return Some(other.name().to_string()),
        }
        .to_string(),
    )
}

/// Estado de la cuenta compartido con los hilos de login / consultas.
#[derive(Default)]
struct Acct {
    logged: bool,
    code: Option<(String, String)>,
    busy: Option<String>,
    error: Option<String>,
    consoles: Vec<(String, String)>, // (nombre, estado)
}

type Shared = std::sync::Arc<std::sync::Mutex<Acct>>;

fn spawn_consoles(acct: Shared, ctx: egui::Context) {
    acct.lock().unwrap().busy = Some("Buscando tus consolas…".into());
    std::thread::spawn(move || {
        let mut auth = crate::auth::Auth::new(crate::http());
        let r = crate::home_api(&mut auth).and_then(|api| api.consoles());
        let mut a = acct.lock().unwrap();
        a.busy = None;
        match r {
            Ok(list) => {
                a.consoles = list.into_iter().map(|c| (c.name, c.power_state)).collect();
                a.error = None;
            }
            Err(e) => a.error = Some(format!("No se pudieron leer las consolas: {e}")),
        }
        ctx.request_repaint();
    });
}

fn spawn_login(acct: Shared, ctx: egui::Context) {
    {
        let mut a = acct.lock().unwrap();
        a.busy = Some("Pidiendo código a Microsoft…".into());
        a.error = None;
    }
    std::thread::spawn(move || {
        let mut auth = crate::auth::Auth::new(crate::http());
        let r = auth.device_code_start().and_then(|dc| {
            {
                let mut a = acct.lock().unwrap();
                a.code = Some((dc.user_code.clone(), dc.uri.clone()));
                a.busy = Some("Esperando a que inicies sesión en el navegador…".into());
            }
            ctx.request_repaint();
            let _ = std::process::Command::new("xdg-open").arg(&dc.uri).spawn();
            auth.device_code_wait(&dc)
        });
        {
            let mut a = acct.lock().unwrap();
            a.code = None;
            a.busy = None;
            match r {
                Ok(()) => a.logged = true,
                Err(e) => a.error = Some(format!("No se pudo iniciar sesión: {e}")),
            }
        }
        ctx.request_repaint();
        if acct.lock().unwrap().logged {
            spawn_consoles(acct, ctx);
        }
    });
}

/// Estado de la búsqueda/instalación de actualizaciones.
#[derive(Default, Clone)]
enum Upd {
    #[default]
    Nada,
    Disponible(String),
    Instalando(String),
    Hecho(String, std::path::PathBuf),
    Error(String),
}

type SharedUpd = std::sync::Arc<std::sync::Mutex<Upd>>;

fn spawn_buscar(upd: SharedUpd, ctx: egui::Context) {
    std::thread::spawn(move || match crate::actualizar::ultima() {
        Ok(v) if crate::actualizar::es_mas_nueva(&v) => {
            log::info!("hay versión nueva: {v}");
            *upd.lock().unwrap() = Upd::Disponible(v);
            ctx.request_repaint();
        }
        Ok(_) => {}
        Err(e) => log::warn!("no se pudo comprobar si hay actualizaciones: {e}"),
    });
}

fn spawn_instalar(upd: SharedUpd, v: String, ctx: egui::Context) {
    *upd.lock().unwrap() = Upd::Instalando(v.clone());
    std::thread::spawn(move || {
        let r = crate::actualizar::instalar(&v);
        *upd.lock().unwrap() = match r {
            Ok(exe) => Upd::Hecho(v, exe),
            Err(e) => {
                log::error!("actualización: {e:#}");
                Upd::Error(format!("No se pudo actualizar: {e:#}"))
            }
        };
        ctx.request_repaint();
    });
}

#[derive(PartialEq, Clone, Copy)]
enum Tab {
    Cuenta,
    Controles,
    Raton,
    Video,
}

struct Panel {
    /// Abierto con F8 durante una partida: sin botón Jugar; la partida aplica lo guardado.
    partida: bool,
    acct: Shared,
    upd: SharedUpd,
    started: bool,
    cfg: Config,
    tab: Tab,
    capturing: Option<String>,
    capture_mods: egui::Modifiers,
    dirty: bool,
    msg: Option<(String, bool)>,
}

impl Panel {
    fn new(partida: bool) -> Result<Self> {
        let logged = crate::auth::Auth::new(crate::http()).has_login();
        let acct: Shared = Default::default();
        acct.lock().unwrap().logged = logged;
        let tab = match std::env::var("XREMOTO_PANEL_TAB").as_deref() {
            Ok("controles") => Tab::Controles,
            Ok("raton") => Tab::Raton,
            Ok("video") => Tab::Video,
            _ if partida => Tab::Raton,
            _ => Tab::Cuenta,
        };
        Ok(Panel { partida, acct, upd: Default::default(), started: false, cfg: Config::load()?, tab, capturing: None, capture_mods: Default::default(), dirty: false, msg: None })
    }

    fn keys_for(&self, target: &str) -> Vec<String> {
        self.cfg.input.keys.iter().filter(|(_, v)| v.eq_ignore_ascii_case(target)).map(|(k, _)| k.clone()).collect()
    }

    fn bind(&mut self, key: String, target: String) {
        if let Some(old) = self.cfg.input.keys.get(&key) {
            if !old.eq_ignore_ascii_case(&target) {
                self.msg = Some((
                    format!("«{}» estaba en {}; ahora es {}", key_label(&key), target_label(old), target_label(&target)),
                    false,
                ));
            } else {
                self.msg = None;
            }
        } else {
            self.msg = None;
        }
        self.cfg.input.keys.insert(key, target);
        self.capturing = None;
        self.dirty = true;
    }

    /// Lee la siguiente tecla/botón mientras se está capturando; consume esos eventos.
    fn capture(&mut self, ctx: &egui::Context, area: Option<egui::Rect>) {
        let Some(target) = self.capturing.clone() else { return };
        let mut got: Option<String> = None;
        ctx.input_mut(|i| {
            let mods = i.modifiers;
            // Modificadores: egui no los manda como teclas, los detectamos por cambio de estado
            if mods.shift && !self.capture_mods.shift {
                got = Some("Left Shift".into());
            } else if mods.ctrl && !self.capture_mods.ctrl {
                got = Some("Left Ctrl".into());
            } else if mods.alt && !self.capture_mods.alt {
                got = Some("Left Alt".into());
            }
            self.capture_mods = mods;
            let hovered = |p: egui::Pos2| area.is_some_and(|r| r.contains(p));
            let pointer = i.pointer.hover_pos();
            i.events.retain(|e| {
                if got.is_some() {
                    return true;
                }
                match e {
                    egui::Event::Key { key, physical_key, pressed: true, repeat: false, .. } => {
                        got = sdl_name(physical_key.unwrap_or(*key));
                        false
                    }
                    egui::Event::Key { .. } | egui::Event::Text(_) => false,
                    egui::Event::PointerButton { pos, button, pressed: true, .. } if hovered(*pos) => {
                        got = Some(match button {
                            egui::PointerButton::Primary => "Mouse1",
                            egui::PointerButton::Secondary => "Mouse2",
                            egui::PointerButton::Middle => "Mouse3",
                            egui::PointerButton::Extra1 => "Mouse4",
                            egui::PointerButton::Extra2 => "Mouse5",
                        }
                        .into());
                        false
                    }
                    egui::Event::MouseWheel { delta, .. } if pointer.is_some_and(hovered) && delta.y != 0.0 => {
                        got = Some(if delta.y > 0.0 { "WheelUp" } else { "WheelDown" }.into());
                        false
                    }
                    _ => true,
                }
            });
        });
        if let Some(k) = got {
            self.bind(k, target);
        }
    }

    fn cuenta(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let acct = self.acct.clone();
        let a = acct.lock().unwrap();
        ui.heading("Cuenta de Microsoft");
        ui.add_space(4.0);
        if a.logged {
            ui.label(RichText::new("✓ Sesión iniciada").color(Color32::from_rgb(80, 200, 80)).size(16.0));
        } else if let Some((code, uri)) = &a.code {
            ui.label("Abre esta página (se ha abierto sola en tu navegador) e introduce el código:");
            ui.add_space(6.0);
            ui.hyperlink(uri);
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new(code).monospace().size(30.0).strong());
                if ui.button("Copiar").clicked() {
                    ctx.copy_text(code.clone());
                }
            });
        } else {
            ui.label("Inicia sesión con la cuenta de Microsoft de tu Xbox.");
            ui.add_space(6.0);
            if a.busy.is_none() && ui.add(egui::Button::new(RichText::new("Iniciar sesión").strong()).min_size([160.0, 34.0].into())).clicked() {
                drop(a);
                spawn_login(acct.clone(), ctx.clone());
                return;
            }
        }
        if let Some(b) = &a.busy {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(b);
            });
        }
        if let Some(e) = &a.error {
            ui.colored_label(Color32::from_rgb(230, 120, 80), e);
        }
        if !a.logged {
            return;
        }

        ui.add_space(16.0);
        ui.heading("Consola");
        ui.label(RichText::new("En la Xbox: Ajustes › Dispositivos y conexiones › Funciones remotas › activar. Modo de energía: Suspensión.").weak());
        ui.add_space(6.0);
        let mut changed = false;
        changed |= ui.radio_value(&mut self.cfg.console, String::new(), "Automática (la primera encendida)").changed();
        for (name, state) in &a.consoles {
            let st = match state.as_str() {
                "On" => "encendida",
                "ConnectedStandby" => "en reposo",
                "Off" => "apagada",
                o => o,
            };
            changed |= ui.radio_value(&mut self.cfg.console, name.clone(), format!("{name}  ({st})")).changed();
        }
        if a.consoles.is_empty() && a.busy.is_none() {
            ui.label("No se encontró ninguna consola con el juego remoto activado.");
        }
        let logged = a.logged;
        drop(a);
        self.dirty |= changed;
        ui.horizontal(|ui| {
            if ui.button("Actualizar lista").clicked() {
                spawn_consoles(acct.clone(), ctx.clone());
            }
            if ui.button("Cerrar sesión").clicked() {
                let _ = crate::auth::Auth::new(crate::http()).logout();
                let mut a = acct.lock().unwrap();
                *a = Acct::default();
            }
        });

        ui.add_space(24.0);
        if logged {
            self.play_button(ui, 20.0, [200.0, 48.0]);
        }
    }

    fn play_button(&mut self, ui: &mut egui::Ui, size: f32, min: [f32; 2]) {
        let b = egui::Button::new(RichText::new("▶  Jugar").size(size).strong().color(Color32::WHITE))
            .fill(Color32::from_rgb(16, 124, 16))
            .min_size(min.into());
        if self.partida {
            return;
        }
        if ui.add(b).clicked() {
            if self.dirty {
                self.save();
            }
            if let Ok(exe) = std::env::current_exe() {
                let _ = std::process::Command::new(exe).args(["jugar", "--volver"]).spawn();
            }
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    fn controles(&mut self, ui: &mut egui::Ui) {
        ui.label("Pulsa + y después la tecla o el botón del ratón que quieras. Una tecla solo puede tener una función.");
        ui.label(RichText::new("El ratón siempre mueve el stick derecho; F9/F10 cambian la sensibilidad durante la partida y F8 abre estos ajustes.").weak());
        ui.add_space(6.0);
        let mut capture_rect = None;
        let mut group = "";
        egui::ScrollArea::vertical().auto_shrink([false, false]).max_height(ui.available_height() - 50.0).show(ui, |ui| {
            for (t, label, g) in TARGETS {
                if *g != group {
                    group = g;
                    ui.add_space(8.0);
                    ui.label(RichText::new(*g).strong().size(15.0));
                    ui.separator();
                }
                ui.horizontal(|ui| {
                    ui.add_sized([150.0, 24.0], egui::Label::new(*label));
                    for k in self.keys_for(t) {
                        let b = egui::Button::new(format!("{}  ✕", key_label(&k))).corner_radius(10.0);
                        if ui.add(b).on_hover_text("Quitar").clicked() {
                            self.cfg.input.keys.remove(&k);
                            self.dirty = true;
                        }
                    }
                    if self.capturing.as_deref() == Some(*t) {
                        let r = egui::Frame::new()
                            .fill(Color32::from_rgb(16, 124, 16))
                            .corner_radius(6.0)
                            .inner_margin(egui::Margin::symmetric(10, 4))
                            .show(ui, |ui| {
                                ui.label(RichText::new("Pulsa una tecla, o haz clic / rueda AQUÍ con el ratón…").color(Color32::WHITE));
                            });
                        capture_rect = Some(r.response.rect);
                        if ui.button("Cancelar").clicked() {
                            self.capturing = None;
                        }
                    } else if ui.button("  +  ").on_hover_text("Añadir tecla").clicked() {
                        self.capturing = Some(t.to_string());
                        self.capture_mods = ui.input(|i| i.modifiers);
                    }
                });
            }
        });
        self.capture(ui.ctx(), capture_rect);
        if self.capturing.is_some() {
            ui.ctx().request_repaint();
        }
    }

    fn raton(&mut self, ui: &mut egui::Ui) {
        let i: &mut Input = &mut self.cfg.input;
        let mut ch = false;
        ui.heading("Ratón y teclado nativos (experimental)");
        ch |= ui.checkbox(&mut i.native_mkb, "Enviar ratón y teclado reales en vez de simular un mando").changed();
        ui.label(RichText::new("Movimiento 1:1 como en PC, sin la aceleración del stick. Solo funciona en juegos que admiten ratón y teclado en Xbox (Fortnite, CoD, Halo Infinite, Gears, Sea of Thieves, Minecraft…); en los demás no harán nada. Las teclas van tal cual al juego (las asignaciones de «Controles» no se usan) y la sensibilidad se ajusta dentro del juego.").weak());
        if i.native_mkb {
            ui.horizontal(|ui| {
                ui.label("Escala del movimiento");
                ch |= ui.add(egui::Slider::new(&mut i.native_mouse_scale, 0.25..=4.0).logarithmic(true)).changed();
            });
        }
        ui.add_space(14.0);
        ui.heading(if i.native_mkb { "Ratón como stick (desactivado por el modo nativo)" } else { "Ratón como stick" });
        egui::Grid::new("raton").num_columns(2).spacing([16.0, 10.0]).show(ui, |ui| {
            ui.label("Sensibilidad");
            ch |= ui.add(egui::Slider::new(&mut i.mouse_sensitivity, 0.1..=20.0).logarithmic(true)).changed();
            ui.end_row();
            ui.label("Curva").on_hover_text("1 = lineal. Menos de 1 = más respuesta en movimientos pequeños.");
            ch |= ui.add(egui::Slider::new(&mut i.mouse_curve, 0.3..=1.5)).changed();
            ui.end_row();
            ui.label("Anti-zona muerta").on_hover_text("Mínimo de stick al mover el ratón, para vencer la zona muerta del juego.");
            ch |= ui.add(egui::Slider::new(&mut i.mouse_anti_deadzone, 0.0..=0.5)).changed();
            ui.end_row();
            ui.label("Suavizado (ms)").on_hover_text("Ventana para medir la velocidad del ratón. Menos = respuesta más directa y la cámara se para antes; más = movimiento más suave. Con ratones de 125 Hz no bajes de ~12.");
            ch |= ui.add(egui::Slider::new(&mut i.mouse_window_ms, 4.0..=50.0)).changed();
            ui.end_row();
            ui.label("Teclado y ratón activos");
            ch |= ui.checkbox(&mut i.keyboard_mouse, "").changed();
            ui.end_row();
            ui.label("Capturar el ratón al empezar");
            ch |= ui.checkbox(&mut i.grab_mouse, "").changed();
            ui.end_row();
        });
        ui.add_space(14.0);
        ui.heading("Mando");
        egui::Grid::new("mando").num_columns(2).spacing([16.0, 10.0]).show(ui, |ui| {
            ui.label("Zona muerta de los sticks");
            ch |= ui.add(egui::Slider::new(&mut i.deadzone, 0.0..=0.4)).changed();
            ui.end_row();
            ui.label("Vibración");
            ch |= ui.checkbox(&mut i.vibration, "").changed();
            ui.end_row();
        });
        self.dirty |= ch;
    }

    fn video(&mut self, ui: &mut egui::Ui) {
        let c = &mut self.cfg;
        let mut ch = false;
        ui.heading("Calidad según tu conexión");
        ui.label(RichText::new("Si la conexión va mal (WiFi, fuera de casa), baja la calidad: menos datos = menos cortes. Siempre a 60 fps.").weak());
        ui.add_space(4.0);
        const PRESETS: &[(&str, &str, u32, &str)] = &[
            ("Máxima", "1080p", 0, "1080p sin límite (~15-20 Mbps). Cable o WiFi muy bueno."),
            ("Alta", "1080p", 10000, "1080p, hasta 10 Mbps."),
            ("Media", "720p", 6000, "720p, hasta 6 Mbps. WiFi normal."),
            ("Baja", "720p", 3000, "720p, hasta 3 Mbps. Conexión mala o fuera de casa."),
            ("Mínima", "720p", 1500, "720p, hasta 1,5 Mbps. Solo si todo lo demás va a tirones."),
        ];
        ui.horizontal_wrapped(|ui| {
            for (name, res, kbps, tip) in PRESETS {
                let on = c.video.resolution == *res && c.video.max_bitrate_kbps == *kbps;
                if ui.selectable_label(on, *name).on_hover_text(*tip).clicked() {
                    c.video.resolution = res.to_string();
                    c.video.max_bitrate_kbps = *kbps;
                    ch = true;
                }
            }
        });
        ui.add_space(6.0);
        egui::Grid::new("calidad").num_columns(2).spacing([16.0, 10.0]).show(ui, |ui| {
            ui.label("Resolución");
            egui::ComboBox::from_id_salt("res").selected_text(&c.video.resolution).show_ui(ui, |ui| {
                for r in ["1080p", "720p"] {
                    ch |= ui.selectable_value(&mut c.video.resolution, r.to_string(), r).changed();
                }
            });
            ui.end_row();
            ui.label("Bitrate máximo (kbps)").on_hover_text("0 = sin límite (lo decide la consola)");
            ch |= ui.add(egui::Slider::new(&mut c.video.max_bitrate_kbps, 0..=30000).step_by(500.0)
                .custom_formatter(|v, _| if v == 0.0 { "sin límite".into() } else { format!("{:.1} Mbps", v / 1000.0) })).changed();
            ui.end_row();
        });
        ui.add_space(14.0);
        ui.heading("Vídeo");
        egui::Grid::new("video").num_columns(2).spacing([16.0, 10.0]).show(ui, |ui| {
            ui.label("Pantalla completa al abrir");
            ch |= ui.checkbox(&mut c.video.fullscreen, "").changed();
            ui.end_row();
            ui.label("Sincronía vertical").on_hover_text("Quita el «tearing» pero añade hasta 16 ms de retardo.");
            ch |= ui.checkbox(&mut c.video.vsync, "").changed();
            ui.end_row();
            ui.label("Decodificador");
            egui::ComboBox::from_id_salt("dec").selected_text(&c.video.decoder).show_ui(ui, |ui| {
                for d in ["auto", "cuda", "vaapi", "software"] {
                    ch |= ui.selectable_value(&mut c.video.decoder, d.to_string(), d).changed();
                }
            });
            ui.end_row();
            ui.label("Búfer de reordenado (paquetes)").on_hover_text("Súbelo (p. ej. 30) si vas por WiFi y ves cortes.");
            ch |= ui.add(egui::Slider::new(&mut c.video.reorder_packets, 1..=60)).changed();
            ui.end_row();
            ui.label("Escalado");
            egui::ComboBox::from_id_salt("esc").selected_text(&c.video.scale_quality).show_ui(ui, |ui| {
                for d in ["linear", "nearest"] {
                    ch |= ui.selectable_value(&mut c.video.scale_quality, d.to_string(), d).changed();
                }
            });
            ui.end_row();
        });
        ui.add_space(14.0);
        ui.heading("Audio");
        egui::Grid::new("audio").num_columns(2).spacing([16.0, 10.0]).show(ui, |ui| {
            ui.label("Audio activado");
            ch |= ui.checkbox(&mut c.audio.enabled, "").changed();
            ui.end_row();
            ui.label("Volumen");
            ch |= ui.add(egui::Slider::new(&mut c.audio.volume, 0.0..=1.5)).changed();
            ui.end_row();
            ui.label("Latencia objetivo (ms)");
            ch |= ui.add(egui::Slider::new(&mut c.audio.latency_ms, 10..=150)).changed();
            ui.end_row();
        });
        self.dirty |= ch;
    }

    fn aviso_actualizacion(&mut self, ui: &mut egui::Ui) {
        let estado = self.upd.lock().unwrap().clone();
        if matches!(estado, Upd::Nada) {
            return;
        }
        let verde = Color32::from_rgb(80, 200, 80);
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| match &estado {
                Upd::Nada => {}
                Upd::Disponible(v) => {
                    ui.label(RichText::new(format!("Hay una versión nueva: v{v}")).strong());
                    if crate::actualizar::destino().is_some() {
                        if ui.button(RichText::new("Actualizar").strong()).clicked() {
                            spawn_instalar(self.upd.clone(), v.clone(), ui.ctx().clone());
                        }
                    } else {
                        ui.label(RichText::new("(compilación de desarrollo: git pull + cargo build)").weak());
                    }
                    if ui.button("Ahora no").clicked() {
                        *self.upd.lock().unwrap() = Upd::Nada;
                    }
                }
                Upd::Instalando(v) => {
                    ui.spinner();
                    ui.label(format!("Descargando e instalando v{v}…"));
                }
                Upd::Hecho(v, exe) => {
                    ui.label(RichText::new(format!("✓ Actualizado a v{v}")).color(verde).strong());
                    if ui.button(RichText::new("Reiniciar xremoto").strong()).clicked() {
                        if std::process::Command::new(exe).spawn().is_ok() {
                            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                    }
                }
                Upd::Error(e) => {
                    ui.colored_label(Color32::from_rgb(230, 120, 80), e);
                    if ui.button("Cerrar").clicked() {
                        *self.upd.lock().unwrap() = Upd::Nada;
                    }
                }
            });
        });
        ui.add_space(6.0);
    }

    fn save(&mut self) {
        let r = toml::to_string_pretty(&self.cfg)
            .map_err(|e| anyhow!(e))
            .and_then(|s| std::fs::write(Config::path(), s).map_err(|e| anyhow!(e)));
        match r {
            Ok(()) => {
                self.dirty = false;
                let m = if self.partida { "Guardado y aplicado a la partida." } else { "Guardado. Se aplica la próxima vez que pulses Jugar." };
                self.msg = Some((m.into(), true));
            }
            Err(e) => self.msg = Some((format!("No se pudo guardar: {e}"), false)),
        }
    }
}

impl eframe::App for Panel {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        egui::CentralPanel::default().show_inside(ui, |ui| {
            if !self.started {
                self.started = true;
                if self.acct.lock().unwrap().logged {
                    spawn_consoles(self.acct.clone(), ui.ctx().clone());
                }
                if self.cfg.buscar_actualizaciones && !self.partida {
                    spawn_buscar(self.upd.clone(), ui.ctx().clone());
                }
            }
            ui.horizontal(|ui| {
                ui.heading(RichText::new("xremoto").strong());
                ui.add_space(20.0);
                ui.selectable_value(&mut self.tab, Tab::Cuenta, "Inicio");
                ui.selectable_value(&mut self.tab, Tab::Controles, "Controles");
                ui.selectable_value(&mut self.tab, Tab::Raton, "Ratón y mando");
                ui.selectable_value(&mut self.tab, Tab::Video, "Vídeo y audio");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(RichText::new(format!("v{}", crate::actualizar::ACTUAL)).weak());
                });
            });
            ui.separator();
            if self.partida {
                ui.label(
                    RichText::new("En partida: al guardar, los controles y el ratón se aplican al momento. Vídeo y audio, en la próxima partida.")
                        .color(Color32::from_rgb(120, 180, 255)),
                );
                ui.add_space(4.0);
            }
            self.aviso_actualizacion(ui);
            match self.tab {
                Tab::Cuenta => self.cuenta(ui),
                Tab::Controles => self.controles(ui),
                Tab::Raton => self.raton(ui),
                Tab::Video => self.video(ui),
            }
            ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    let save = ui.add_enabled(self.dirty, egui::Button::new(RichText::new("Guardar").strong()).min_size([110.0, 30.0].into()));
                    if save.clicked() || (self.dirty && self.capturing.is_none() && ui.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::S))) {
                        self.save();
                    }
                    if ui.button("Restaurar teclas por defecto").clicked() {
                        self.cfg.input.keys = Input::default().keys;
                        self.dirty = true;
                        self.msg = None;
                    }
                    if let Some((m, ok)) = &self.msg {
                        ui.colored_label(if *ok { Color32::from_rgb(80, 200, 80) } else { Color32::from_rgb(230, 170, 60) }, m);
                    } else if self.dirty {
                        ui.label(RichText::new("Hay cambios sin guardar").weak());
                    }
                    if self.acct.lock().unwrap().logged && self.tab != Tab::Cuenta {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            self.play_button(ui, 15.0, [110.0, 30.0]);
                        });
                    }
                });
                ui.separator();
            });
        });
    }
}

pub fn run(partida: bool) -> Result<()> {
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(if partida { "xremoto — ajustes" } else { "xremoto" })
            .with_app_id("xremoto")
            .with_inner_size([760.0, 780.0])
            .with_min_inner_size([560.0, 480.0]),
        ..Default::default()
    };
    eframe::run_native("xremoto", opts, Box::new(|cc| {
        load_symbol_font(&cc.egui_ctx);
        cc.egui_ctx.set_zoom_factor(1.1);
        Ok(Box::new(Panel::new(partida)?))
    }))
        .map_err(|e| anyhow!("{e}"))
}

/// Las fuentes de egui no traen flechas ni ✕; usamos una del sistema como respaldo.
fn load_symbol_font(ctx: &egui::Context) {
    const PATHS: &[&str] = &[
        "/usr/share/fonts/dejavu-sans-fonts/DejaVuSans.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "/usr/share/fonts/TTF/DejaVuSans.ttf",
        "/usr/share/fonts/google-noto/NotoSansSymbols2-Regular.ttf",
        "/usr/share/fonts/noto/NotoSansSymbols2-Regular.ttf",
        "/usr/share/fonts/truetype/noto/NotoSansSymbols2-Regular.ttf",
    ];
    let mut fonts = egui::FontDefinitions::default();
    let mut n = 0;
    for p in PATHS {
        if let Ok(data) = std::fs::read(p) {
            let name = format!("sistema{n}");
            fonts.font_data.insert(name.clone(), std::sync::Arc::new(egui::FontData::from_owned(data)));
            for fam in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
                fonts.families.entry(fam).or_default().push(name.clone());
            }
            n += 1;
        }
    }
    if n > 0 {
        ctx.set_fonts(fonts);
    }
}
