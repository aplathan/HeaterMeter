//! Web site for a HeaterMeter. The device is a small Raspberry Pi: this reads
//! it over one connection, keeps the history and serves any number of viewers.
//!
//! Environment: `HM_SOURCE` (http://address of the device), `HM_DB`,
//! `HM_PUBLIC` and `HM_ADMIN` (listen addresses), `HM_ADMIN_KEY` (the proxy
//! sends it as `X-Hm-Key` on the admin route, after its login).

mod http;
mod preview;
mod source;
mod store;
#[cfg(test)]
mod tests;

use serde_json::json;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::broadcast;

/// Without a new reading for this long the grill is shown as offline
const QUIET: i64 = 90;

type Cache = HashMap<(i64, bool), (Instant, String)>;
/// By cook and shape
type Pictures = HashMap<(i64, preview::Shape), (Instant, Vec<u8>)>;

pub struct App {
    pub source: String,
    pub store: store::Store,
    /// Pause between history requests to the device
    pub pause_ms: u64,
    pub events: broadcast::Sender<()>,
    pub cache: tokio::sync::Mutex<Cache>,
    /// Drawn pictures of the cooks and when
    pub pictures: tokio::sync::Mutex<Pictures>,
    live: Mutex<Option<source::Live>>,
    heard: AtomicI64,
    /// Live streams by visitor
    pub seats: Mutex<HashMap<String, usize>>,
    /// What Traefik sends along on the admin route; empty = not required
    pub admin_key: String,
}

pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

impl App {
    pub fn new(source: &str, store: store::Store, pause_ms: u64, admin_key: &str) -> Arc<App> {
        Arc::new(App {
            source: source.trim_end_matches('/').into(),
            store,
            pause_ms,
            events: broadcast::channel(16).0,
            cache: Default::default(),
            pictures: Default::default(),
            live: Mutex::new(None),
            heard: AtomicI64::new(0),
            seats: Default::default(),
            admin_key: admin_key.into(),
        })
    }

    pub fn set_heard(&self) {
        self.heard.store(now(), Ordering::Relaxed);
    }

    pub fn publish(&self, l: source::Live) {
        *self.live.lock().unwrap_or_else(|e| e.into_inner()) = Some(l);
        let _ = self.events.send(());
    }

    /// Something was edited: forget the cache and tell the viewers.
    pub async fn changed(&self) {
        self.cache.lock().await.clear();
        self.pictures.lock().await.clear();
        let _ = self.events.send(());
    }

    /// The live values, if they are public and fresh
    pub fn live_view(&self) -> Option<source::Live> {
        let fresh = now() - self.heard.load(Ordering::Relaxed) < QUIET;
        let live = self.live.lock().unwrap_or_else(|e| e.into_inner()).clone();
        live.filter(|_| fresh && !self.store.current_view().0)
    }

    /// Unit the device is set to
    pub fn unit(&self) -> char {
        self.live.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map_or('C', |l| l.unit)
    }

    /// Pages open on the public side
    pub fn viewers(&self) -> usize {
        self.seats.lock().unwrap_or_else(|e| e.into_inner()).values().sum()
    }

    /// The state for viewers. A hidden cook hides the live values as well.
    pub fn state(&self, all: bool) -> String {
        let (hidden, labels) = self.store.current_view();
        let mut live = self.live.lock().unwrap_or_else(|e| e.into_inner()).clone().filter(|_| all || !hidden);
        if let Some(l) = &mut live {
            for (i, p) in l.temps.iter_mut().enumerate() {
                p.n = store::label(&labels, i, &p.n);
            }
        }
        let online = now() - self.heard.load(Ordering::Relaxed) < QUIET;
        json!({ "online": online && (all || !hidden), "live": live, "hide": self.store.hidden_probes(),
            "theme": self.store.theme(), "viewers": self.viewers() })
        .to_string()
    }
}

fn var(k: &str, default: &str) -> String {
    std::env::var(k).ok().filter(|v| !v.is_empty()).unwrap_or_else(|| default.into())
}

/// The image has no shell or curl, so the program checks itself.
fn healthcheck(addr: &str) -> bool {
    let port = addr.rsplit(':').next().unwrap_or("8080");
    let run = || -> std::io::Result<bool> {
        let mut s = std::net::TcpStream::connect(format!("127.0.0.1:{port}"))?;
        s.set_read_timeout(Some(Duration::from_secs(4)))?;
        s.write_all(b"GET /healthz HTTP/1.0\r\nHost: localhost\r\n\r\n")?;
        let mut b = String::new();
        s.read_to_string(&mut b)?;
        Ok(b.lines().next().is_some_and(|l| l.contains(" 200")))
    };
    run().unwrap_or(false)
}

/// False when no cook is going on.
fn mark(db: &Path, text: &str, at: i64) -> store::Res<bool> {
    let st = store::Store::open(db)?;
    let cook = st.cooks(true)?.into_iter().find(|c| c.current);
    cook.map_or(Ok(false), |c| st.add_mark(c.id, at, text))
}

#[tokio::main]
async fn main() {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into());
    tracing_subscriber::fmt().with_env_filter(filter).init();
    let db = var("HM_DB", "/data/site.db");
    let public = var("HM_PUBLIC", "127.0.0.1:8080");
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        [] => {}
        ["healthcheck"] => std::process::exit(i32::from(!healthcheck(&public))),
        ["backup", to] => match store::backup(Path::new(&db), Path::new(to)) {
            Ok(n) => return println!("{to}: ok, {n} samples"),
            Err(e) => {
                eprintln!("backup failed: {e}");
                std::process::exit(1);
            }
        },
        // a mark on the timeline of the cook that is going on, beside the running site
        ["mark", text, ref at @ ..] if !text.trim().is_empty() && at.len() < 2 => match at
            .first()
            .map_or(Ok(now()), |t| t.parse())
            .map_err(|e| format!("time: {e}"))
            .and_then(|t| mark(Path::new(&db), text.trim(), t).map_err(|e| e.to_string()))
        {
            Ok(true) => return println!("marked"),
            other => {
                eprintln!("not marked: {other:?}");
                std::process::exit(1);
            }
        },
        // the image has no rm either
        ["forget", copy] if copy.contains("/site-") && copy.ends_with(".db") => {
            return if let Err(e) = std::fs::remove_file(copy) {
                eprintln!("{copy}: {e}")
            };
        }
        _ => {
            eprintln!("usage: hm-site [healthcheck | backup FILE | forget FILE | mark TEXT [UNIX TIME]]");
            std::process::exit(2);
        }
    }
    let source = var("HM_SOURCE", "");
    if !source.starts_with("http://") {
        eprintln!("HM_SOURCE must be the http:// address of the HeaterMeter");
        std::process::exit(2);
    }
    let store = store::Store::open(Path::new(&db)).unwrap_or_else(|e| panic!("{db}: {e}"));
    let (key, admin) = (var("HM_ADMIN_KEY", ""), var("HM_ADMIN", "127.0.0.1:8081"));
    if key.is_empty() && !admin.starts_with("127.0.0.1:") {
        eprintln!("HM_ADMIN_KEY is required when the admin address is not local");
        std::process::exit(2);
    }
    let app = App::new(&source, store, 1000, &key);
    let listen = async |a: String| tokio::net::TcpListener::bind(&a).await.unwrap_or_else(|e| panic!("{a}: {e}"));
    let (p, a) = (listen(public).await, listen(admin).await);
    tracing::info!("reading {source}");
    let reader = tokio::spawn(source::run(app.clone()));
    let ticker = app.clone();
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(10)).await;
            if let Err(e) = ticker.store.flush() {
                tracing::error!("cannot save: {e}");
            }
            if let Err(e) = ticker.store.count_viewers(now(), ticker.viewers()) {
                tracing::error!("cannot save: {e}");
            }
            // viewers also learn this way that the device has gone silent
            let _ = ticker.events.send(());
        }
    });
    let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).expect("signal");
    tokio::select! {
        r = axum::serve(p, http::public(app.clone())) => tracing::error!("public server: {r:?}"),
        r = axum::serve(a, http::admin(app.clone())) => tracing::error!("admin server: {r:?}"),
        // without the reader the site is of no use: let Docker restart it
        r = reader => {
            tracing::error!("reader stopped: {r:?}");
            let _ = app.store.flush();
            std::process::exit(1);
        }
        _ = term.recv() => {}
        _ = tokio::signal::ctrl_c() => {}
    }
    if let Err(e) = app.store.flush() {
        tracing::error!("cannot save: {e}");
    }
}
