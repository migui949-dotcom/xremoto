mod actualizar;
mod api;
mod app;
mod audio;
mod auth;
mod config;
mod hwhint;
mod input;
mod net;
mod panel;
mod protocol;
mod salida_audio;
mod stun;
mod video;

use anyhow::{Result, bail};
use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(name = "xremoto", version, about = "Juega a tu Xbox desde cualquier PC, con el mínimo retardo")]
struct Cli {
    #[command(subcommand)]
    cmd: Option<Cmd>,
}

#[derive(Subcommand)]
enum Cmd {
    /// Inicia sesión con tu cuenta Microsoft (código de dispositivo)
    Login {
        /// Reutiliza la sesión ya iniciada en Greenlight
        #[arg(long)]
        greenlight: bool,
    },
    /// Lista tus consolas
    Consolas,
    /// Descarga e instala la última versión si hay una más nueva
    Actualizar {
        /// Instala esta versión concreta (p. ej. 0.3.1) aunque no sea más nueva
        #[arg(hide = true)]
        version: Option<String>,
    },
    /// Abre la app (inicio y ajustes). Es lo que hace `xremoto` sin argumentos.
    #[command(alias = "inicio")]
    Ajustes {
        /// Abierto desde una partida (F8): sin botón Jugar
        #[arg(long, hide = true)]
        partida: bool,
    },
    /// Conecta directamente a una consola (por defecto la de la config o la primera encendida)
    Jugar {
        consola: Option<String>,
        /// Al terminar, vuelve a abrir la ventana de inicio (lo usa el botón Jugar)
        #[arg(long, hide = true)]
        volver: bool,
    },
}

pub fn http() -> reqwest::blocking::Client {
    reqwest::blocking::Client::builder()
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0.0.0 Safari/537.36")
        .timeout(std::time::Duration::from_secs(20))
        .build()
        .expect("cliente http")
}

pub fn home_api(auth: &mut auth::Auth) -> Result<api::Api> {
    let st = auth.stream_token("xhome")?;
    log::info!("región xHome: {}", st.base_uri);
    Ok(api::Api::new(http(), &st.base_uri, &st.gs_token, api::Kind::Home))
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let gui = matches!(cli.cmd, Some(Cmd::Jugar { .. }));
    let volver = matches!(cli.cmd, Some(Cmd::Jugar { volver: true, .. }));
    init_log(if gui { "ultimo.log" } else { "inicio.log" });
    let r = run(cli);
    if let Err(e) = &r {
        // Lanzado desde el menú no hay terminal: enseña el error en una ventana.
        if gui {
            let _ = sdl2::messagebox::show_simple_message_box(
                sdl2::messagebox::MessageBoxFlag::ERROR,
                "xremoto",
                &format!("{e:#}"),
                None,
            );
        }
    }
    // Lanzado con el botón «Jugar»: al salir de la partida se vuelve a la ventana de inicio.
    if volver {
        if let Ok(exe) = std::env::current_exe() {
            let _ = std::process::Command::new(exe).spawn();
        }
    }
    r
}

/// Registro: a la terminal si la hay; si se lanza desde el menú, a ~/.cache/xremoto/ultimo.log
fn init_log(file: &str) {
    use std::io::IsTerminal;
    let mut b = env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("xremoto=info"));
    if !std::io::stderr().is_terminal() {
        if let Some(dir) = directories::ProjectDirs::from("", "", "xremoto").map(|d| d.cache_dir().to_path_buf()) {
            let _ = std::fs::create_dir_all(&dir);
            // Conserva el registro de la vez anterior (p. ej. si la partida se cerró sola)
            let f = dir.join(file);
            let _ = std::fs::rename(&f, f.with_extension("anterior.log"));
            if let Ok(f) = std::fs::File::create(dir.join(file)) {
                b.target(env_logger::Target::Pipe(Box::new(f)));
            }
        }
    }
    b.init();
}

fn run(cli: Cli) -> Result<()> {
    let cfg = config::Config::load()?;
    let mut auth = auth::Auth::new(http());

    match cli.cmd.unwrap_or(Cmd::Ajustes { partida: false }) {
        Cmd::Login { greenlight } => {
            if greenlight {
                auth.import_greenlight()?;
                println!("Sesión importada de Greenlight.");
            } else {
                auth.login_device_code()?;
            }
        }
        Cmd::Actualizar { version } => {
            let v = match version {
                Some(v) => v,
                None => {
                    let v = actualizar::ultima()?;
                    if !actualizar::es_mas_nueva(&v) {
                        println!("Ya tienes la última versión (v{}).", actualizar::ACTUAL);
                        return Ok(());
                    }
                    v
                }
            };
            println!("Instalando v{v}…");
            let exe = actualizar::instalar(&v)?;
            println!("✓ xremoto v{v} instalado en {}", exe.display());
        }
        Cmd::Consolas => {
            let api = home_api(&mut auth)?;
            let list = api.consoles()?;
            if list.is_empty() {
                println!("No hay consolas. Activa el juego remoto en la Xbox: Ajustes > Dispositivos y conexiones > Funciones remotas.");
            }
            for c in list {
                println!("{:<20} {:<12} {:<14} {}", c.name, c.power_state, c.console_type, c.server_id);
            }
        }
        Cmd::Jugar { consola, .. } => {
            if !auth.has_login() {
                bail!("No has iniciado sesión. Abre xremoto y pulsa «Iniciar sesión».");
            }
            play(&mut auth, cfg, consola)?
        }
        Cmd::Ajustes { partida } => panel::run(partida)?,
    }
    Ok(())
}

fn play(auth: &mut auth::Auth, cfg: config::Config, wanted: Option<String>) -> Result<()> {
    use std::sync::{Arc, mpsc};

    let (w, h) = cfg.video.dims();
    let mut api = home_api(auth)?;
    api.set_resolution(w, h);
    let api = Arc::new(api);

    // Decodificador primero: si hay que avisar, que sea antes de abrir la sesión con la consola.
    let decoder = video::Decoder::new(&cfg.video.decoder, cfg.video.threads)?;
    let dec_name = decoder.name.clone();
    log::info!("decodificador de vídeo: {dec_name}");
    if !decoder.is_hw() && cfg.video.decoder == "auto" && cfg.video.avisar_software {
        log::warn!("{}", hwhint::message());
        if hwhint::show() {
            let _ = config::Config::save_no_software_warning();
        }
    }
    let consoles = api.consoles()?;
    let wanted = wanted.unwrap_or_else(|| cfg.console.clone());
    let console = if wanted.is_empty() {
        consoles.iter().find(|c| c.power_state == "On").or(consoles.first())
    } else {
        consoles.iter().find(|c| c.name.eq_ignore_ascii_case(&wanted) || c.server_id == wanted)
    };
    let Some(console) = console else {
        bail!("no encuentro la consola; mira `xremoto consolas`");
    };
    let (name, server_id) = (console.name.clone(), console.server_id.clone());
    let t0 = std::time::Instant::now();
    if console.power_state != "On" {
        println!("{name} está en reposo ({}); encendiéndola...", console.power_state);
        api::wake_console(&http(), &auth.xbl3_header()?, &server_id)?;
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        loop {
            std::thread::sleep(std::time::Duration::from_secs(2));
            let st = api.consoles()?.into_iter().find(|c| c.server_id == server_id).map(|c| c.power_state);
            log::info!("estado de la consola: {st:?}");
            if st.as_deref() == Some("On") {
                break;
            }
            if std::time::Instant::now() > deadline {
                bail!("la consola no se ha encendido");
            }
        }
    }
    println!("Conectando a {name}...");

    // La consola recién despertada puede tardar en registrarse: reintentos
    let mut tries = 0;
    let session = loop {
        let s = api.start(&server_id, &cfg.locale)?;
        match api.wait_provisioned(&s, || auth.lpt_token()) {
            Ok(()) => break Arc::new(s),
            Err(e) if tries < 4 && e.to_string().contains("WNS") => {
                tries += 1;
                log::info!("la consola aún no está lista ({e}); reintentando...");
                std::thread::sleep(std::time::Duration::from_secs(3));
            }
            Err(e) => return Err(e),
        }
    };
    log::info!("sesión lista en {:?}", t0.elapsed());

    // Keepalive en su propio hilo para no bloquear nunca la red
    let alive = Arc::new(std::sync::atomic::AtomicBool::new(true));
    {
        let (api, session, alive) = (api.clone(), session.clone(), alive.clone());
        std::thread::spawn(move || {
            let mut ultimo = serde_json::Value::Bool(false);
            while alive.load(std::sync::atomic::Ordering::Relaxed) {
                for _ in 0..30 {
                    std::thread::sleep(std::time::Duration::from_secs(1));
                    if !alive.load(std::sync::atomic::Ordering::Relaxed) {
                        return;
                    }
                }
                match api.keepalive(&session) {
                    // Solo se registra si cambia (p.ej. avisos de cierre por inactividad)
                    Ok(v) if v != ultimo => {
                        log::info!("keepalive: {v}");
                        ultimo = v;
                    }
                    Ok(_) => {}
                    Err(e) => log::warn!("keepalive: {e}"),
                }
            }
        });
    }

    let opt = net::Options {
        max_bitrate_kbps: cfg.video.max_bitrate_kbps,
        reorder_packets: cfg.video.reorder_packets,
        keyframe_interval: cfg.video.keyframe_interval,
        width: w,
        height: h,
    };
    let (conn, waker) = net::negotiate(&api, &session, &opt)?;
    log::info!("negociación SDP/ICE en {:?}", t0.elapsed());

    let sdl = sdl2::init().map_err(|e| anyhow::anyhow!(e))?;
    let ev_sender = sdl.event().map_err(|e| anyhow::anyhow!(e))?.event_sender();

    let (cmd_tx, cmd_rx) = mpsc::channel();
    let (vid_tx, vid_rx) = mpsc::channel();
    let (aud_tx, aud_rx) = mpsc::channel();
    let (ev_tx, ev_rx) = mpsc::channel();
    let mailbox = video::Mailbox::default();
    let ring = audio::Ring::default();

    {
        let mailbox = mailbox.clone();
        let wake = sdl.event().map_err(|e| anyhow::anyhow!(e))?.event_sender();
        let (cmd_tx, waker) = (cmd_tx.clone(), waker.clone());
        std::thread::Builder::new().name("video".into()).spawn(move || {
            video::run(decoder, vid_rx, mailbox, || { let _ = wake.push_custom_event(app::Wake); }, || {
                let _ = cmd_tx.send(net::Cmd::Keyframe);
                waker.wake();
            });
        })?;
    }
    if cfg.audio.enabled {
        let (ring, lat) = (ring.clone(), cfg.audio.latency_ms);
        std::thread::Builder::new().name("audio".into()).spawn(move || {
            if let Err(e) = audio::run(aud_rx, ring, lat) {
                log::warn!("audio: {e}");
            }
        })?;
    } else {
        drop(aud_rx);
    }
    let net_thread = std::thread::Builder::new().name("red".into()).spawn(move || {
        let r = net::run(conn, opt, cmd_rx, vid_tx, aud_tx, |e| {
            let _ = ev_tx.send(e);
            let _ = ev_sender.push_custom_event(app::Wake);
        });
        if let Err(e) = &r {
            log::error!("red: {e}");
        }
    })?;

    let res = app::run(sdl, app::Ctx {
        cfg: cfg.clone(),
        cmds: cmd_tx,
        waker,
        net_events: ev_rx,
        mailbox,
        epoch: t0,
        ring,
        dec_name,
    });
    alive.store(false, std::sync::atomic::Ordering::Relaxed);
    let _ = net_thread.join();
    let _ = api.stop(&session);
    res
}
