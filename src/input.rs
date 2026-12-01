//! Entrada: mandos físicos (SDL GameController) + teclado/ratón como mando virtual.

use crate::config;
use crate::protocol::{Gamepad, KeyFrame, MouseFrame, btn};
use sdl2::controller::{Axis, Button, GameController};
use sdl2::keyboard::Scancode;
use sdl2::mouse::MouseButton;
use std::collections::{HashMap, HashSet, VecDeque};
use std::time::{Duration, Instant};

#[derive(Hash, PartialEq, Eq, Clone, Copy, Debug)]
pub enum Bind {
    Key(Scancode),
    Mouse(u8),
    WheelUp,
    WheelDown,
}

#[derive(Clone, Copy, Debug)]
enum Target {
    Button(u16),
    Lt,
    Rt,
    /// eje (0=LX,1=LY,2=RX,3=RY) y signo
    Axis(usize, f32),
}

fn parse_target(s: &str) -> Option<Target> {
    use Target::*;
    Some(match s.trim().to_ascii_lowercase().as_str() {
        "a" => Button(btn::A),
        "b" => Button(btn::B),
        "x" => Button(btn::X),
        "y" => Button(btn::Y),
        "lb" => Button(btn::LB),
        "rb" => Button(btn::RB),
        "ls" | "l3" => Button(btn::LS),
        "rs" | "r3" => Button(btn::RS),
        "view" | "back" => Button(btn::VIEW),
        "menu" | "start" => Button(btn::MENU),
        "nexus" | "guide" | "xbox" => Button(btn::NEXUS),
        "up" => Button(btn::UP),
        "down" => Button(btn::DOWN),
        "left" => Button(btn::LEFT),
        "right" => Button(btn::RIGHT),
        "lt" => Lt,
        "rt" => Rt,
        "leftx-" => Axis(0, -1.0),
        "leftx+" => Axis(0, 1.0),
        "lefty-" => Axis(1, -1.0),
        "lefty+" => Axis(1, 1.0),
        "rightx-" => Axis(2, -1.0),
        "rightx+" => Axis(2, 1.0),
        "righty-" => Axis(3, -1.0),
        "righty+" => Axis(3, 1.0),
        _ => return None,
    })
}

fn parse_bind(s: &str) -> Option<Bind> {
    let l = s.trim().to_ascii_lowercase();
    if let Some(n) = l.strip_prefix("mouse") {
        return n.parse().ok().map(Bind::Mouse);
    }
    match l.as_str() {
        "wheelup" => return Some(Bind::WheelUp),
        "wheeldown" => return Some(Bind::WheelDown),
        _ => {}
    }
    Scancode::from_name(s.trim()).map(Bind::Key)
}

pub fn mouse_index(b: MouseButton) -> u8 {
    match b {
        MouseButton::Left => 1,
        MouseButton::Right => 2,
        MouseButton::Middle => 3,
        MouseButton::X1 => 4,
        MouseButton::X2 => 5,
        _ => 0,
    }
}

/// Scancode SDL (posición física) -> tecla virtual de Windows, que es lo que espera la Xbox.
fn vk(sc: Scancode) -> Option<u8> {
    use Scancode::*;
    let n = sc as i32;
    Some(match sc {
        A | B | C | D | E | F | G | H | I | J | K | L | M | N | O | P | Q | R | S | T | U | V | W | X | Y | Z => {
            (0x41 + (n - A as i32)) as u8
        }
        Num1 | Num2 | Num3 | Num4 | Num5 | Num6 | Num7 | Num8 | Num9 => (0x31 + (n - Num1 as i32)) as u8,
        Num0 => 0x30,
        F1 | F2 | F3 | F4 | F5 | F6 | F7 | F8 | F9 | F10 | F11 | F12 => (0x70 + (n - F1 as i32)) as u8,
        Kp1 | Kp2 | Kp3 | Kp4 | Kp5 | Kp6 | Kp7 | Kp8 | Kp9 => (0x61 + (n - Kp1 as i32)) as u8,
        Kp0 => 0x60,
        Return | KpEnter => 0x0D,
        Escape => 0x1B,
        Backspace => 0x08,
        Tab => 0x09,
        Space => 0x20,
        Minus => 0xBD,
        Equals => 0xBB,
        LeftBracket => 0xDB,
        RightBracket => 0xDD,
        Backslash => 0xDC,
        Semicolon => 0xBA,
        Apostrophe => 0xDE,
        Grave => 0xC0,
        Comma => 0xBC,
        Period => 0xBE,
        Slash => 0xBF,
        NonUsBackslash => 0xE2,
        CapsLock => 0x14,
        PrintScreen => 0x2C,
        ScrollLock => 0x91,
        Pause => 0x13,
        Insert => 0x2D,
        Home => 0x24,
        PageUp => 0x21,
        Delete => 0x2E,
        End => 0x23,
        PageDown => 0x22,
        Right => 0x27,
        Left => 0x25,
        Down => 0x28,
        Up => 0x26,
        NumLockClear => 0x90,
        KpDivide => 0x6F,
        KpMultiply => 0x6A,
        KpMinus => 0x6D,
        KpPlus => 0x6B,
        KpPeriod => 0x6E,
        LCtrl => 0xA2,
        LShift => 0xA0,
        LAlt => 0xA4,
        LGui => 0x5B,
        RCtrl => 0xA3,
        RShift => 0xA1,
        RAlt => 0xA5,
        RGui => 0x5C,
        Application => 0x5D,
        _ => return None,
    })
}

pub struct Pad {
    pub ctrl: GameController,
    pub index: u8,
}

pub struct Input {
    cfg: config::Input,
    binds: HashMap<Bind, Target>,
    pressed: HashSet<Bind>,
    wheel_until: HashMap<Bind, Instant>,
    /// Movimientos recientes del ratón (instante, dx, dy) para medir su velocidad.
    mouse_hist: VecDeque<(Instant, f32, f32)>,
    /// Intervalo típico entre eventos del ratón (ms), según su tasa de sondeo.
    mouse_gap_ms: f32,
    mouse_stick: (f32, f32),
    // Modo nativo
    native_frames: Vec<MouseFrame>,
    native_keys: Vec<KeyFrame>,
    native_down: HashSet<u8>,
    native_buttons: u8,
    native_rem: (f32, f32),
    pub pads: HashMap<u32, Pad>,
    pub grabbed: bool,
}

impl Input {
    pub fn new(cfg: &config::Input) -> Self {
        let mut binds = HashMap::new();
        for (k, v) in &cfg.keys {
            match (parse_bind(k), parse_target(v)) {
                (Some(b), Some(t)) => {
                    binds.insert(b, t);
                }
                _ => log::warn!("asignación no válida en config: {k} = {v}"),
            }
        }
        Input {
            cfg: cfg.clone(),
            binds,
            pressed: HashSet::new(),
            wheel_until: HashMap::new(),
            mouse_hist: VecDeque::new(),
            mouse_gap_ms: 4.0,
            mouse_stick: (0.0, 0.0),
            native_frames: Vec::new(),
            native_keys: Vec::new(),
            native_down: HashSet::new(),
            native_buttons: 0,
            native_rem: (0.0, 0.0),
            pads: HashMap::new(),
            grabbed: false,
        }
    }

    /// Aplica una configuración nueva en plena partida (conserva mandos y captura).
    pub fn reload(&mut self, cfg: &config::Input) {
        self.release_all();
        let fresh = Input::new(cfg);
        self.cfg = fresh.cfg;
        self.binds = fresh.binds;
    }

    /// Multiplica la sensibilidad del ratón y devuelve el nuevo valor.
    pub fn scale_sensitivity(&mut self, k: f32) -> f32 {
        self.cfg.mouse_sensitivity = (self.cfg.mouse_sensitivity * k).clamp(0.1, 20.0);
        self.cfg.mouse_sensitivity
    }

    pub fn free_index(&self) -> u8 {
        (0u8..4).find(|i| !self.pads.values().any(|p| p.index == *i)).unwrap_or(3)
    }

    pub fn keyboard_mouse(&self) -> bool {
        self.cfg.keyboard_mouse
    }

    fn native(&self) -> bool {
        self.cfg.keyboard_mouse && self.cfg.native_mkb
    }

    pub fn press(&mut self, b: Bind, down: bool) {
        if !self.cfg.keyboard_mouse {
            return;
        }
        if self.native() {
            if !self.grabbed {
                return;
            }
            match b {
                Bind::Key(sc) => {
                    if let Some(vk) = vk(sc) {
                        let changed = if down { self.native_down.insert(vk) } else { self.native_down.remove(&vk) };
                        if changed {
                            self.native_keys.push(KeyFrame { vk, down });
                        }
                    }
                }
                Bind::Mouse(n @ 1..=5) => {
                    let bit = 1u8 << (n - 1);
                    let before = self.native_buttons;
                    if down { self.native_buttons |= bit } else { self.native_buttons &= !bit }
                    if before != self.native_buttons {
                        self.native_frames.push(MouseFrame { buttons: self.native_buttons, ..Default::default() });
                    }
                }
                _ => {}
            }
            return;
        }
        if down {
            self.pressed.insert(b);
        } else {
            self.pressed.remove(&b);
        }
    }

    pub fn wheel(&mut self, y: i32) {
        if self.native() {
            if self.grabbed {
                self.native_frames.push(MouseFrame { wheel_y: y * 120, buttons: self.native_buttons, ..Default::default() });
            }
            return;
        }
        let b = if y > 0 { Bind::WheelUp } else { Bind::WheelDown };
        if self.binds.contains_key(&b) {
            self.wheel_until.insert(b, Instant::now() + std::time::Duration::from_millis(60));
        }
    }

    pub fn mouse_motion(&mut self, dx: i32, dy: i32) {
        if !(self.cfg.keyboard_mouse && self.grabbed) {
            return;
        }
        if self.native() {
            // Acumula con decimales para que la escala no pierda movimientos pequeños
            let k = self.cfg.native_mouse_scale.max(0.01);
            let (fx, fy) = (dx as f32 * k + self.native_rem.0, dy as f32 * k + self.native_rem.1);
            let (ix, iy) = (fx.trunc(), fy.trunc());
            self.native_rem = (fx - ix, fy - iy);
            if ix != 0.0 || iy != 0.0 {
                match self.native_frames.last_mut() {
                    // agrupa movimientos seguidos en un solo frame
                    Some(f) if f.wheel_y == 0 && f.buttons == self.native_buttons => {
                        f.x += ix as i32;
                        f.y += iy as i32;
                    }
                    _ => self.native_frames.push(MouseFrame { x: ix as i32, y: iy as i32, buttons: self.native_buttons, ..Default::default() }),
                }
            }
            return;
        }
        let now = Instant::now();
        if let Some(&(t, ..)) = self.mouse_hist.back() {
            let gap = now.duration_since(t).as_secs_f32() * 1000.0;
            if gap < 20.0 {
                self.mouse_gap_ms = (self.mouse_gap_ms * 0.9 + gap * 0.1).clamp(0.5, 10.0);
            }
        }
        self.mouse_hist.push_back((now, dx as f32, dy as f32));
    }

    /// Movimiento y teclas nativos pendientes de enviar (vacía las colas).
    pub fn take_native(&mut self) -> (Vec<MouseFrame>, Vec<KeyFrame>) {
        (std::mem::take(&mut self.native_frames), std::mem::take(&mut self.native_keys))
    }

    pub fn release_all(&mut self) {
        self.pressed.clear();
        self.mouse_hist.clear();
        self.mouse_stick = (0.0, 0.0);
        for vk in self.native_down.drain() {
            self.native_keys.push(KeyFrame { vk, down: false });
        }
        if self.native_buttons != 0 {
            self.native_buttons = 0;
            self.native_frames.push(MouseFrame::default());
        }
    }

    /// ¿Hay que seguir haciendo ticks rápidos (el stick del ratón no está en reposo)?
    pub fn animating(&self) -> bool {
        self.mouse_stick != (0.0, 0.0) || !self.mouse_hist.is_empty() || !self.wheel_until.is_empty()
    }

    /// Convierte el movimiento reciente del ratón en posición del stick derecho.
    /// Velocidad = desplazamiento en la ventana / tiempo que abarca; al parar el ratón,
    /// el stick vuelve al centro en cuanto la ventana se vacía (sin «cola» de frenado).
    pub fn tick(&mut self) {
        let now = Instant::now();
        self.wheel_until.retain(|_, t| *t > now);

        let win = Duration::from_secs_f32(self.cfg.mouse_window_ms.clamp(2.0, 100.0) / 1000.0);
        while self.mouse_hist.front().is_some_and(|(t, ..)| now.duration_since(*t) > win) {
            self.mouse_hist.pop_front();
        }
        let Some(&(first, ..)) = self.mouse_hist.front() else {
            self.mouse_stick = (0.0, 0.0);
            return;
        };
        let (sx, sy) = self.mouse_hist.iter().fold((0.0, 0.0), |(a, b), (_, x, y)| (a + x, b + y));
        // tiempo que abarcan los eventos (+ un intervalo de sondeo: cada evento resume el anterior)
        let span = now.duration_since(first).as_secs_f32() * 1000.0 + self.mouse_gap_ms;
        let (vx, vy) = (sx / span, sy / span);
        let speed = (vx * vx + vy * vy).sqrt();
        if speed <= 0.0 {
            self.mouse_stick = (0.0, 0.0);
            return;
        }
        // velocidad en px/ms; 4 px/ms = stick al máximo con sensibilidad 1
        let mut mag = (speed * self.cfg.mouse_sensitivity / 4.0).min(1.0).powf(self.cfg.mouse_curve);
        let ad = self.cfg.mouse_anti_deadzone.clamp(0.0, 0.9);
        mag = ad + (1.0 - ad) * mag;
        self.mouse_stick = (vx / speed * mag, vy / speed * mag);
    }

    fn virtual_pad(&self) -> Gamepad {
        let mut g = Gamepad::default();
        let mut ax = [0f32; 4];
        let active = self.pressed.iter().chain(self.wheel_until.keys());
        for b in active {
            match self.binds.get(b) {
                Some(Target::Button(m)) => g.buttons |= m,
                Some(Target::Lt) => g.lt = 1.0,
                Some(Target::Rt) => g.rt = 1.0,
                Some(Target::Axis(i, s)) => ax[*i] += s,
                None => {}
            }
        }
        // Normaliza diagonales del stick por teclado
        for (x, y) in [(0, 1), (2, 3)] {
            let m = (ax[x] * ax[x] + ax[y] * ax[y]).sqrt();
            if m > 1.0 {
                ax[x] /= m;
                ax[y] /= m;
            }
        }
        g.lx = ax[0];
        g.ly = ax[1];
        g.rx = (ax[2] + self.mouse_stick.0).clamp(-1.0, 1.0);
        g.ry = (ax[3] + self.mouse_stick.1).clamp(-1.0, 1.0);
        g
    }

    fn dz(&self, v: i16) -> f32 {
        let f = (v as f32 / 32767.0).clamp(-1.0, 1.0);
        let d = self.cfg.deadzone;
        if f.abs() < d { 0.0 } else { f.signum() * (f.abs() - d) / (1.0 - d) }
    }

    fn physical(&self, p: &Pad) -> Gamepad {
        let c = &p.ctrl;
        let mut g = Gamepad { index: p.index, ..Default::default() };
        let map = [
            (Button::A, btn::A), (Button::B, btn::B), (Button::X, btn::X), (Button::Y, btn::Y),
            (Button::LeftShoulder, btn::LB), (Button::RightShoulder, btn::RB),
            (Button::LeftStick, btn::LS), (Button::RightStick, btn::RS),
            (Button::Back, btn::VIEW), (Button::Start, btn::MENU), (Button::Guide, btn::NEXUS),
            (Button::DPadUp, btn::UP), (Button::DPadDown, btn::DOWN),
            (Button::DPadLeft, btn::LEFT), (Button::DPadRight, btn::RIGHT),
            (Button::Misc1, btn::VIEW), // botón "compartir" del mando Series
        ];
        for (b, m) in map {
            if c.button(b) {
                g.buttons |= m;
            }
        }
        // zona muerta radial
        let (lx, ly) = (self.dz(c.axis(Axis::LeftX)), self.dz(c.axis(Axis::LeftY)));
        let (rx, ry) = (self.dz(c.axis(Axis::RightX)), self.dz(c.axis(Axis::RightY)));
        g.lx = lx;
        g.ly = ly;
        g.rx = rx;
        g.ry = ry;
        g.lt = (c.axis(Axis::TriggerLeft).max(0) as f32) / 32767.0;
        g.rt = (c.axis(Axis::TriggerRight).max(0) as f32) / 32767.0;
        g
    }

    /// Estado de todos los mandos a enviar (el teclado/ratón se fusiona con el mando 0).
    pub fn state(&self) -> Vec<Gamepad> {
        let mut out: Vec<Gamepad> = self.pads.values().map(|p| self.physical(p)).collect();
        out.sort_by_key(|g| g.index);
        if self.native() {
            // el teclado y el ratón van por su cuenta, no como mando virtual
            return out;
        }
        let v = self.virtual_pad();
        match out.iter_mut().find(|g| g.index == 0) {
            Some(g0) => {
                g0.buttons |= v.buttons;
                g0.lt = g0.lt.max(v.lt);
                g0.rt = g0.rt.max(v.rt);
                for (a, b) in [(&mut g0.lx, v.lx), (&mut g0.ly, v.ly), (&mut g0.rx, v.rx), (&mut g0.ry, v.ry)] {
                    if b.abs() > a.abs() {
                        *a = b;
                    }
                }
            }
            None => out.insert(0, v),
        }
        out
    }

    pub fn rumble(&mut self, r: &crate::protocol::Rumble) {
        if !self.cfg.vibration {
            return;
        }
        for p in self.pads.values_mut().filter(|p| p.index == r.index) {
            let ms = (r.duration_ms as u32).max(30);
            let _ = p.ctrl.set_rumble((r.left * 65535.0) as u16, (r.right * 65535.0) as u16, ms);
            let _ = p.ctrl.set_rumble_triggers((r.left_trigger * 65535.0) as u16, (r.right_trigger * 65535.0) as u16, ms);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn teclas_virtuales() {
        assert_eq!(vk(Scancode::A), Some(0x41));
        assert_eq!(vk(Scancode::Z), Some(0x5A));
        assert_eq!(vk(Scancode::Num1), Some(0x31));
        assert_eq!(vk(Scancode::Num9), Some(0x39));
        assert_eq!(vk(Scancode::Num0), Some(0x30));
        assert_eq!(vk(Scancode::F12), Some(0x7B));
        assert_eq!(vk(Scancode::Kp9), Some(0x69));
        assert_eq!(vk(Scancode::LShift), Some(0xA0));
    }
}
