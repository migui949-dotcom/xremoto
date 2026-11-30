//! Decodificación H.264 con FFmpeg: hardware (VAAPI/CUDA) si se puede, si no software
//! con threading por slices (el threading por frames añade 1 frame de retardo por hilo).

use crate::net::VideoPacket;
use anyhow::{Result, anyhow};
use ffmpeg_next as ff;
use ff::ffi;
use std::ptr;
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};
use std::time::Instant;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PixFmt {
    Yuv420p,
    Nv12,
}

pub struct Frame {
    pub fmt: PixFmt,
    pub width: u32,
    pub height: u32,
    /// planos y strides (Y,U,V) o (Y,UV)
    pub planes: Vec<(Vec<u8>, usize)>,
    pub rtp_ts: u32,
    pub arrival: Instant,
    pub decoded: Instant,
}

/// Buzón con el último frame decodificado: si el render va lento se descartan los viejos.
#[derive(Clone, Default)]
pub struct Mailbox(Arc<Mutex<Option<Frame>>>, pub Arc<std::sync::atomic::AtomicU32>, pub Arc<std::sync::atomic::AtomicU32>);

impl Mailbox {
    pub fn put(&self, f: Frame) -> bool {
        let mut g = self.0.lock().unwrap();
        let dropped = g.is_some();
        *g = Some(f);
        dropped
    }
    pub fn take(&self) -> Option<Frame> {
        self.0.lock().unwrap().take()
    }
}

static mut HW_PIX_FMT: ffi::AVPixelFormat = ffi::AVPixelFormat::AV_PIX_FMT_NONE;

unsafe extern "C" fn get_hw_format(
    _ctx: *mut ffi::AVCodecContext,
    mut fmts: *const ffi::AVPixelFormat,
) -> ffi::AVPixelFormat {
    unsafe {
        let want = HW_PIX_FMT;
        let first = *fmts;
        while *fmts != ffi::AVPixelFormat::AV_PIX_FMT_NONE {
            if *fmts == want {
                return want;
            }
            fmts = fmts.add(1);
        }
        log::warn!("el decodificador no ofrece el formato hardware; usando software");
        first
    }
}

pub struct Decoder {
    dec: ff::decoder::Video,
    hw: bool,
    pub name: String,
    pub last_count: u32,
    frame: ff::frame::Video,
    sw: ff::frame::Video,
}

fn open(decoder: &str, threads: usize) -> Result<Decoder> {
    let codec = ff::decoder::find(ff::codec::Id::H264).ok_or_else(|| anyhow!("FFmpeg no tiene decodificador H.264 (¿ffmpeg-free? instala ffmpeg completo)"))?;
    let mut ctx = ff::codec::context::Context::new_with_codec(codec);
    let mut hw = false;
    unsafe {
        let c = ctx.as_mut_ptr();
        (*c).flags |= ffi::AV_CODEC_FLAG_LOW_DELAY as i32;
        (*c).flags2 |= ffi::AV_CODEC_FLAG2_FAST as i32;
        (*c).thread_type = ffi::FF_THREAD_SLICE as i32;
        (*c).thread_count = if threads == 0 { 0 } else { threads as i32 };

        let (dev_type, pix) = match decoder {
            "vaapi" => (ffi::AVHWDeviceType::AV_HWDEVICE_TYPE_VAAPI, ffi::AVPixelFormat::AV_PIX_FMT_VAAPI),
            "cuda" => (ffi::AVHWDeviceType::AV_HWDEVICE_TYPE_CUDA, ffi::AVPixelFormat::AV_PIX_FMT_CUDA),
            _ => (ffi::AVHWDeviceType::AV_HWDEVICE_TYPE_NONE, ffi::AVPixelFormat::AV_PIX_FMT_NONE),
        };
        if dev_type != ffi::AVHWDeviceType::AV_HWDEVICE_TYPE_NONE {
            let mut dev: *mut ffi::AVBufferRef = ptr::null_mut();
            let r = ffi::av_hwdevice_ctx_create(&mut dev, dev_type, ptr::null(), ptr::null_mut(), 0);
            if r < 0 {
                return Err(anyhow!("no se pudo abrir {decoder}: {}", ff::Error::from(r)));
            }
            (*c).hw_device_ctx = ffi::av_buffer_ref(dev);
            ffi::av_buffer_unref(&mut dev);
            HW_PIX_FMT = pix;
            (*c).get_format = Some(get_hw_format);
            hw = true;
        }
    }
    if hw && codec.name() != "h264" {
        return Err(anyhow!("el decodificador {} no admite aceleración por hardware", codec.name()));
    }
    let dec = ctx.decoder().video()?;
    let base = if codec.name() == "h264" { "software".to_string() } else { codec.name().to_string() };
    Ok(Decoder {
        dec,
        hw,
        last_count: 0,
        name: if hw { decoder.to_string() } else { base },
        frame: ff::frame::Video::empty(),
        sw: ff::frame::Video::empty(),
    })
}

impl Decoder {
    pub fn is_hw(&self) -> bool {
        self.hw
    }

    pub fn new(pref: &str, threads: usize) -> Result<Decoder> {
        ff::init()?;
        let order: Vec<&str> = match pref {
            "auto" => vec!["vaapi", "cuda", "software"],
            p => vec![p, "software"],
        };
        let mut last = None;
        for d in order {
            match open(d, threads) {
                Ok(dec) => return Ok(dec),
                Err(e) => {
                    log::info!("decodificador {d} no disponible: {e}");
                    last = Some(e);
                }
            }
        }
        Err(last.unwrap_or_else(|| anyhow!("sin decodificador")))
    }

    /// Decodifica un frame. Devuelve el frame listo para pintar (si salió alguno).
    pub fn decode(&mut self, p: &VideoPacket) -> Result<Option<Frame>> {
        let pkt = ff::Packet::copy(&p.data);
        if let Err(e) = self.dec.send_packet(&pkt) {
            return Err(anyhow!("send_packet: {e}"));
        }
        let mut out = None;
        self.last_count = 0;
        while self.dec.receive_frame(&mut self.frame).is_ok() {
            self.last_count += 1;
            let src = if self.hw && unsafe { (*self.frame.as_ptr()).hw_frames_ctx.is_null() == false } {
                unsafe {
                    let r = ffi::av_hwframe_transfer_data(self.sw.as_mut_ptr(), self.frame.as_ptr(), 0);
                    if r < 0 {
                        return Err(anyhow!("hwframe_transfer: {}", ff::Error::from(r)));
                    }
                }
                &self.sw
            } else {
                &self.frame
            };
            out = Some(to_frame(src, p)?);
        }
        Ok(out)
    }
}

fn to_frame(f: &ff::frame::Video, p: &VideoPacket) -> Result<Frame> {
    use ff::format::Pixel;
    let (fmt, nplanes) = match f.format() {
        Pixel::YUV420P | Pixel::YUVJ420P => (PixFmt::Yuv420p, 3),
        Pixel::NV12 => (PixFmt::Nv12, 2),
        other => return Err(anyhow!("formato de píxel no soportado: {other:?}")),
    };
    let mut planes = Vec::with_capacity(nplanes);
    for i in 0..nplanes {
        planes.push((f.data(i).to_vec(), f.stride(i)));
    }
    Ok(Frame {
        fmt,
        width: f.width(),
        height: f.height(),
        planes,
        rtp_ts: p.rtp_ts,
        arrival: p.arrival,
        decoded: Instant::now(),
    })
}

/// Hilo de decodificación: consume paquetes y deja el último frame en el buzón.
pub fn run(mut dec: Decoder, rx: Receiver<VideoPacket>, mailbox: Mailbox, notify: impl Fn(), on_error: impl Fn()) {
    let mut errors = 0;
    let (mut n_in, mut n_out, mut n_multi, mut t) = (0u32, 0u32, 0u32, Instant::now());
    while let Ok(p) = rx.recv() {
        n_in += 1;
        if t.elapsed().as_secs() >= 1 {
            log::debug!("decodificador: entran {n_in}, salen {n_out}, varios-por-paquete {n_multi}");
            n_in = 0; n_out = 0; n_multi = 0; t = Instant::now();
        }
        let r = dec.decode(&p);
        if let Ok(Some(_)) = &r { n_out += 1; }
        if dec.last_count > 1 { n_multi += 1; }
        match r {
            Ok(Some(f)) => {
                errors = 0;
                if mailbox.put(f) { mailbox.1.fetch_add(1, std::sync::atomic::Ordering::Relaxed); }
                notify();
            }
            Ok(None) => { mailbox.2.fetch_add(1, std::sync::atomic::Ordering::Relaxed); }
            Err(e) => {
                errors += 1;
                mailbox.2.fetch_add(1000, std::sync::atomic::Ordering::Relaxed);
                if errors == 1 { log::warn!("error de decodificación: {e}; pidiendo keyframe"); }
                if errors == 1 || errors % 10 == 0 {
                    on_error();
                }
            }
        }
    }
}
