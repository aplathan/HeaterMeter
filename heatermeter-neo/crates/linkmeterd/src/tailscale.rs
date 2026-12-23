//! Joining a Tailscale network with an auth key. Tailscale itself is installed
//! from its own package repository and keeps itself up to date.

use crate::app::{AppRef, hostname};
use crate::cmd;
use serde::Serialize;
use std::time::Duration;

#[derive(Debug, Clone, Default, Serialize)]
pub struct Status {
    pub installed: bool,
    /// `Running`, `NeedsLogin`, ...
    pub state: String,
    pub name: Option<String>,
    pub ip: Option<String>,
    /// When the device has to log in again; none if key expiry is disabled
    pub key_expiry: Option<String>,
}

pub fn parse_status(json: &str) -> Status {
    let v: serde_json::Value = serde_json::from_str(json).unwrap_or_default();
    let text = |x: &serde_json::Value| x.as_str().filter(|s| !s.is_empty()).map(str::to_string);
    let me = &v["Self"];
    let ips = me["TailscaleIPs"].as_array().cloned().unwrap_or_default();
    Status {
        installed: true,
        state: text(&v["BackendState"]).unwrap_or_default(),
        name: text(&me["DNSName"]).map(|n| n.trim_end_matches('.').to_string()),
        ip: ips.iter().filter_map(|i| i.as_str()).find(|i| i.contains('.')).map(str::to_string),
        key_expiry: text(&me["KeyExpiry"]),
    }
}

pub async fn status() -> Status {
    match cmd::run("tailscale", &["status", "--json", "--peers=false"], 10).await {
        Ok(s) => parse_status(&s),
        Err(_) => Status { installed: cmd::exists("tailscale"), ..Default::default() },
    }
}

async fn join(app: &AppRef, key: &str) -> Result<(), String> {
    // passed in a file: command lines are visible to every process
    let file = app.config().daemon.data_dir.join("tailscale.key");
    crate::config::write_private(&file, key.as_bytes()).map_err(|e| e.to_string())?;
    let mut args = vec![
        "up".to_string(),
        format!("--auth-key=file:{}", file.display()),
        format!("--hostname={}", hostname()),
        // keep using the home router's DNS
        "--accept-dns=false".to_string(),
        "--timeout=60s".to_string(),
    ];
    if let Some(url) = &app.config().tailscale.login_server {
        args.push(format!("--login-server={url}"));
    }
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let r = cmd::run("tailscale", &args, 90).await;
    let _ = std::fs::remove_file(&file);
    r.map(|_| ())
}

/// Use a new auth key once there is a network, then forget it.
pub async fn task(app: AppRef) {
    let mut wait = 5;
    loop {
        tokio::time::sleep(Duration::from_secs(wait)).await;
        wait = 5;
        let key = app.config().tailscale.auth_key;
        if key.is_empty() || !crate::wifi::online() {
            continue;
        }
        match join(&app, &key).await {
            Ok(()) => {
                app.tls.wake.notify_one(); // the DNS record may want our new address
                match cmd::run("tailscale", &["set", "--auto-update"], 30).await {
                    Ok(_) => tracing::info!("joined Tailscale, automatic updates are on"),
                    Err(e) => tracing::warn!("joined Tailscale, but cannot turn on automatic updates: {e}"),
                }
                *app.tailscale_error.lock().unwrap_or_else(|e| e.into_inner()) = None;
                let _ = app.update_config(|c| {
                    // unless a newer key was given meanwhile
                    if c.tailscale.auth_key == key {
                        c.tailscale.auth_key.clear();
                    }
                });
            }
            Err(e) => {
                tracing::warn!("cannot join Tailscale: {e}");
                *app.tailscale_error.lock().unwrap_or_else(|e| e.into_inner()) = Some(e);
                wait = 120;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn status_json() {
        let s = super::parse_status(
            r#"{"BackendState":"Running","Self":{"DNSName":"heatermeter.tail1.ts.net.","TailscaleIPs":["fd7a::1","100.64.0.5"],"KeyExpiry":"2027-06-01T00:00:00Z"}}"#,
        );
        assert_eq!(s.state, "Running");
        assert_eq!(s.name.as_deref(), Some("heatermeter.tail1.ts.net"));
        assert_eq!(s.ip.as_deref(), Some("100.64.0.5"));
        assert!(s.key_expiry.is_some());
        assert_eq!(super::parse_status("").state, "");
    }
}
