//! Audio: Opus (FFmpeg) -> cola compartida -> callback de SDL con búfer pequeño.

use crate::net::AudioPacket;
use anyhow::{Result, anyhow};
use ffmpeg_next as ff;
use std::collections::VecDeque;
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};

pub const RATE: i32 = 48000;
pub const CHANNELS: u8 = 2;

#[derive(Clone, Default)]
pub struct Ring(pub Arc<Mutex<VecDeque<f32>>>);

/// Callback de SDL: saca muestras de la cola; si se vacía, silencio.
pub struct Player {
    pub ring: Ring,
    pub volume: f32,
}

impl sdl2::audio::AudioCallback for Player {
    type Channel = f32;
    fn callback(&mut self, out: &mut [f32]) {
        let mut q = self.ring.0.lock().unwrap();
        for s in out.iter_mut() {
            *s = q.pop_front().map(|v| v * self.volume).unwrap_or(0.0);
        }
    }
}

pub fn run(rx: Receiver<AudioPacket>, ring: Ring, latency_ms: u32) -> Result<()> {
    ff::init()?;
    let codec = ff::decoder::find(ff::codec::Id::OPUS).ok_or_else(|| anyhow!("FFmpeg sin decodificador Opus"))?;
    let mut ctx = ff::codec::context::Context::new_with_codec(codec);
    unsafe {
        let c = ctx.as_mut_ptr();
        (*c).sample_rate = RATE;
        ff::ffi::av_channel_layout_default(&mut (*c).ch_layout, CHANNELS as i32);
    }
    let mut dec = ctx.decoder().audio()?;
    let mut frame = ff::frame::Audio::empty();
    let max_samples = (RATE as usize * CHANNELS as usize * latency_ms.max(10) as usize * 2) / 1000;
    let target = max_samples / 2;
    let mut interleaved: Vec<f32> = Vec::with_capacity(4096);

    while let Ok(p) = rx.recv() {
        if dec.send_packet(&ff::Packet::copy(&p.data)).is_err() {
            continue;
        }
        while dec.receive_frame(&mut frame).is_ok() {
            interleaved.clear();
            let n = frame.samples();
            let ch = frame.channel_layout().channels() as usize;
            let planar = frame.is_planar();
            for i in 0..n {
                for c in 0..CHANNELS as usize {
                    let src_c = c.min(ch.saturating_sub(1));
                    let v = if planar {
                        frame.plane::<f32>(src_c)[i]
                    } else {
                        frame.plane::<f32>(0)[i * ch + src_c]
                    };
                    interleaved.push(v);
                }
            }
            let mut q = ring.0.lock().unwrap();
            q.extend(interleaved.iter().copied());
            // Si se acumula retardo (p.ej. tras un parón de red) recortamos hasta el objetivo.
            if q.len() > max_samples {
                let drop = q.len() - target;
                q.drain(..drop - drop % CHANNELS as usize);
            }
        }
    }
    Ok(())
}
