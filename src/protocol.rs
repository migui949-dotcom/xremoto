//! Protocolo de los canales de datos de xCloud/xHome (control, message, input).

use serde_json::{Value, json};
use std::time::Instant;

// ---------- control ----------

pub fn control_auth() -> String {
    json!({"message": "authorizationRequest", "accessKey": "4BDB3609-C1F1-4195-9B37-FEFF45DA8B8E"}).to_string()
}

pub fn control_gamepad(index: u8, added: bool) -> String {
    json!({"message": "gamepadChanged", "gamepadIndex": index, "wasAdded": added}).to_string()
}

pub fn control_keyframe() -> String {
    json!({"message": "videoKeyframeRequested", "ifrRequested": true}).to_string()
}

// ---------- message ----------

pub fn message_handshake() -> String {
    json!({"type": "Handshake", "version": "messageV1", "id": uuid::Uuid::new_v4().to_string(), "cv": "0"}).to_string()
}

fn message(target: &str, content: Value) -> String {
    json!({
        "type": "Message",
        "content": content.to_string(),
        "id": uuid::Uuid::new_v4().to_string(),
        "target": target,
        "cv": ""
    })
    .to_string()
}

/// Mensajes de configuración que se envían tras el HandshakeAck.
pub fn message_config(width: u32, height: u32) -> Vec<String> {
    vec![
        message("/streaming/systemUi/configuration", json!({"version": [0, 2, 0], "systemUis": []})),
        message(
            "/streaming/properties/clientappinstallidchanged",
            json!({"clientAppInstallId": uuid::Uuid::new_v4().to_string()}),
        ),
        message("/streaming/characteristics/orientationchanged", json!({"orientation": 0})),
        message("/streaming/characteristics/touchinputenabledchanged", json!({"touchInputEnabled": false})),
        message("/streaming/characteristics/clientdevicecapabilities", json!({})),
        message(
            "/streaming/characteristics/dimensionschanged",
            json!({
                "horizontal": width, "vertical": height,
                "preferredWidth": width, "preferredHeight": height,
                "safeAreaLeft": 0, "safeAreaTop": 0,
                "safeAreaRight": width, "safeAreaBottom": height,
                "supportsCustomResolution": true
            }),
        ),
    ]
}

pub fn transaction_complete(id: &str, content: Value) -> String {
    json!({"type": "TransactionComplete", "content": content.to_string(), "id": id, "cv": ""}).to_string()
}

// ---------- input ----------

pub mod report {
    pub const METADATA: u16 = 1;
    pub const GAMEPAD: u16 = 2;
    pub const CLIENT_METADATA: u16 = 8;
    pub const SERVER_METADATA: u16 = 16;
    pub const MOUSE: u16 = 32;
    pub const KEYBOARD: u16 = 64;
    pub const VIBRATION: u16 = 128;
}

/// Botones (máscara del protocolo).
pub mod btn {
    pub const NEXUS: u16 = 2;
    pub const MENU: u16 = 4;
    pub const VIEW: u16 = 8;
    pub const A: u16 = 16;
    pub const B: u16 = 32;
    pub const X: u16 = 64;
    pub const Y: u16 = 128;
    pub const UP: u16 = 256;
    pub const DOWN: u16 = 512;
    pub const LEFT: u16 = 1024;
    pub const RIGHT: u16 = 2048;
    pub const LB: u16 = 4096;
    pub const RB: u16 = 8192;
    pub const LS: u16 = 16384;
    pub const RS: u16 = 32768;
}

/// Estado de un mando. Ejes en -1..1 (Y positivo = abajo, como SDL), gatillos 0..1.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Gamepad {
    pub index: u8,
    pub buttons: u16,
    pub lx: f32,
    pub ly: f32,
    pub rx: f32,
    pub ry: f32,
    pub lt: f32,
    pub rt: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct FrameMetadata {
    pub server_data_key: u32,
    pub first_packet_ms: u32,
    pub submitted_ms: u32,
    pub decoded_ms: u32,
    pub rendered_ms: u32,
}

/// Ratón nativo (solo juegos con soporte de ratón y teclado). Movimiento relativo.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MouseFrame {
    pub x: i32,
    pub y: i32,
    pub wheel_x: i32,
    pub wheel_y: i32,
    /// 1 izq., 2 dcho., 4 central, 8 atrás, 16 adelante
    pub buttons: u8,
}

/// Tecla nativa: código de tecla virtual de Windows (VK_*).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KeyFrame {
    pub vk: u8,
    pub down: bool,
}

pub struct InputEncoder {
    seq: u32,
    epoch: Instant,
}

fn axis(v: f32) -> i16 {
    (v.clamp(-1.0, 1.0) * 32767.0) as i16
}

fn trigger(v: f32) -> u16 {
    (v.clamp(0.0, 1.0) * 65535.0) as u16
}

impl InputEncoder {
    pub fn new(epoch: Instant) -> Self {
        InputEncoder { seq: 0, epoch }
    }

    pub fn now_ms(&self) -> f64 {
        self.epoch.elapsed().as_secs_f64() * 1000.0
    }

    fn header(&mut self, buf: &mut Vec<u8>, report: u16, seq: u32) {
        buf.extend_from_slice(&report.to_le_bytes());
        buf.extend_from_slice(&seq.to_le_bytes());
        buf.extend_from_slice(&self.now_ms().to_le_bytes());
    }

    /// Paquete inicial ClientMetadata (15 bytes).
    pub fn client_metadata(&mut self, max_touchpoints: u8) -> Vec<u8> {
        let mut b = Vec::with_capacity(15);
        self.header(&mut b, report::CLIENT_METADATA, 0);
        b.push(max_touchpoints);
        b
    }

    #[cfg(test)]
    pub fn packet(&mut self, meta: &[FrameMetadata], pads: &[Gamepad]) -> Vec<u8> {
        self.packet_mkb(meta, pads, &[], &[])
    }

    pub fn packet_mkb(&mut self, meta: &[FrameMetadata], pads: &[Gamepad], mouse: &[MouseFrame], keys: &[KeyFrame]) -> Vec<u8> {
        let mut rt = 0;
        if !mouse.is_empty() {
            rt |= report::MOUSE;
        }
        if !keys.is_empty() {
            rt |= report::KEYBOARD;
        }
        if !meta.is_empty() {
            rt |= report::METADATA;
        }
        if !pads.is_empty() {
            rt |= report::GAMEPAD;
        }
        self.seq = self.seq.wrapping_add(1);
        let mut b = Vec::with_capacity(14 + 1 + meta.len() * 28 + 1 + pads.len() * 23);
        let seq = self.seq;
        self.header(&mut b, rt, seq);
        if !meta.is_empty() {
            b.push(meta.len().min(255) as u8);
            let now = self.now_ms() as u32;
            for m in meta.iter().take(255) {
                for v in [m.server_data_key, m.first_packet_ms, m.submitted_ms, m.decoded_ms, m.rendered_ms, now, now] {
                    b.extend_from_slice(&v.to_le_bytes());
                }
            }
        }
        if !pads.is_empty() {
            b.push(pads.len() as u8);
            for p in pads {
                b.push(p.index);
                b.extend_from_slice(&p.buttons.to_le_bytes());
                b.extend_from_slice(&axis(p.lx).to_le_bytes());
                b.extend_from_slice(&axis(-p.ly).to_le_bytes()); // el protocolo usa Y+ = arriba
                b.extend_from_slice(&axis(p.rx).to_le_bytes());
                b.extend_from_slice(&axis(-p.ry).to_le_bytes());
                b.extend_from_slice(&trigger(p.lt).to_le_bytes());
                b.extend_from_slice(&trigger(p.rt).to_le_bytes());
                b.extend_from_slice(&1u32.to_le_bytes()); // PhysicalPhysicality
                b.extend_from_slice(&1u32.to_be_bytes()); // VirtualPhysicality (big endian en el cliente oficial)
            }
        }
        if !mouse.is_empty() {
            b.push(mouse.len().min(255) as u8);
            for m in mouse.iter().take(255) {
                for v in [m.x, m.y, m.wheel_x, m.wheel_y] {
                    b.extend_from_slice(&v.to_le_bytes());
                }
                b.push(m.buttons);
                b.push(0); // 0 = relativo
            }
        }
        if !keys.is_empty() {
            b.push(keys.len().min(255) as u8);
            for k in keys.iter().take(255) {
                b.extend_from_slice(&[2, k.down as u8, k.vk]); // 2 = VKey
            }
        }
        b
    }
}

/// Vibración recibida por el canal de input.
#[derive(Debug, Clone, Copy)]
pub struct Rumble {
    pub index: u8,
    pub left: f32,
    pub right: f32,
    pub left_trigger: f32,
    pub right_trigger: f32,
    pub duration_ms: u16,
}

pub enum InputReport {
    Rumble(Rumble),
    ServerVideo { width: u32, height: u32 },
    Other(u16),
}

pub fn parse_input(d: &[u8]) -> Option<InputReport> {
    if d.len() < 2 {
        return None;
    }
    let rt = d[0] as u16;
    if rt == report::VIBRATION as u16 && d.len() >= 13 {
        return Some(InputReport::Rumble(Rumble {
            index: d[3],
            left: d[4] as f32 / 100.0,
            right: d[5] as f32 / 100.0,
            left_trigger: d[6] as f32 / 100.0,
            right_trigger: d[7] as f32 / 100.0,
            duration_ms: u16::from_le_bytes([d[8], d[9]]),
        }));
    }
    if rt == report::SERVER_METADATA && d.len() >= 10 {
        let h = u32::from_le_bytes([d[2], d[3], d[4], d[5]]);
        let w = u32::from_le_bytes([d[6], d[7], d[8], d[9]]);
        return Some(InputReport::ServerVideo { width: w, height: h });
    }
    Some(InputReport::Other(rt))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sizes_match_reference() {
        let mut e = InputEncoder::new(Instant::now());
        assert_eq!(e.client_metadata(1).len(), 15);
        let p = e.packet(&[], &[Gamepad::default()]);
        assert_eq!(p.len(), 14 + 1 + 23);
        let m = FrameMetadata { server_data_key: 1, first_packet_ms: 0, submitted_ms: 0, decoded_ms: 0, rendered_ms: 0 };
        let p = e.packet(&[m, m], &[Gamepad::default()]);
        assert_eq!(p.len(), 14 + 1 + 56 + 1 + 23);
        assert_eq!(u16::from_le_bytes([p[0], p[1]]), report::METADATA | report::GAMEPAD);
        let p = e.packet_mkb(&[], &[], &[MouseFrame { x: -3, ..Default::default() }; 2], &[KeyFrame { vk: 0x41, down: true }]);
        assert_eq!(p.len(), 14 + 1 + 36 + 1 + 3);
        assert_eq!(u16::from_le_bytes([p[0], p[1]]), report::MOUSE | report::KEYBOARD);
        assert_eq!(&p[15..19], &(-3i32).to_le_bytes());
    }
}
