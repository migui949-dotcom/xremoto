//! Descubre la dirección pública (IP:puerto tras el NAT) del socket con una petición STUN
//! (RFC 5389). Así la consola puede alcanzarnos aunque estemos en otra red.

use std::net::{SocketAddr, SocketAddrV4, ToSocketAddrs, UdpSocket};
use std::time::{Duration, Instant};

const MAGIC: u32 = 0x2112_A442;
const SERVERS: &[&str] = &["stun.l.google.com:19302", "stun.cloudflare.com:3478", "stun1.l.google.com:19302"];

fn request(txid: &[u8; 12]) -> [u8; 20] {
    let mut b = [0u8; 20];
    b[0..2].copy_from_slice(&0x0001u16.to_be_bytes()); // Binding Request
    b[4..8].copy_from_slice(&MAGIC.to_be_bytes());
    b[8..20].copy_from_slice(txid);
    b
}

/// Extrae XOR-MAPPED-ADDRESS (o MAPPED-ADDRESS) de una respuesta Binding Success.
pub fn parse_response(d: &[u8], txid: &[u8; 12]) -> Option<SocketAddr> {
    if d.len() < 20 || u16::from_be_bytes([d[0], d[1]]) != 0x0101 || d[4..8] != MAGIC.to_be_bytes() || &d[8..20] != txid {
        return None;
    }
    let len = (u16::from_be_bytes([d[2], d[3]]) as usize).min(d.len() - 20);
    let mut i = 20;
    let end = 20 + len;
    let mut plain = None;
    while i + 4 <= end {
        let t = u16::from_be_bytes([d[i], d[i + 1]]);
        let l = u16::from_be_bytes([d[i + 2], d[i + 3]]) as usize;
        let v = d.get(i + 4..i + 4 + l)?;
        if (t == 0x0020 || t == 0x0001) && l >= 8 && v[1] == 0x01 {
            let mut port = u16::from_be_bytes([v[2], v[3]]);
            let mut ip = u32::from_be_bytes([v[4], v[5], v[6], v[7]]);
            if t == 0x0020 {
                port ^= (MAGIC >> 16) as u16;
                ip ^= MAGIC;
                return Some(SocketAddr::V4(SocketAddrV4::new(ip.into(), port)));
            }
            plain = Some(SocketAddr::V4(SocketAddrV4::new(ip.into(), port)));
        }
        i += 4 + ((l + 3) & !3);
    }
    plain
}

/// Pregunta a varios servidores STUN desde `sock` y devuelve la primera dirección pública recibida.
pub fn public_addr(sock: &UdpSocket) -> Option<SocketAddr> {
    let txid: [u8; 12] = *uuid::Uuid::new_v4().as_bytes().first_chunk().unwrap();
    let req = request(&txid);
    let mut sent = 0;
    for s in SERVERS {
        if let Some(addr) = s.to_socket_addrs().ok().and_then(|mut a| a.find(|a| a.is_ipv4())) {
            if sock.send_to(&req, addr).is_ok() {
                sent += 1;
            }
        }
    }
    if sent == 0 {
        return None;
    }
    let deadline = Instant::now() + Duration::from_millis(800);
    let mut buf = [0u8; 576];
    let mut found = None;
    while let Some(left) = deadline.checked_duration_since(Instant::now()).filter(|d| !d.is_zero()) {
        let _ = sock.set_read_timeout(Some(left));
        match sock.recv_from(&mut buf) {
            Ok((n, _)) => {
                if let Some(a) = parse_response(&buf[..n], &txid) {
                    found = Some(a);
                    break;
                }
            }
            Err(_) => break,
        }
    }
    let _ = sock.set_read_timeout(None);
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn xor_mapped_address() {
        // respuesta para 192.0.2.1:32853 (RFC 5769 §2.2 usa este valor)
        let txid = [0xb7, 0xe7, 0xa7, 0x01, 0xbc, 0x34, 0xd6, 0x86, 0xfa, 0x87, 0xdf, 0xae];
        let mut r = vec![0x01, 0x01, 0x00, 0x0c];
        r.extend_from_slice(&MAGIC.to_be_bytes());
        r.extend_from_slice(&txid);
        r.extend_from_slice(&[0x00, 0x20, 0x00, 0x08, 0x00, 0x01, 0xa1, 0x47, 0xe1, 0x12, 0xa6, 0x43]);
        assert_eq!(parse_response(&r, &txid), Some("192.0.2.1:32853".parse().unwrap()));
        let otro = [0u8; 12];
        assert_eq!(parse_response(&r, &otro), None);
    }
}
