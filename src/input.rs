//! Entrada: mandos físicos (SDL GameController) + teclado/ratón como mando virtual.

use crate::config;
use crate::protocol::{Gamepad, btn};
use sdl2::controller::{Axis, Button, GameController};
use sdl2::keyboard::Scancode;
use sdl2::mouse::MouseButton;
use std::collections::{HashMap, HashSet};
use std::time::Instant;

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

pub struct Pad {
    pub ctrl: GameController,
    pub index: u8,
}

pub struct Input {
    cfg: config::Input,
    binds: HashMap<Bind, Target>,
    pressed: HashSet<Bind>,
    wheel_until: HashMap<Bind, Instant>,
    mouse_acc: (f32, f32),
    mouse_stick: (f32, f32),
    last_tick: Instant,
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
            mouse_acc: (0.0, 0.0),
            mouse_stick: (0.0, 0.0),
            last_tick: Instant::now(),
            pads: HashMap::new(),
            grabbed: false,
        }
    }

    /// Multiplica la sensibilidad del ratón y devuelve el nuevo valor.
    pub fn scale_sensitivity(&mut self, k: f32) -> f32 {
        self.cfg.mouse_sensitivity = (self.cfg.mouse_sensitivity * k).clamp(0.1, 20.0);
        self.cfg.mouse_sensitivity
    }

    pub fn free_index(&self) -> u8 {
        (0u8..4).find(|i| !self.pads.values().any(|p| p.index == *i)).unwrap_or(3)
    }

    pub fn press(&mut self, b: Bind, down: bool) {
        if !self.cfg.keyboard_mouse {
            return;
        }
        if down {
            self.pressed.insert(b);
        } else {
            self.pressed.remove(&b);
        }
    }

    pub fn wheel(&mut self, y: i32) {
        let b = if y > 0 { Bind::WheelUp } else { Bind::WheelDown };
        if self.binds.contains_key(&b) {
            self.wheel_until.insert(b, Instant::now() + std::time::Duration::from_millis(60));
        }
    }

    pub fn mouse_motion(&mut self, dx: i32, dy: i32) {
        if self.cfg.keyboard_mouse && self.grabbed {
            self.mouse_acc.0 += dx as f32;
            self.mouse_acc.1 += dy as f32;
        }
    }

    pub fn release_all(&mut self) {
        self.pressed.clear();
        self.mouse_acc = (0.0, 0.0);
        self.mouse_stick = (0.0, 0.0);
    }

    /// ¿Hay que seguir haciendo ticks rápidos (el stick del ratón no está en reposo)?
    pub fn animating(&self) -> bool {
        self.mouse_stick != (0.0, 0.0) || self.mouse_acc != (0.0, 0.0) || !self.wheel_until.is_empty()
    }

    /// Convierte el movimiento acumulado del ratón en posición del stick derecho.
    pub fn tick(&mut self) {
        let now = Instant::now();
        let dt = now.duration_since(self.last_tick).as_secs_f32() * 1000.0;
        self.last_tick = now;
        if dt <= 0.0 {
            return;
        }
        self.wheel_until.retain(|_, t| *t > now);

        let (ax, ay) = self.mouse_acc;
        if ax != 0.0 || ay != 0.0 {
            self.mouse_acc = (0.0, 0.0);
            // velocidad en px/ms; 4 px/ms = stick al máximo con sensibilidad 1
            let (vx, vy) = (ax / dt.max(1.0), ay / dt.max(1.0));
            let speed = (vx * vx + vy * vy).sqrt();
            let mut mag = (speed * self.cfg.mouse_sensitivity / 4.0).min(1.0).powf(self.cfg.mouse_curve);
            let ad = self.cfg.mouse_anti_deadzone.clamp(0.0, 0.9);
            mag = ad + (1.0 - ad) * mag;
            self.mouse_stick = (vx / speed * mag, vy / speed * mag);
        } else if self.mouse_stick != (0.0, 0.0) {
            let k = (-dt / self.cfg.mouse_decay_ms.max(1.0)).exp();
            self.mouse_stick.0 *= k;
            self.mouse_stick.1 *= k;
            let m = (self.mouse_stick.0.powi(2) + self.mouse_stick.1.powi(2)).sqrt();
            if m < self.cfg.mouse_anti_deadzone * 0.8 || m < 0.02 {
                self.mouse_stick = (0.0, 0.0);
            }
        }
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
