//! linkmeterd: HeaterMeter LinkMeter daemon.

mod acme;
mod alarms;
mod app;
mod bootconfig;
mod cmd;
mod config;
mod device;
mod discovery;
mod firmware;
mod http;
mod notify;
mod rrd;
mod storage;
mod tailscale;
mod tls;
mod wifi;

use app::{App, AppRef, Overrides, settings_of};
use config::Config;
use device::{Device, SerialOptions};
use std::path::PathBuf;
use std::sync::Arc;

const USAGE: &str = "linkmeterd - HeaterMeter LinkMeter daemon

USAGE:
  linkmeterd [OPTIONS]                 run the daemon
  linkmeterd import-uci <FILE>         import an OpenWrt /etc/config/linkmeter file
  linkmeterd set-password              set the admin password (read from stdin)
  linkmeterd version

OPTIONS:
  -c, --config <FILE>    configuration file [default: /etc/linkmeter/config.toml]
  -l, --listen <ADDR>    HTTP listen address (overrides config)
  -d, --data-dir <DIR>   data directory (overrides config)
      --simulate         use the built-in HeaterMeter simulator
      --sim-speed <N>    simulator speed-up factor
";

struct Args {
    config: PathBuf,
    overrides: Overrides,
    command: Option<String>,
    rest: Vec<String>,
}

fn parse_args() -> Result<Args, String> {
    let mut a = Args {
        config: "/etc/linkmeter/config.toml".into(),
        overrides: Overrides::default(),
        command: None,
        rest: Vec::new(),
    };
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        let mut val = |name: &str| it.next().ok_or_else(|| format!("{name} needs a value"));
        match arg.as_str() {
            "-c" | "--config" => a.config = val("--config")?.into(),
            "-l" | "--listen" => a.overrides.listen = Some(val("--listen")?),
            "-d" | "--data-dir" => a.overrides.data_dir = Some(val("--data-dir")?.into()),
            "--simulate" => a.overrides.simulate = true,
            "--sim-speed" => a.overrides.sim_speed = Some(val("--sim-speed")?.parse().map_err(|_| "bad --sim-speed")?),
            "-h" | "--help" => {
                print!("{USAGE}");
                std::process::exit(0);
            }
            s if s.starts_with('-') => return Err(format!("unknown option {s}")),
            s if a.command.is_none() => a.command = Some(s.to_string()),
            s => a.rest.push(s.to_string()),
        }
    }
    Ok(a)
}

fn main() {
    let args = match parse_args() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("error: {e}\n\n{USAGE}");
            std::process::exit(2);
        }
    };
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info,hyper=warn".into()),
        )
        .with_target(false)
        .init();
    let _ = rustls::crypto::ring::default_provider().install_default();

    let mut cfg = match Config::load(&args.config) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("cannot load config: {e}");
            std::process::exit(1);
        }
    };

    match args.command.as_deref() {
        Some("version") => {
            println!("linkmeterd {}", env!("CARGO_PKG_VERSION"));
            return;
        }
        Some("import-uci") => {
            let Some(file) = args.rest.first() else {
                eprintln!("usage: linkmeterd import-uci <FILE>");
                std::process::exit(2);
            };
            let text = std::fs::read_to_string(file).unwrap_or_else(|e| {
                eprintln!("{file}: {e}");
                std::process::exit(1)
            });
            let cfg = config::import_uci(&text, cfg);
            if let Err(e) = cfg.save(&args.config) {
                eprintln!("cannot write {}: {e}", args.config.display());
                std::process::exit(1);
            }
            println!("imported {file} into {}", args.config.display());
            return;
        }
        Some("set-password") => {
            let mut pw = String::new();
            eprint!("New admin password: ");
            if std::io::stdin().read_line(&mut pw).is_err() || pw.trim().len() < 6 {
                eprintln!("password must be at least 6 characters");
                std::process::exit(1);
            }
            cfg.auth.password_hash = http::hash_password(pw.trim()).expect("hash");
            if let Err(e) = cfg.save(&args.config) {
                eprintln!("cannot write {}: {e}", args.config.display());
                std::process::exit(1);
            }
            println!("password updated");
            return;
        }
        Some(other) => {
            eprintln!("unknown command {other}\n\n{USAGE}");
            std::process::exit(2);
        }
        None => {}
    }

    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().expect("tokio runtime");
    rt.block_on(run(cfg, args.overrides, args.config));
}

async fn run(cfg: Config, overrides: Overrides, config_path: PathBuf) {
    let app = match setup(cfg, overrides, config_path).await {
        Ok(a) => a,
        Err(e) => {
            tracing::error!("{e}");
            std::process::exit(1);
        }
    };
    let listen = app.config().daemon.listen;
    let listener = match tokio::net::TcpListener::bind(&listen).await {
        Ok(l) => l,
        Err(e) => {
            tracing::error!("cannot listen on {listen}: {e}");
            std::process::exit(1);
        }
    };
    tracing::info!("linkmeterd {} listening on http://{listen}", env!("CARGO_PKG_VERSION"));
    let server = axum::serve(listener, http::router(app.clone()).into_make_service_with_connect_info::<tls::Client>());
    tokio::select! {
        r = server => {
            if let Err(e) = r {
                tracing::error!("http server: {e}");
            }
        }
        _ = shutdown_signal() => tracing::info!("shutting down"),
    }
    let _ = app.storage.flush();
}

/// Open storage, build the app state and start all background tasks.
async fn setup(mut file_cfg: Config, overrides: Overrides, config_path: PathBuf) -> Result<AppRef, String> {
    if file_cfg.api.key.is_empty() {
        file_cfg.api.key = app::random_hex(16);
        if let Err(e) = file_cfg.save(&config_path) {
            tracing::warn!("cannot save config {}: {e}", config_path.display());
        }
    }
    let cfg = overrides.apply(file_cfg.clone());
    std::fs::create_dir_all(&cfg.daemon.data_dir)
        .map_err(|e| format!("cannot create data dir {}: {e}", cfg.daemon.data_dir.display()))?;
    let storage = storage::Storage::open(&cfg.daemon.data_dir.join("history.db"), cfg.daemon.session_gap_hours)
        .map_err(|e| format!("cannot open database: {e}"))?;
    let uuid = discovery::load_uuid(&cfg.daemon.data_dir);

    let (sys_tx, sys_rx) = tokio::sync::mpsc::unbounded_channel();
    let (device, tasks) = Device::new(settings_of(&cfg), cfg.ramp.clone(), storage.clone(), sys_tx);
    let app: AppRef = Arc::new(App::new(file_cfg, overrides, config_path, device.clone(), storage.clone(), uuid));

    if cfg.daemon.serial_device != "sim" {
        let app = app.clone();
        tokio::spawn(async move {
            for line in bootconfig::apply(&app).await {
                tracing::info!(target: "bootconfig", "{line}");
            }
        });
    }
    tokio::spawn(alarms::run(app.clone(), sys_rx));
    tokio::spawn(discovery::ipwatch_task(app.clone()));
    if cfg.daemon.ssdp {
        tokio::spawn(discovery::ssdp_task(app.clone()));
    }
    tokio::spawn(tls::server_task(app.clone()));
    tokio::spawn(acme::task(app.clone()));
    if cfg.daemon.serial_device != "sim" {
        tokio::spawn(tailscale::task(app.clone()));
    }
    if cfg.wifi.enabled {
        tokio::spawn(wifi::manager_task(app.clone()));
    }
    {
        let storage = storage.clone();
        tokio::spawn(async move {
            // seldom, to spare the SD card: a power cut loses at most the last minute
            let mut t = tokio::time::interval(std::time::Duration::from_secs(60));
            loop {
                t.tick().await;
                let s = storage.clone();
                let _ = tokio::task::spawn_blocking(move || {
                    if let Err(e) = s.flush() {
                        tracing::error!("history flush failed: {e}");
                    }
                })
                .await;
            }
        });
    }

    let recover: Option<device::RecoverFn> = if cfg.firmware.enabled && cfg.firmware.auto_recover {
        let app = app.clone();
        Some(Arc::new(move || {
            let app = app.clone();
            Box::pin(firmware::recover(app)) as futures_util::future::BoxFuture<'static, bool>
        }))
    } else {
        None
    };
    let opts = SerialOptions {
        device: cfg.daemon.serial_device.clone(),
        baud: cfg.daemon.serial_baud,
        chunked: cfg.daemon.serial_chunked,
        log: cfg.daemon.serial_log.clone(),
        sim_speed: cfg.daemon.sim_speed,
    };
    tokio::spawn(device::run(device.clone(), tasks, opts, recover));
    Ok(app)
}

async fn shutdown_signal() {
    #[cfg(unix)]
    {
        let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).expect("signal");
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {}
            _ = term.recv() => {}
        }
    }
    #[cfg(not(unix))]
    let _ = tokio::signal::ctrl_c().await;
}

#[cfg(test)]
mod integration;
