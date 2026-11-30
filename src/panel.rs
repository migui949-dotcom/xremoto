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

#[derive(PartialEq, Clone, Copy)]
enum Tab {
    Controles,
    Raton,
    Video,
}

struct Panel {
    cfg: Config,
    tab: Tab,
    capturing: Option<String>,
    capture_mods: egui::Modifiers,
    dirty: bool,
    msg: Option<(String, bool)>,
}

impl Panel {
    fn new() -> Result<Self> {
        Ok(Panel { cfg: Config::load()?, tab: Tab::Controles, capturing: None, capture_mods: Default::default(), dirty: false, msg: None })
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

    fn controles(&mut self, ui: &mut egui::Ui) {
        ui.label("Pulsa + y después la tecla o el botón del ratón que quieras. Una tecla solo puede tener una función.");
        ui.label(RichText::new("El ratón siempre mueve el stick derecho; F9/F10 cambian la sensibilidad durante la partida.").weak());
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
        ui.heading("Ratón");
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
            ui.label("Frenado (ms)").on_hover_text("Lo que tarda la cámara en pararse al dejar de mover el ratón.");
            ch |= ui.add(egui::Slider::new(&mut i.mouse_decay_ms, 5.0..=200.0)).changed();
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

    fn save(&mut self) {
        let r = toml::to_string_pretty(&self.cfg)
            .map_err(|e| anyhow!(e))
            .and_then(|s| std::fs::write(Config::path(), s).map_err(|e| anyhow!(e)));
        match r {
            Ok(()) => {
                self.dirty = false;
                self.msg = Some(("Guardado. Se aplica la próxima vez que abras Xbox Mirror.".into(), true));
            }
            Err(e) => self.msg = Some((format!("No se pudo guardar: {e}"), false)),
        }
    }
}

impl eframe::App for Panel {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        egui::CentralPanel::default().show_inside(ui, |ui| {
            ui.horizontal(|ui| {
                ui.heading("Xbox Mirror");
                ui.add_space(20.0);
                ui.selectable_value(&mut self.tab, Tab::Controles, "Controles");
                ui.selectable_value(&mut self.tab, Tab::Raton, "Ratón y mando");
                ui.selectable_value(&mut self.tab, Tab::Video, "Vídeo y audio");
            });
            ui.separator();
            match self.tab {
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
                });
                ui.separator();
            });
        });
    }
}

pub fn run() -> Result<()> {
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Xbox Mirror — Ajustes")
            .with_app_id("xremoto-ajustes")
            .with_inner_size([760.0, 780.0])
            .with_min_inner_size([560.0, 480.0]),
        ..Default::default()
    };
    eframe::run_native("Xbox Mirror — Ajustes", opts, Box::new(|cc| {
        load_symbol_font(&cc.egui_ctx);
        cc.egui_ctx.set_zoom_factor(1.1);
        Ok(Box::new(Panel::new()?))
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
