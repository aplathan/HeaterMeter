//! HTTPS: certificate storage with hot reload, and the TLS listener.
//!
//! Certificates live in `<data_dir>/tls/` as `fullchain.pem` and `key.pem`.
//! They normally come from Let's Encrypt (see `acme.rs`), but any certificate
//! placed there is served.

use crate::app::{AppRef, now};
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls::server::{ClientHello, ResolvesServerCert};
use rustls::sign::CertifiedKey;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};
use std::time::Duration;
use tokio::net::{TcpListener, TcpStream};
use tokio_rustls::TlsAcceptor;
use tokio_rustls::server::TlsStream;

#[derive(Debug, Clone)]
pub struct CertInfo {
    pub names: Vec<String>,
    pub not_before: i64,
    pub not_after: i64,
}

impl CertInfo {
    /// Renew when a third of the lifetime is left. (Let's Encrypt is shortening
    /// lifetimes, so a fixed number of days would not do.)
    pub fn due(&self, now: i64) -> bool {
        self.not_after - now < (self.not_after - self.not_before) / 3
    }

    pub fn covers(&self, name: &str) -> bool {
        self.names.iter().any(|n| n.eq_ignore_ascii_case(name))
    }
}

#[derive(Debug, Default)]
struct CertStore(RwLock<Option<(Arc<CertifiedKey>, CertInfo)>>);

impl ResolvesServerCert for CertStore {
    fn resolve(&self, _hello: ClientHello<'_>) -> Option<Arc<CertifiedKey>> {
        self.0.read().unwrap_or_else(|e| e.into_inner()).as_ref().map(|(k, _)| k.clone())
    }
}

/// TLS state shared by the listener, the ACME client and the UI.
#[derive(Debug, Default)]
pub struct TlsState {
    cert: Arc<CertStore>,
    /// Last problem with the certificate or DNS, for the UI
    pub error: RwLock<Option<String>>,
    /// Signalled when the settings change
    pub wake: tokio::sync::Notify,
}

impl TlsState {
    pub fn info(&self) -> Option<CertInfo> {
        self.cert.0.read().unwrap_or_else(|e| e.into_inner()).as_ref().map(|(_, i)| i.clone())
    }

    pub fn set_error(&self, e: Option<String>) {
        *self.error.write().unwrap_or_else(|e| e.into_inner()) = e;
    }

    pub fn last_error(&self) -> Option<String> {
        self.error.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// (Re)load the certificate from disk; used by new connections at once.
    pub fn load(&self, dir: &Path) -> Result<CertInfo, String> {
        let chain: Vec<CertificateDer<'static>> = CertificateDer::pem_file_iter(dir.join("fullchain.pem"))
            .and_then(|i| i.collect())
            .map_err(|e| format!("fullchain.pem: {e}"))?;
        let key = PrivateKeyDer::from_pem_file(dir.join("key.pem")).map_err(|e| format!("key.pem: {e}"))?;
        let info = describe(chain.first().ok_or("fullchain.pem: no certificate")?)?;
        let certified = CertifiedKey::from_der(chain, key, &rustls::crypto::ring::default_provider())
            .map_err(|e| format!("certificate and key: {e}"))?;
        *self.cert.0.write().unwrap_or_else(|e| e.into_inner()) = Some((Arc::new(certified), info.clone()));
        Ok(info)
    }
}

fn describe(der: &CertificateDer<'_>) -> Result<CertInfo, String> {
    use x509_parser::prelude::*;
    let (_, c) = X509Certificate::from_der(der).map_err(|e| format!("certificate: {e}"))?;
    let names = match c.subject_alternative_name() {
        Ok(Some(san)) => san
            .value
            .general_names
            .iter()
            .filter_map(|n| if let GeneralName::DNSName(d) = n { Some(d.to_string()) } else { None })
            .collect(),
        _ => Vec::new(),
    };
    Ok(CertInfo {
        names,
        not_before: c.validity().not_before.timestamp(),
        not_after: c.validity().not_after.timestamp(),
    })
}

pub fn dir(app: &AppRef) -> PathBuf {
    app.config().daemon.data_dir.join("tls")
}

/// True when browsers can use `https://<fqdn>/`.
pub fn ready(app: &AppRef) -> bool {
    let t = app.config().tls;
    t.enabled && app.tls.info().is_some_and(|i| i.covers(&t.fqdn) && i.not_after > now())
}

/// Who is connected and how; the same type for HTTP and HTTPS.
#[derive(Debug, Clone, Copy)]
pub struct Client {
    pub addr: SocketAddr,
    pub https: bool,
}

type Incoming<'a, L> = axum::serve::IncomingStream<'a, L>;

impl axum::extract::connect_info::Connected<Incoming<'_, TcpListener>> for Client {
    fn connect_info(s: Incoming<'_, TcpListener>) -> Self {
        Client { addr: *s.remote_addr(), https: false }
    }
}

impl axum::extract::connect_info::Connected<Incoming<'_, TlsListener>> for Client {
    fn connect_info(s: Incoming<'_, TlsListener>) -> Self {
        Client { addr: *s.remote_addr(), https: true }
    }
}

/// Listener that hands out connections after the TLS handshake. Handshakes
/// run in their own tasks, so a slow client does not hold up the others.
pub struct TlsListener {
    ready: tokio::sync::mpsc::Receiver<(TlsStream<TcpStream>, SocketAddr)>,
    local: SocketAddr,
}

impl TlsListener {
    pub fn new(tcp: TcpListener, state: &TlsState) -> std::io::Result<TlsListener> {
        let local = tcp.local_addr()?;
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let mut cfg = rustls::ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .map_err(std::io::Error::other)?
            .with_no_client_auth()
            .with_cert_resolver(state.cert.clone());
        cfg.alpn_protocols = vec![b"http/1.1".to_vec()];
        let acceptor = TlsAcceptor::from(Arc::new(cfg));
        let (tx, ready) = tokio::sync::mpsc::channel(16);
        tokio::spawn(async move {
            loop {
                let (stream, addr) = match tcp.accept().await {
                    Ok(c) => c,
                    Err(_) => {
                        tokio::time::sleep(Duration::from_millis(500)).await;
                        continue;
                    }
                };
                if tx.is_closed() {
                    return;
                }
                let (acceptor, tx) = (acceptor.clone(), tx.clone());
                tokio::spawn(async move {
                    if let Ok(Ok(s)) = tokio::time::timeout(Duration::from_secs(10), acceptor.accept(stream)).await {
                        let _ = tx.send((s, addr)).await;
                    }
                });
            }
        });
        Ok(TlsListener { ready, local })
    }
}

impl axum::serve::Listener for TlsListener {
    type Io = TlsStream<TcpStream>;
    type Addr = SocketAddr;

    async fn accept(&mut self) -> (Self::Io, Self::Addr) {
        match self.ready.recv().await {
            Some(c) => c,
            None => std::future::pending().await,
        }
    }

    fn local_addr(&self) -> std::io::Result<SocketAddr> {
        Ok(self.local)
    }
}

/// Serve HTTPS once it is enabled (possibly later, by the boot config).
pub async fn server_task(app: AppRef) {
    while !app.config().tls.enabled {
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    let listen = app.config().tls.listen;
    let listener = match TcpListener::bind(&listen).await.and_then(|l| TlsListener::new(l, &app.tls)) {
        Ok(l) => l,
        Err(e) => {
            tracing::error!("HTTPS disabled, cannot listen on {listen}: {e}");
            app.tls.set_error(Some(format!("cannot listen on {listen}: {e}")));
            return;
        }
    };
    tracing::info!("listening on https://{listen}");
    let service = crate::http::router(app).into_make_service_with_connect_info::<Client>();
    if let Err(e) = axum::serve(listener, service).await {
        tracing::error!("https server: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renewal_time() {
        let day = 86400;
        let c = CertInfo { names: vec!["a.example".into()], not_before: 0, not_after: 90 * day };
        assert!(!c.due(59 * day));
        assert!(c.due(61 * day));
        assert!(c.covers("A.example") && !c.covers("b.example"));
        let short = CertInfo { not_after: 45 * day, ..c };
        assert!(!short.due(29 * day) && short.due(31 * day));
    }
}
