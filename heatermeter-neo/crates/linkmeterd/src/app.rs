//! Shared application state.

use crate::config::Config;
use crate::device::Device;
use crate::storage::Storage;
use lm_core::Settings;
use std::net::{IpAddr, Ipv4Addr};
use std::path::PathBuf;
use std::sync::{Arc, RwLock};
use std::time::Instant;

/// Command line overrides. They apply to this run only and are never saved.
#[derive(Debug, Clone, Default)]
pub struct Overrides {
    pub simulate: bool,
    pub sim_speed: Option<f64>,
    pub listen: Option<String>,
    pub data_dir: Option<PathBuf>,
}

impl Overrides {
    pub fn apply(&self, mut cfg: Config) -> Config {
        if self.simulate {
            cfg.daemon.serial_device = "sim".into();
            cfg.firmware.enabled = false;
            cfg.wifi.enabled = false;
        }
        if let Some(s) = self.sim_speed {
            cfg.daemon.sim_speed = s;
        }
        if let Some(l) = &self.listen {
            cfg.daemon.listen = l.clone();
        }
        if let Some(d) = &self.data_dir {
            cfg.daemon.data_dir = d.clone();
        }
        cfg
    }
}

pub struct App {
    /// Contents of the configuration file
    config: RwLock<Config>,
    overrides: Overrides,
    pub config_path: PathBuf,
    pub device: Arc<Device>,
    pub storage: Storage,
    pub started: Instant,
    /// Held while the AVR is being flashed
    pub flash_lock: tokio::sync::Mutex<()>,
    pub uuid: String,
    pub wifi: crate::wifi::WifiState,
    pub tls: crate::tls::TlsState,
    pub tailscale_error: std::sync::Mutex<Option<String>>,
}

pub type AppRef = Arc<App>;

impl App {
    pub fn new(
        config: Config,
        overrides: Overrides,
        config_path: PathBuf,
        device: Arc<Device>,
        storage: Storage,
        uuid: String,
    ) -> App {
        App {
            config: RwLock::new(config),
            overrides,
            config_path,
            device,
            storage,
            started: Instant::now(),
            flash_lock: tokio::sync::Mutex::new(()),
            uuid,
            wifi: Default::default(),
            tls: Default::default(),
            tailscale_error: Default::default(),
        }
    }

    /// Client for notifications and downloads. Created when needed: it cannot be
    /// built without CA certificates, which must not stop temperature control.
    pub fn http(&self) -> Result<reqwest::Client, String> {
        // rustls needs a process-wide crypto provider (ring) before any TLS client is built
        let _ = rustls::crypto::ring::default_provider().install_default();
        reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(20))
            .user_agent(concat!("linkmeterd/", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(|e| format!("HTTPS client: {e:?}"))
    }

    /// The configuration in effect: the file plus command line overrides.
    pub fn config(&self) -> Config {
        self.overrides.apply(self.config.read().unwrap_or_else(|e| e.into_inner()).clone())
    }

    /// Modify, persist and propagate the configuration file.
    pub fn update_config<R>(&self, f: impl FnOnce(&mut Config) -> R) -> std::io::Result<R> {
        let (r, cfg) = {
            let mut g = self.config.write().unwrap_or_else(|e| e.into_inner());
            let r = f(&mut g);
            (r, g.clone())
        };
        cfg.save(&self.config_path)?;
        self.device.set_settings(settings_of(&cfg));
        Ok(r)
    }
}

pub fn settings_of(cfg: &Config) -> Settings {
    Settings { lidtrack_enabled: cfg.daemon.lidtrack_enabled }
}

pub fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// Random hex string from the OS RNG.
pub fn random_hex(bytes: usize) -> String {
    use argon2::password_hash::rand_core::{OsRng, RngCore};
    let mut b = vec![0u8; bytes];
    OsRng.fill_bytes(&mut b);
    b.iter().map(|x| format!("{x:02x}")).collect()
}

pub fn hostname() -> String {
    std::fs::read_to_string("/proc/sys/kernel/hostname")
        .or_else(|_| std::fs::read_to_string("/etc/hostname"))
        .map(|s| s.trim().to_string())
        .ok()
        .filter(|s| !s.is_empty())
        .or_else(|| {
            std::process::Command::new("hostname")
                .output()
                .ok()
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        })
        .unwrap_or_else(|| "heatermeter".into())
}

/// IPv4 addresses of the local network, wired first. Tailscale is left out:
/// it has an address even when there is no network at all.
pub fn lan_ipv4() -> Vec<Ipv4Addr> {
    let mut found: Vec<(u8, Ipv4Addr)> = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|a| match a.ip() {
            IpAddr::V4(ip) if is_lan(&a.name, ip) => Some((interface_rank(&a.name), ip)),
            _ => None,
        })
        .collect();
    found.sort_by_key(|(rank, _)| *rank);
    found.into_iter().map(|(_, ip)| ip).collect()
}

fn is_lan(interface: &str, ip: Ipv4Addr) -> bool {
    let [a, b, ..] = ip.octets();
    let carrier_nat = a == 100 && (64..128).contains(&b); // the range Tailscale uses
    !ip.is_loopback() && !ip.is_link_local() && !(interface.starts_with("tailscale") || carrier_nat)
}

fn interface_rank(name: &str) -> u8 {
    if name.starts_with('e') {
        0
    } else if name.starts_with("wl") {
        1
    } else {
        2
    }
}

/// Address to show and announce.
pub fn primary_ip() -> Option<String> {
    lan_ipv4().first().map(Ipv4Addr::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tailscale_is_not_a_local_network() {
        assert!(is_lan("wlan0", Ipv4Addr::new(192, 168, 1, 20)));
        assert!(!is_lan("tailscale0", Ipv4Addr::new(100, 101, 102, 103)));
        assert!(!is_lan("tun0", Ipv4Addr::new(100, 64, 0, 1)));
        assert!(!is_lan("wlan0", Ipv4Addr::new(169, 254, 3, 4)));
        assert!(!is_lan("lo", Ipv4Addr::LOCALHOST));
    }
}
