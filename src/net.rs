//! Sesión WebRTC con la consola (str0m, sans-IO, un solo socket UDP).

use crate::api::{Api, Session};
use crate::protocol::{self, InputReport};
use anyhow::{Context, Result, anyhow, bail};
use serde_json::Value;
use std::collections::HashMap;
use std::io::ErrorKind;
use std::net::{IpAddr, SocketAddr, UdpSocket};
use std::sync::mpsc::{Receiver, Sender, TryRecvError};
use std::time::{Duration, Instant};
use str0m::change::{SdpAnswer, SdpPendingOffer};
use str0m::channel::{ChannelConfig, ChannelId, Reliability};
use str0m::media::{Direction, KeyframeRequestKind, MediaKind, Mid};
use str0m::net::{Protocol, Receive};
use str0m::{Candidate, Event, IceConnectionState, Input, Output, Rtc, RtcConfig};

/// Paquete de vídeo completo (un frame H.264 en Annex B).
pub struct VideoPacket {
    pub data: std::sync::Arc<[u8]>,
    pub rtp_ts: u32,
    pub arrival: Instant,
}

pub struct AudioPacket {
    pub data: std::sync::Arc<[u8]>,
}

/// Órdenes del hilo principal al hilo de red.
pub enum Cmd {
    Input(Vec<u8>),
    Control(String),
    Keyframe,
    Quit,
}

/// Eventos del hilo de red hacia la interfaz.
pub enum NetEvent {
    Status(String),
    Connected,
    Rumble(protocol::Rumble),
    Stats { kbps: u32, fps: u32, lost: u32 },
    Closed(String),
    /// La consola avisa de inactividad: cerrará en N segundos si no recibe input.
    IdleWarning(u64),
}

/// Despierta el hilo de red (que duerme en recv_from) para que procese órdenes ya.
#[derive(Clone)]
pub struct Waker {
    sock: std::sync::Arc<UdpSocket>,
    target: SocketAddr,
}

impl Waker {
    pub fn wake(&self) {
        let _ = self.sock.send_to(&[0], self.target);
    }
}

pub struct Options {
    pub max_bitrate_kbps: u32,
    pub reorder_packets: usize,
    pub keyframe_interval: u64,
    pub width: u32,
    pub height: u32,
}

/// IP local con la que salimos a Internet / LAN.
fn local_ip() -> Result<IpAddr> {
    let s = UdpSocket::bind("0.0.0.0:0")?;
    s.connect("8.8.8.8:53")?;
    Ok(s.local_addr()?.ip())
}

fn munge_offer(sdp: &str, max_kbps: u32) -> String {
    let mut out = String::with_capacity(sdp.len() + 64);
    let mut in_video = false;
    for line in sdp.lines() {
        if line.starts_with("m=") {
            in_video = line.starts_with("m=video");
        }
        // Audio estéreo
        if line.starts_with("a=fmtp:") && line.contains("useinbandfec=1") && !line.contains("stereo=1") {
            out.push_str(&line.replace("useinbandfec=1", "useinbandfec=1;stereo=1"));
            out.push_str("\r\n");
            continue;
        }
        out.push_str(line);
        out.push_str("\r\n");
        if in_video && line.starts_with("c=") && max_kbps > 0 {
            out.push_str(&format!("b=AS:{max_kbps}\r\n"));
        }
    }
    out
}

pub struct Connection {
    rtc: Rtc,
    sock: UdpSocket,
    local: SocketAddr,
    waker_port: u16,
    video_mid: Mid,
    audio_mid: Mid,
}

/// Negocia la sesión (SDP + ICE) y devuelve la conexión lista para `run`.
pub fn negotiate(api: &Api, session: &Session, opt: &Options) -> Result<(Connection, Waker)> {
    let ip = local_ip().context("no encuentro la IP local")?;
    let sock = UdpSocket::bind(SocketAddr::new(ip, 0))?;
    let local = sock.local_addr()?;
    // Búfer de recepción grande: un keyframe 1080p son cientos de paquetes de golpe.
    set_recv_buffer(&sock, 8 << 20);

    let waker_sock = UdpSocket::bind(SocketAddr::new(ip, 0))?;
    let waker_port = waker_sock.local_addr()?.port();
    let waker = Waker { sock: std::sync::Arc::new(waker_sock), target: local };

    let mut cfg = RtcConfig::new()
        .clear_codecs()
        .enable_opus(true, false)
        .set_reordering_size_video(opt.reorder_packets.max(1))
        .set_reordering_size_audio(opt.reorder_packets.clamp(1, 10));
    {
        let cc = cfg.codec_config();
        // Preferencia: High, Main, Constrained Baseline, Baseline (con RTX para recuperar pérdidas)
        cc.add_h264(102.into(), Some(103.into()), true, 0x64001f);
        cc.add_h264(104.into(), Some(105.into()), true, 0x4d001f);
        cc.add_h264(106.into(), Some(107.into()), true, 0x42e01f);
        cc.add_h264(108.into(), Some(109.into()), true, 0x42001f);
    }
    let mut rtc = cfg.build(Instant::now());
    let mut local_cands = vec![Candidate::host(local, "udp")?];
    // Dirección pública (para jugar desde otra red). En casa no hace falta, pero no estorba.
    match crate::stun::public_addr(&sock) {
        Some(public) if public != local => {
            log::info!("dirección pública (STUN): {public}");
            local_cands.push(Candidate::server_reflexive(public, local, "udp")?);
        }
        Some(_) => log::info!("sin NAT: la dirección local ya es pública"),
        None => log::info!("STUN sin respuesta: solo candidatos locales"),
    }
    for c in &local_cands {
        rtc.add_local_candidate(c.clone());
    }

    let mut api_sdp = rtc.sdp_api();
    let audio_mid = api_sdp.add_media(MediaKind::Audio, Direction::SendRecv, None, None, None);
    let video_mid = api_sdp.add_media(MediaKind::Video, Direction::RecvOnly, None, None, None);
    for (label, proto) in [("chat", "chatV1"), ("control", "controlV1"), ("input", "1.0"), ("message", "messageV1")] {
        api_sdp.add_channel_with_config(ChannelConfig {
            label: label.into(),
            ordered: true,
            reliability: Reliability::Reliable,
            negotiated: None,
            protocol: proto.into(),
        });
    }
    let (offer, pending): (_, SdpPendingOffer) = api_sdp.apply().ok_or_else(|| anyhow!("sin oferta SDP"))?;
    let offer = munge_offer(&offer.to_sdp_string(), opt.max_bitrate_kbps);
    log::debug!("oferta SDP:\n{offer}");

    let answer = api.sdp(session, &offer)?;
    log::debug!("respuesta SDP:\n{answer}");
    let answer = SdpAnswer::from_sdp_string(&answer).map_err(|e| anyhow!("SDP de la consola no válido: {e}"))?;
    rtc.sdp_api().accept_answer(pending, answer)?;

    let local_sdp: Vec<String> = local_cands.iter().map(|c| c.to_sdp_string()).collect();
    let remote = api.ice(session, &local_sdp)?;
    let mut added = 0;
    for c in remote {
        match Candidate::from_sdp_string(&c.candidate) {
            Ok(cand) if cand.addr().is_ipv4() == local.is_ipv4() => {
                log::info!("candidato remoto: {}", cand.addr());
                rtc.add_remote_candidate(cand);
                added += 1;
            }
            Ok(_) => {}
            Err(e) => log::debug!("candidato ignorado {}: {e}", c.candidate),
        }
    }
    if added == 0 {
        bail!("la consola no envió candidatos ICE utilizables");
    }
    Ok((Connection { rtc, sock, local, waker_port, video_mid, audio_mid }, waker))
}

fn set_recv_buffer(sock: &UdpSocket, bytes: i32) {
    #[cfg(unix)]
    unsafe {
        use std::os::fd::AsRawFd;
        unsafe extern "C" {
            fn setsockopt(fd: i32, level: i32, name: i32, val: *const core::ffi::c_void, len: u32) -> i32;
        }
        const SOL_SOCKET: i32 = 1;
        const SO_RCVBUF: i32 = 8;
        let v = bytes;
        setsockopt(sock.as_raw_fd(), SOL_SOCKET, SO_RCVBUF, &v as *const i32 as *const _, 4);
    }
}

struct Channels {
    ids: HashMap<String, ChannelId>,
    pending: HashMap<String, Vec<(bool, Vec<u8>)>>,
}

impl Channels {
    fn send(&mut self, rtc: &mut Rtc, label: &str, binary: bool, data: Vec<u8>) {
        if let Some(id) = self.ids.get(label) {
            if let Some(mut ch) = rtc.channel(*id) {
                if let Err(e) = ch.write(binary, &data) {
                    log::warn!("[{label}] error al enviar: {e}");
                }
                return;
            }
        }
        self.pending.entry(label.to_string()).or_default().push((binary, data));
    }
}

/// Bucle principal del hilo de red.
pub fn run(
    mut c: Connection,
    opt: Options,
    cmds: Receiver<Cmd>,
    video: Sender<VideoPacket>,
    audio: Sender<AudioPacket>,
    events: impl Fn(NetEvent),
) -> Result<()> {
    let mut buf = vec![0u8; 2048];
    let mut ch = Channels { ids: HashMap::new(), pending: HashMap::new() };
    let mut encoder = protocol::InputEncoder::new(Instant::now());
    let mut connected = false;
    let mut last_kf_req = Instant::now() - Duration::from_secs(10);
    let mut periodic_kf = Instant::now();
    let mut need_keyframe = true;
    let (mut st_bytes, mut st_frames, mut st_lost, mut st_t) = (0usize, 0u32, 0u32, Instant::now());
    let start = Instant::now();
    let (mut st_unique, mut last_ts) = (0u32, 0u32);
    // ICE «Disconnected» suele ser un microcorte que se recupera solo: solo se cierra si dura
    let mut ice_lost: Option<Instant> = None;
    const ICE_GRACIA: Duration = Duration::from_secs(15);

    events(NetEvent::Status("Conectando (ICE/DTLS)...".into()));

    loop {
        // 1) Órdenes pendientes del hilo principal
        loop {
            match cmds.try_recv() {
                Ok(Cmd::Input(p)) => ch.send(&mut c.rtc, "input", true, p),
                Ok(Cmd::Control(s)) => ch.send(&mut c.rtc, "control", false, s.into_bytes()),
                Ok(Cmd::Keyframe) => need_keyframe = true,
                Ok(Cmd::Quit) | Err(TryRecvError::Disconnected) => {
                    c.rtc.disconnect();
                    return Ok(());
                }
                Err(TryRecvError::Empty) => break,
            }
        }

        if need_keyframe && connected && last_kf_req.elapsed() > Duration::from_millis(150) {
            need_keyframe = false;
            last_kf_req = Instant::now();
            log::info!("pidiendo keyframe");
            if let Some(mut w) = c.rtc.writer(c.video_mid) {
                let _ = w.request_keyframe(None, KeyframeRequestKind::Pli);
            }
            ch.send(&mut c.rtc, "control", false, protocol::control_keyframe().into_bytes());
        }
        if opt.keyframe_interval > 0 && periodic_kf.elapsed().as_secs() >= opt.keyframe_interval {
            periodic_kf = Instant::now();
            ch.send(&mut c.rtc, "control", false, protocol::control_keyframe().into_bytes());
        }

        // 2) Vaciar la salida de str0m
        let timeout = loop {
            match c.rtc.poll_output()? {
                Output::Timeout(t) => break t,
                Output::Transmit(t) => {
                    let _ = c.sock.send_to(&t.contents, t.destination);
                }
                Output::Event(ev) => match ev {
                    Event::IceConnectionStateChange(s) => {
                        log::info!("ICE: {s:?}");
                        if s == IceConnectionState::Disconnected {
                            if ice_lost.is_none() {
                                ice_lost = Some(Instant::now());
                                events(NetEvent::Status("Conexión inestable, reintentando...".into()));
                            }
                        } else if let Some(t) = ice_lost.take() {
                            log::info!("conexión recuperada tras {:.1} s", t.elapsed().as_secs_f32());
                            events(NetEvent::Status(String::new()));
                            need_keyframe = true;
                        }
                    }
                    Event::Connected => {
                        log::info!("DTLS conectado en {:?}", start.elapsed());
                        connected = true;
                        events(NetEvent::Status("Conectado, esperando vídeo...".into()));
                    }
                    Event::ChannelOpen(id, label) => {
                        log::info!("canal abierto: {label}");
                        ch.ids.insert(label.clone(), id);
                        if label == "message" {
                            ch.send(&mut c.rtc, "message", false, protocol::message_handshake().into_bytes());
                        }
                        if let Some(q) = ch.pending.remove(&label) {
                            for (bin, d) in q {
                                ch.send(&mut c.rtc, &label, bin, d);
                            }
                        }
                    }
                    Event::ChannelData(d) => {
                        let label = ch.ids.iter().find(|(_, v)| **v == d.id).map(|(k, _)| k.clone()).unwrap_or_default();
                        match label.as_str() {
                            "message" => {
                                match on_message(&mut c.rtc, &mut ch, &mut encoder, &d.data, &opt) {
                                    Some(NetEvent::Closed(quit)) => {
                                        events(NetEvent::Closed(quit));
                                        return Ok(());
                                    }
                                    Some(ev) => events(ev),
                                    None => {}
                                }
                            }
                            "input" => match protocol::parse_input(&d.data) {
                                Some(InputReport::Rumble(r)) => events(NetEvent::Rumble(r)),
                                Some(InputReport::ServerVideo { width, height }) => {
                                    log::info!("vídeo del servidor: {width}x{height}")
                                }
                                Some(InputReport::Other(t)) => log::debug!("input report {t}"),
                                None => {}
                            },
                            other => log::debug!("[{other}] {}", String::from_utf8_lossy(&d.data)),
                        }
                    }
                    Event::ChannelClose(id) => log::info!("canal cerrado {id:?}"),
                    Event::MediaData(m) => {
                        if m.mid == c.video_mid {
                            if !m.contiguous {
                                st_lost += 1;
                                need_keyframe = true;
                            }
                            if is_idr(&m.data) {
                                log::debug!("keyframe recibido ({} KB)", m.data.len() / 1024);
                            }
                            if m.time.numer() as u32 != last_ts { st_unique += 1; last_ts = m.time.numer() as u32; }
                            st_bytes += m.data.len();
                            st_frames += 1;
                            let _ = video.send(VideoPacket { data: m.data, rtp_ts: m.time.numer() as u32, arrival: m.network_time });
                        } else if m.mid == c.audio_mid {
                            let _ = audio.send(AudioPacket { data: m.data });
                        }
                    }
                    _ => {}
                },
            }
        };

        if st_t.elapsed() >= Duration::from_secs(1) {
            let secs = st_t.elapsed().as_secs_f32();
            events(NetEvent::Stats {
                kbps: (st_bytes as f32 * 8.0 / 1000.0 / secs) as u32,
                fps: (st_frames as f32 / secs).round() as u32,
                lost: st_lost,
            });
            st_bytes = 0;
            st_frames = 0;
            st_lost = 0;
            log::debug!("timestamps únicos/s: {st_unique}");
            st_unique = 0;
            st_t = Instant::now();
        }

        if ice_lost.is_some_and(|t| t.elapsed() >= ICE_GRACIA) {
            events(NetEvent::Closed(format!("conexión perdida (sin respuesta de la consola en {} s)", ICE_GRACIA.as_secs())));
            return Ok(());
        }

        // 3) Esperar datos de red (o el timeout que pida str0m)
        let now = Instant::now();
        let wait = timeout.saturating_duration_since(now);
        if wait.is_zero() {
            c.rtc.handle_input(Input::Timeout(now))?;
            continue;
        }
        c.sock.set_read_timeout(Some(wait.min(Duration::from_millis(50))))?;
        match c.sock.recv_from(&mut buf) {
            Ok((n, source)) => {
                if source.ip() == c.local.ip() && source.port() == c.waker_port {
                    continue; // despertador
                }
                let Ok(contents) = buf[..n].try_into() else { continue };
                c.rtc.handle_input(Input::Receive(
                    Instant::now(),
                    Receive { proto: Protocol::Udp, source, destination: c.local, contents },
                ))?;
            }
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
                c.rtc.handle_input(Input::Timeout(Instant::now()))?;
            }
            Err(e) => return Err(e.into()),
        }
    }
}

/// Procesa un mensaje del canal "message". Devuelve un evento para la interfaz si hace falta
/// (Closed si la consola cierra de verdad).
fn on_message(rtc: &mut Rtc, ch: &mut Channels, enc: &mut protocol::InputEncoder, data: &[u8], opt: &Options) -> Option<NetEvent> {
    let v: Value = serde_json::from_slice(data).ok()?;
    match v["type"].as_str() {
        Some("HandshakeAck") => {
            log::info!("handshake completado");
            ch.send(rtc, "control", false, protocol::control_auth().into_bytes());
            ch.send(rtc, "control", false, protocol::control_gamepad(0, true).into_bytes());
            ch.send(rtc, "input", true, enc.client_metadata(1));
            for m in protocol::message_config(opt.width, opt.height) {
                ch.send(rtc, "message", false, m.into_bytes());
            }
            ch.send(rtc, "control", false, protocol::control_keyframe().into_bytes());
        }
        Some("TransactionStart") | Some("Message") => {
            let target = v["target"].as_str().unwrap_or("");
            let id = v["id"].as_str().unwrap_or("");
            log::info!("mensaje de la consola: {target}");
            match target {
                "/streaming/sessionLifetimeManagement/serverInitiatedDisconnect" => {
                    ch.send(rtc, "message", false, protocol::transaction_complete(id, Value::String(String::new())).into_bytes());
                    let c: Value = serde_json::from_str(v["content"].as_str().unwrap_or("{}")).unwrap_or_default();
                    // Con «WarningForBeingIdle» la consola solo avisa: echa a los secondsUntilKick
                    // si no le llega input. No es un cierre.
                    if c["reason"] == "WarningForBeingIdle" {
                        let secs = c["secondsUntilKick"].as_u64().unwrap_or(120);
                        log::warn!("la consola avisa de inactividad: cierra en {secs} s si no recibe input");
                        return Some(NetEvent::IdleWarning(secs));
                    }
                    log::warn!("desconexión pedida por la consola: {v}");
                    let motivo = c["reason"].as_str().map(|r| format!(" ({r})")).unwrap_or_default();
                    return Some(NetEvent::Closed(format!("la consola cerró la sesión{motivo}")));
                }
                "/streaming/systemUi/messages/ShowMessageDialog" => {
                    let c: Value = serde_json::from_str(v["content"].as_str().unwrap_or("{}")).unwrap_or_default();
                    log::warn!("diálogo: {} — {}", c["TitleText"], c["ContentText"]);
                    if v["type"] == "TransactionStart" {
                        ch.send(rtc, "message", false, protocol::transaction_complete(id, serde_json::json!({"Result": 0})).into_bytes());
                    }
                }
                _ => {
                    if v["type"] == "TransactionStart" {
                        ch.send(rtc, "message", false, protocol::transaction_complete(id, Value::String(String::new())).into_bytes());
                    }
                }
            }
        }
        other => log::debug!("message: {other:?}"),
    }
    None
}

/// ¿Contiene el frame (Annex B) un NAL IDR?
fn is_idr(d: &[u8]) -> bool {
    d.windows(4).any(|w| w[0] == 0 && w[1] == 0 && w[2] == 1 && (w[3] & 0x1f) == 5)
}
