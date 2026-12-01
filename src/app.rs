//! Ventana, render, audio y bucle de eventos (hilo principal).

use crate::config::Config;
use crate::input::{Bind, Input, Pad, mouse_index};
use crate::net::{Cmd, NetEvent, Waker};
use crate::protocol::{self, FrameMetadata, InputEncoder};
use crate::video::{Frame, Mailbox, PixFmt};
use anyhow::{Result, anyhow};
use sdl2::event::{Event, WindowEvent};
use sdl2::keyboard::{Keycode, Mod};
use sdl2::pixels::PixelFormatEnum;
use sdl2::rect::Rect;
use sdl2::render::Texture;
use std::sync::mpsc::{Receiver, Sender};
use std::time::{Duration, Instant};

/// Evento SDL personalizado para despertar el bucle (frame nuevo o evento de red).
pub struct Wake;

pub struct Stats {
    frames: u32,
    dropped: u32,
    lat_sum: f32,
    dec_sum: f32,
    t: Instant,
    net: String,
    netlog: String,
    pub dec_name: String,
}

pub struct Ctx {
    pub cfg: Config,
    pub cmds: Sender<Cmd>,
    pub waker: Waker,
    pub net_events: Receiver<NetEvent>,
    pub mailbox: Mailbox,
    pub epoch: Instant,
    pub ring: crate::audio::Ring,
    pub dec_name: String,
}

fn fit(win: (u32, u32), vid: (u32, u32)) -> Rect {
    let (ww, wh) = (win.0 as f32, win.1 as f32);
    let s = (ww / vid.0 as f32).min(wh / vid.1 as f32);
    let (w, h) = ((vid.0 as f32 * s) as u32, (vid.1 as f32 * s) as u32);
    Rect::new(((win.0 - w) / 2) as i32, ((win.1 - h) / 2) as i32, w, h)
}

fn upload(tex: &mut Texture, f: &Frame) -> Result<()> {
    match f.fmt {
        PixFmt::Yuv420p => tex
            .update_yuv(None, &f.planes[0].0, f.planes[0].1, &f.planes[1].0, f.planes[1].1, &f.planes[2].0, f.planes[2].1)
            .map_err(|e| anyhow!(e.to_string())),
        PixFmt::Nv12 => unsafe {
            let r = sdl2::sys::SDL_UpdateNVTexture(
                tex.raw(),
                std::ptr::null(),
                f.planes[0].0.as_ptr(),
                f.planes[0].1 as i32,
                f.planes[1].0.as_ptr(),
                f.planes[1].1 as i32,
            );
            if r != 0 { Err(anyhow!(sdl2::get_error())) } else { Ok(()) }
        },
    }
}

pub fn run(sdl: sdl2::Sdl, ctx: Ctx) -> Result<()> {
    let cfg = &ctx.cfg;
    let video = sdl.video().map_err(|e| anyhow!(e))?;
    let events = sdl.event().map_err(|e| anyhow!(e))?;
    events.register_custom_event::<Wake>().map_err(|e| anyhow!(e))?;
    let gc = sdl.game_controller().map_err(|e| anyhow!(e))?;
    sdl2::hint::set("SDL_RENDER_SCALE_QUALITY", if cfg.video.scale_quality == "nearest" { "0" } else { "1" });
    sdl2::hint::set("SDL_VIDEO_MINIMIZE_ON_FOCUS_LOSS", "0");
    sdl2::hint::set("SDL_JOYSTICK_ALLOW_BACKGROUND_EVENTS", "1");

    let mut wb = video.window("xremoto", 1280, 720);
    wb.position_centered().resizable().allow_highdpi();
    if cfg.video.fullscreen {
        wb.fullscreen_desktop();
    }
    let window = wb.build()?;
    let mut cb = window.into_canvas().accelerated();
    if cfg.video.vsync {
        cb = cb.present_vsync();
    }
    let mut canvas = cb.build()?;
    log::info!("render: {}", canvas.info().name);
    let creator = canvas.texture_creator();
    let mut texture: Option<(Texture, PixFmt, u32, u32)> = None;

    // Audio: dispositivo con callback y búfer pequeño (256 muestras ≈ 5 ms)
    let audio_dev = if cfg.audio.enabled {
        let a = sdl.audio().map_err(|e| anyhow!(e))?;
        let spec = sdl2::audio::AudioSpecDesired { freq: Some(crate::audio::RATE), channels: Some(crate::audio::CHANNELS), samples: Some(256) };
        let ring = ctx.ring.clone();
        let vol = cfg.audio.volume;
        match a.open_playback(None, &spec, |_| crate::audio::Player { ring, volume: vol }) {
            Ok(d) => {
                d.resume();
                crate::salida_audio::vigilar();
                Some(d)
            }
            Err(e) => {
                log::warn!("sin audio: {e}");
                None
            }
        }
    } else {
        None
    };

    let mut input = Input::new(&cfg.input);
    if cfg.input.keyboard_mouse && cfg.input.native_mkb {
        log::info!("ratón y teclado nativos (escala {})", cfg.input.native_mouse_scale);
    }
    let mut enc = InputEncoder::new(ctx.epoch);
    let mut meta: Vec<FrameMetadata> = Vec::new();
    let mut last_sent: Vec<protocol::Gamepad> = Vec::new();
    let mut last_send = Instant::now();
    let mut stats = Stats { frames: 0, dropped: 0, lat_sum: 0.0, dec_sum: 0.0, t: Instant::now(), net: String::new(), netlog: String::new(), dec_name: ctx.dec_name.clone() };
    let mut status = String::from("Conectando...");
    // Anti-inactividad: la consola echa si en ~2-3 min no «ve» input (p.ej. jugando solo con
    // ratón/teclado nativos). Mientras haya actividad local, cada minuto se manda un toque
    // minúsculo de stick (muy por debajo de cualquier zona muerta).
    let mut actividad = Instant::now();
    let mut ultimo_toque = Instant::now();
    let mut toque_hasta: Option<Instant> = None;
    let mut pump = sdl.event_pump().map_err(|e| anyhow!(e))?;
    let mouse = sdl.mouse();
    let ms = |i: Instant| ctx.epoch.elapsed().saturating_sub(i.elapsed()).as_millis() as u32;

    let set_grab = |input: &mut Input, on: bool, canvas: &mut sdl2::render::WindowCanvas| {
        input.grabbed = on;
        mouse.set_relative_mouse_mode(on);
        canvas.window_mut().set_mouse_grab(on);
        if !on {
            input.release_all();
        }
    };
    if cfg.input.keyboard_mouse && cfg.input.grab_mouse {
        set_grab(&mut input, true, &mut canvas);
    }

    // Ajustes abiertos con F8 durante la partida; lo que se guarde se aplica en caliente
    let mtime = || std::fs::metadata(crate::config::Config::path()).and_then(|m| m.modified()).ok();
    let mut cfg_mtime = mtime();
    let mut cfg_check = Instant::now();
    let mut ajustes: Option<std::process::Child> = None;
    let mut restore_fullscreen = false;

    canvas.set_draw_color(sdl2::pixels::Color::BLACK);
    canvas.clear();
    canvas.present();

    'main: loop {
        // Espera: corta si el stick del ratón se está moviendo (ticks de 4 ms)
        let timeout = if input.animating() { 4 } else { 16 };
        let first = pump.wait_event_timeout(timeout);
        let mut evs: Vec<Event> = first.into_iter().collect();
        evs.extend(pump.poll_iter());

        for ev in evs {
            if matches!(
                ev,
                Event::KeyDown { .. }
                    | Event::KeyUp { .. }
                    | Event::MouseMotion { .. }
                    | Event::MouseButtonDown { .. }
                    | Event::MouseButtonUp { .. }
                    | Event::MouseWheel { .. }
                    | Event::ControllerButtonDown { .. }
                    | Event::ControllerButtonUp { .. }
                    | Event::ControllerAxisMotion { .. }
            ) {
                actividad = Instant::now();
            }
            match ev {
                Event::Quit { .. } => {
                    log::info!("ventana cerrada");
                    break 'main
                }
                Event::KeyDown { keycode: Some(Keycode::Q), keymod, .. }
                    if keymod.intersects(Mod::LCTRLMOD | Mod::RCTRLMOD) && keymod.intersects(Mod::LSHIFTMOD | Mod::RSHIFTMOD) =>
                {
                    log::info!("salida con Ctrl+Mayús+Q");
                    break 'main
                }
                Event::KeyDown { keycode: Some(Keycode::F11), repeat: false, .. } => {
                    let w = canvas.window_mut();
                    let fs = w.fullscreen_state() != sdl2::video::FullscreenType::Off;
                    let _ = w.set_fullscreen(if fs { sdl2::video::FullscreenType::Off } else { sdl2::video::FullscreenType::Desktop });
                }
                Event::KeyDown { keycode: Some(Keycode::F8), repeat: false, .. } => {
                    if ajustes.as_mut().is_some_and(|c| matches!(c.try_wait(), Ok(None))) {
                        continue; // ya están abiertos
                    }
                    set_grab(&mut input, false, &mut canvas);
                    // en pantalla completa la ventana de ajustes quedaría debajo
                    let w = canvas.window_mut();
                    if w.fullscreen_state() != sdl2::video::FullscreenType::Off {
                        let _ = w.set_fullscreen(sdl2::video::FullscreenType::Off);
                        restore_fullscreen = true;
                    }
                    match std::env::current_exe().and_then(|exe| std::process::Command::new(exe).args(["ajustes", "--partida"]).spawn()) {
                        Ok(c) => {
                            log::info!("ajustes abiertos (F8)");
                            ajustes = Some(c);
                        }
                        Err(e) => log::warn!("no se pudieron abrir los ajustes: {e}"),
                    }
                }
                Event::KeyDown { keycode: Some(Keycode::F12), repeat: false, .. } => {
                    let g = !input.grabbed;
                    set_grab(&mut input, g, &mut canvas);
                }
                Event::KeyDown { keycode: Some(k @ (Keycode::F9 | Keycode::F10)), .. } => {
                    let v = input.scale_sensitivity(if k == Keycode::F10 { 1.15 } else { 1.0 / 1.15 });
                    let _ = canvas.window_mut().set_title(&format!("xremoto — sensibilidad del ratón: {v:.2}"));
                    stats.t = Instant::now(); // deja el aviso visible un segundo
                    if let Err(e) = crate::config::Config::save_mouse_sensitivity(v) {
                        log::warn!("no se pudo guardar la sensibilidad: {e}");
                    }
                }
                Event::KeyDown { scancode: Some(sc), repeat: false, .. } => input.press(Bind::Key(sc), true),
                Event::KeyUp { scancode: Some(sc), .. } => input.press(Bind::Key(sc), false),
                Event::MouseButtonDown { mouse_btn, .. } => {
                    if !input.grabbed && input.keyboard_mouse() {
                        set_grab(&mut input, true, &mut canvas);
                    } else {
                        input.press(Bind::Mouse(mouse_index(mouse_btn)), true);
                    }
                }
                Event::MouseButtonUp { mouse_btn, .. } => input.press(Bind::Mouse(mouse_index(mouse_btn)), false),
                Event::MouseMotion { xrel, yrel, .. } => input.mouse_motion(xrel, yrel),
                Event::MouseWheel { y, .. } if y != 0 => input.wheel(y),
                Event::Window { win_event: WindowEvent::FocusLost, .. } => {
                    set_grab(&mut input, false, &mut canvas);
                }
                Event::ControllerDeviceAdded { which, .. } => {
                    if let Ok(c) = gc.open(which) {
                        let id = c.instance_id();
                        let index = input.free_index();
                        log::info!("mando conectado: {} -> jugador {}", c.name(), index + 1);
                        if index > 0 {
                            let _ = ctx.cmds.send(Cmd::Control(protocol::control_gamepad(index, true)));
                            ctx.waker.wake();
                        }
                        input.pads.insert(id, Pad { ctrl: c, index });
                    }
                }
                Event::ControllerDeviceRemoved { which, .. } => {
                    if let Some(p) = input.pads.remove(&which) {
                        log::info!("mando desconectado (jugador {})", p.index + 1);
                        if p.index > 0 {
                            let _ = ctx.cmds.send(Cmd::Control(protocol::control_gamepad(p.index, false)));
                            ctx.waker.wake();
                        }
                    }
                }
                _ => {}
            }
        }

        // Eventos de red
        while let Ok(ev) = ctx.net_events.try_recv() {
            match ev {
                NetEvent::Status(s) => {
                    if !s.is_empty() {
                        log::info!("{s}");
                    }
                    status = s;
                }
                NetEvent::Connected => {}
                NetEvent::Rumble(r) => input.rumble(&r),
                NetEvent::Stats { kbps, fps, lost } => {
                    stats.netlog = format!("red {kbps} kbps, {fps} fps, {lost} pérdidas");
                    stats.net = format!("{:.1} Mbps · {fps} fps red{}", kbps as f32 / 1000.0, if lost > 0 { format!(" · {lost} pérdidas") } else { String::new() });
                }
                NetEvent::IdleWarning(secs) => {
                    if actividad.elapsed() < Duration::from_secs(150) {
                        toque_hasta = Some(Instant::now() + Duration::from_millis(150));
                        ultimo_toque = Instant::now();
                    } else {
                        status = format!("Inactivo: la consola cerrará la partida en {secs} s si no haces nada");
                        stats.t = Instant::now();
                    }
                }
                NetEvent::Closed(why) => {
                    log::warn!("{why}");
                    break 'main;
                }
            }
        }

        // Frame nuevo -> pintar ya
        if let Some(f) = ctx.mailbox.take() {
            let recreate = match &texture {
                Some((_, fmt, w, h)) => *fmt != f.fmt || *w != f.width || *h != f.height,
                None => true,
            };
            if recreate {
                let pf = match f.fmt {
                    PixFmt::Yuv420p => PixelFormatEnum::IYUV,
                    PixFmt::Nv12 => PixelFormatEnum::NV12,
                };
                let t = creator.create_texture_streaming(pf, f.width, f.height)?;
                log::info!("vídeo {}x{} ({:?}, decodificador {})", f.width, f.height, f.fmt, stats.dec_name);
                texture = Some((t, f.fmt, f.width, f.height));
                status.clear();
            }
            let (tex, ..) = texture.as_mut().unwrap();
            if let Err(e) = upload(tex, &f) {
                log::warn!("textura: {e}");
            }
            canvas.clear();
            let dst = fit(canvas.output_size().map_err(|e| anyhow!(e))?, (f.width, f.height));
            canvas.copy(tex, None, dst).map_err(|e| anyhow!(e))?;
            canvas.present();
            let shown = Instant::now();

            stats.frames += 1;
            stats.lat_sum += shown.duration_since(f.arrival).as_secs_f32() * 1000.0;
            stats.dec_sum += f.decoded.duration_since(f.arrival).as_secs_f32() * 1000.0;
            meta.push(FrameMetadata {
                server_data_key: f.rtp_ts,
                first_packet_ms: ms(f.arrival),
                submitted_ms: ms(f.arrival),
                decoded_ms: ms(f.decoded),
                rendered_ms: ms(shown),
            });
        }

        if cfg_check.elapsed() >= Duration::from_millis(500) {
            cfg_check = Instant::now();
            let m = mtime();
            if m != cfg_mtime {
                cfg_mtime = m;
                match crate::config::Config::load() {
                    Ok(c) => {
                        input.reload(&c.input);
                        log::info!("ajustes aplicados en partida");
                    }
                    Err(e) => log::warn!("config.toml no válido, se ignora: {e}"),
                }
            }
            if ajustes.as_mut().is_some_and(|c| !matches!(c.try_wait(), Ok(None))) {
                ajustes = None;
                if std::mem::take(&mut restore_fullscreen) {
                    let _ = canvas.window_mut().set_fullscreen(sdl2::video::FullscreenType::Desktop);
                }
                canvas.window_mut().raise();
            }
        }

        // Input: envía en cuanto cambia (y como latido cada 16 ms)
        input.tick();
        let mut pads = input.state();
        if actividad.elapsed() < Duration::from_secs(90) && ultimo_toque.elapsed() >= Duration::from_secs(60) {
            toque_hasta = Some(Instant::now() + Duration::from_millis(150));
            ultimo_toque = Instant::now();
            if status.starts_with("Inactivo") {
                status.clear();
            }
        }
        if let Some(t) = toque_hasta {
            if Instant::now() < t {
                if pads.is_empty() {
                    pads.push(protocol::Gamepad::default());
                }
                let p = &mut pads[0];
                if p.lx.abs() < 0.01 && p.ly.abs() < 0.01 {
                    p.lx = 0.004;
                }
            } else {
                toque_hasta = None;
            }
        }
        let (mouse_frames, key_frames) = input.take_native();
        let native_pending = !mouse_frames.is_empty() || !key_frames.is_empty();
        let something = native_pending || !pads.is_empty() || !meta.is_empty() || pads != last_sent;
        if something && (native_pending || pads != last_sent || last_send.elapsed() >= Duration::from_millis(16) || meta.len() >= 8) {
            let pkt = enc.packet_mkb(&meta, &pads, &mouse_frames, &key_frames);
            meta.clear();
            if ctx.cmds.send(Cmd::Input(pkt)).is_err() {
                break 'main;
            }
            ctx.waker.wake();
            last_sent = pads;
            last_send = Instant::now();
        }

        if stats.t.elapsed() >= Duration::from_secs(1) {
            let n = stats.frames.max(1) as f32;
            let audio_ms = ctx.ring.0.lock().map(|q| q.len()).unwrap_or(0) as f32 / (crate::audio::RATE as f32 * 2.0) * 1000.0;
            let title = if !status.is_empty() {
                format!("xremoto — {status}")
            } else {
                format!(
                    "xremoto — {} fps · decod {:.1} ms · llegada→pantalla {:.1} ms · audio {:.0} ms · {} · {}{}",
                    stats.frames, stats.dec_sum / n, stats.lat_sum / n, audio_ms, stats.net, stats.dec_name,
                    if stats.dropped > 0 { format!(" · {} descartados", stats.dropped) } else { String::new() }
                )
            };
            let _ = canvas.window_mut().set_title(&title);
            if status.is_empty() {
                log::info!("{} · pintados {} · decod {:.1} ms · llegada→pantalla {:.1} ms · audio {:.0} ms", stats.netlog, stats.frames, stats.dec_sum / n, stats.lat_sum / n, audio_ms);
            }
            stats.frames = 0;
            stats.dropped = 0;
            stats.lat_sum = 0.0;
            stats.dec_sum = 0.0;
            stats.t = Instant::now();
        }
    }

    if let Some(mut c) = ajustes {
        let _ = c.kill();
        let _ = c.wait();
    }
    drop(audio_dev);
    let _ = ctx.cmds.send(Cmd::Quit);
    ctx.waker.wake();
    Ok(())
}
