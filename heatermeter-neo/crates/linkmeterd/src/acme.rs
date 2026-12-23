//! Let's Encrypt certificates with the DNS-01 challenge through the Cloudflare
//! API, and the address record of the device. DNS-01 needs no open ports, so
//! it works for a device that is only reachable at home.

use crate::app::{AppRef, now};
use crate::config::{DnsAddress, TlsConfig};
use crate::tls;
use instant_acme::{
    Account, AccountCredentials, AuthorizationStatus, ChallengeType, Identifier, LetsEncrypt, NewAccount, NewOrder,
    OrderStatus, RetryPolicy,
};
use serde_json::{Value, json};
use std::path::Path;
use std::time::Duration;

/// Marks the records we made; others are never changed.
const COMMENT: &str = "HeaterMeter (automatic)";

pub struct Cloudflare {
    http: reqwest::Client,
    base: String,
    token: String,
}

impl Cloudflare {
    pub fn new(http: reqwest::Client, cfg: &TlsConfig) -> Cloudflare {
        Cloudflare {
            http,
            base: cfg.cloudflare_api.trim_end_matches('/').to_string(),
            token: cfg.cloudflare_token.clone(),
        }
    }

    async fn call(&self, method: reqwest::Method, path: &str, body: Option<Value>) -> Result<Value, String> {
        let mut req = self.http.request(method, format!("{}{path}", self.base)).bearer_auth(&self.token);
        if let Some(b) = &body {
            req = req.json(b);
        }
        let resp = req.send().await.map_err(|e| format!("Cloudflare: {e:?}"))?;
        let status = resp.status();
        let v: Value = resp.json().await.map_err(|_| format!("Cloudflare: unexpected answer ({status})"))?;
        if v["success"] == true {
            return Ok(v["result"].clone());
        }
        let msg = v["errors"][0]["message"].as_str().unwrap_or("request refused");
        Err(format!("Cloudflare: {msg} ({status})"))
    }

    /// Zone id for a host name: the longest parent domain in the account.
    async fn zone(&self, fqdn: &str) -> Result<String, String> {
        let mut name = fqdn;
        while name.contains('.') {
            let r = self.call(reqwest::Method::GET, &format!("/zones?name={name}"), None).await?;
            if let Some(id) = r[0]["id"].as_str() {
                return Ok(id.to_string());
            }
            name = name.split_once('.').map(|(_, rest)| rest).unwrap_or("");
        }
        Err(format!("Cloudflare: the token has no access to the zone of {fqdn} (it needs Zone:Read and DNS:Edit)"))
    }

    async fn add_txt(&self, zone: &str, name: &str, value: &str) -> Result<String, String> {
        let body =
            json!({ "type": "TXT", "name": name, "content": format!("\"{value}\""), "ttl": 60, "comment": COMMENT });
        let r = self.call(reqwest::Method::POST, &format!("/zones/{zone}/dns_records"), Some(body)).await?;
        r["id"].as_str().map(str::to_string).ok_or_else(|| "Cloudflare: record has no id".into())
    }

    async fn delete(&self, zone: &str, id: &str) -> Result<(), String> {
        self.call(reqwest::Method::DELETE, &format!("/zones/{zone}/dns_records/{id}"), None).await.map(|_| ())
    }

    /// Point the A record at `ip`. Returns true if something was changed.
    pub async fn set_address(&self, fqdn: &str, ip: &str) -> Result<bool, String> {
        let zone = self.zone(fqdn).await?;
        let path = format!("/zones/{zone}/dns_records");
        let found = self.call(reqwest::Method::GET, &format!("{path}?type=A&name={fqdn}"), None).await?;
        let records = found.as_array().cloned().unwrap_or_default();
        if records.iter().any(|r| r["content"] == ip) {
            return Ok(false);
        }
        let body = json!({ "type": "A", "name": fqdn, "content": ip, "ttl": 60, "proxied": false, "comment": COMMENT });
        match records.iter().find(|r| r["comment"] == COMMENT) {
            Some(r) => {
                let id = r["id"].as_str().unwrap_or("");
                self.call(reqwest::Method::PUT, &format!("{path}/{id}"), Some(body)).await?;
            }
            None if records.is_empty() => {
                self.call(reqwest::Method::POST, &path, Some(body)).await?;
            }
            None => {
                return Err(format!(
                    "{fqdn} already has an address ({}) that HeaterMeter did not set; delete the record in Cloudflare or point it to {ip} yourself",
                    records[0]["content"].as_str().unwrap_or("?")
                ));
            }
        }
        Ok(true)
    }
}

fn directory(cfg: &TlsConfig) -> String {
    let le = if cfg.staging { LetsEncrypt::Staging } else { LetsEncrypt::Production };
    cfg.acme_directory.clone().unwrap_or_else(|| le.url().to_string())
}

/// Write a file only root can read, replacing the old one in one step.
fn write_private(path: &Path, data: &str) -> Result<(), String> {
    crate::config::write_private(path, data.as_bytes()).map_err(|e| format!("{}: {e}", path.display()))
}

async fn account(cfg: &TlsConfig, dir: &Path) -> Result<Account, String> {
    let builder = || match &cfg.acme_root {
        Some(pem) => Account::builder_with_root(pem),
        None => Account::builder(),
    };
    let url = directory(cfg);
    let file = dir.join("account.json");
    // {"directory": ..., "credentials": ...}; an account is valid at one CA only
    if let Ok(mut saved) =
        std::fs::read(&file).map_err(|_| ()).and_then(|b| serde_json::from_slice::<Value>(&b).map_err(|_| ()))
        && saved["directory"] == url.as_str()
        && let Ok(c) = serde_json::from_value::<AccountCredentials>(saved["credentials"].take())
    {
        return builder().map_err(err)?.from_credentials(c).await.map_err(err);
    }
    let contact = format!("mailto:{}", cfg.email);
    let contacts = [contact.as_str()];
    let new = NewAccount {
        contact: if cfg.email.is_empty() { &[] } else { &contacts },
        terms_of_service_agreed: true,
        only_return_existing: false,
    };
    let (account, cred) = builder().map_err(err)?.create(&new, url.clone(), None).await.map_err(err)?;
    let saved = json!({ "directory": url, "credentials": serde_json::to_value(&cred).map_err(|e| e.to_string())? });
    write_private(&file, &saved.to_string())?;
    Ok(account)
}

fn err(e: instant_acme::Error) -> String {
    format!("Let's Encrypt: {e}")
}

/// Get a certificate and store it. Challenge records are removed also on failure.
pub async fn issue(cfg: &TlsConfig, cf: &Cloudflare, dir: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let account = account(cfg, dir).await?;
    let zone = cf.zone(&cfg.fqdn).await?;
    let mut records = Vec::new();
    let result = order(cfg, cf, &account, &zone, &mut records).await;
    for id in &records {
        if let Err(e) = cf.delete(&zone, id).await {
            tracing::warn!("cannot remove challenge record: {e}");
        }
    }
    let (chain, key) = result?;
    // key first: if the power fails in between, loading fails and we start over
    write_private(&dir.join("key.pem"), &key)?;
    write_private(&dir.join("fullchain.pem"), &chain)?;
    write_private(&dir.join("issuer"), &directory(cfg))
}

async fn order(
    cfg: &TlsConfig,
    cf: &Cloudflare,
    account: &Account,
    zone: &str,
    records: &mut Vec<String>,
) -> Result<(String, String), String> {
    let ids = [Identifier::Dns(cfg.fqdn.clone())];
    let mut order = account.new_order(&NewOrder::new(&ids)).await.map_err(err)?;
    let mut authorizations = order.authorizations();
    while let Some(a) = authorizations.next().await {
        let mut a = a.map_err(err)?;
        if a.status == AuthorizationStatus::Valid {
            continue;
        }
        let mut challenge = a.challenge(ChallengeType::Dns01).ok_or("Let's Encrypt: no DNS challenge offered")?;
        let value = challenge.key_authorization().dns_value();
        records.push(cf.add_txt(zone, &format!("_acme-challenge.{}", cfg.fqdn), &value).await?);
        // let the record reach all of Cloudflare's name servers
        tokio::time::sleep(Duration::from_secs(cfg.dns_wait_secs)).await;
        challenge.set_ready().await.map_err(err)?;
    }
    let policy = RetryPolicy::default().initial_delay(Duration::from_secs(1)).timeout(Duration::from_secs(120));
    if order.poll_ready(&policy).await.map_err(err)? != OrderStatus::Ready {
        return Err("Let's Encrypt: the DNS challenge was not accepted".into());
    }
    let key = order.finalize().await.map_err(err)?;
    let chain = order.poll_certificate(&policy).await.map_err(err)?;
    Ok((chain, key))
}

fn needs_certificate(app: &AppRef, cfg: &TlsConfig) -> bool {
    // changing from the staging CA to the real one (or back) needs a new certificate
    let issuer = std::fs::read_to_string(tls::dir(app).join("issuer")).unwrap_or_default();
    app.tls.info().is_none_or(|i| !i.covers(&cfg.fqdn) || i.due(now()) || issuer != directory(cfg))
}

/// The Pi has no clock of its own; certificates mean nothing before NTP.
fn clock_ready() -> bool {
    !Path::new("/run/systemd/timesync").exists() || Path::new("/run/systemd/timesync/synchronized").exists()
}

async fn address(cfg: &TlsConfig) -> Option<String> {
    match cfg.dns_address {
        DnsAddress::Off => None,
        DnsAddress::Lan => crate::app::lan_ipv4()
            .into_iter()
            .find(|ip| !crate::wifi::is_ap_client((*ip).into()))
            .map(|ip| ip.to_string()),
        DnsAddress::Tailscale => crate::tailscale::status().await.ip,
    }
}

/// One round: address record, then the certificate if it is missing or due.
async fn maintain(app: &AppRef, cfg: &TlsConfig, last_ip: &mut Option<String>) -> Result<(), String> {
    let cf = Cloudflare::new(app.http()?, cfg);
    let mut problem = None;
    if let Some(ip) = address(cfg).await
        && last_ip.as_ref() != Some(&ip)
    {
        match cf.set_address(&cfg.fqdn, &ip).await {
            Ok(changed) => {
                if changed {
                    tracing::info!("{} now points to {ip}", cfg.fqdn);
                }
                *last_ip = Some(ip);
            }
            // the certificate does not depend on this record
            Err(e) => problem = Some(e),
        }
    }
    if needs_certificate(app, cfg) {
        tracing::info!("requesting a certificate for {}", cfg.fqdn);
        issue(cfg, &cf, &tls::dir(app)).await?;
        let info = app.tls.load(&tls::dir(app))?;
        tracing::info!("certificate installed, valid for {} days", (info.not_after - now()) / 86400);
    }
    problem.map_or(Ok(()), Err)
}

pub async fn task(app: AppRef) {
    let _ = app.tls.load(&tls::dir(&app));
    let mut failures = 0u32;
    let mut last_ip = None;
    let mut last_cfg = None;
    loop {
        let cfg = app.config().tls;
        if last_cfg.as_ref() != Some(&cfg) {
            // new settings: try at once
            (failures, last_ip) = (0, None);
            last_cfg = Some(cfg.clone());
        }
        let wait = if !cfg.enabled || cfg.fqdn.is_empty() || cfg.cloudflare_token.is_empty() {
            Duration::from_secs(3600)
        } else if !crate::wifi::online() || !clock_ready() {
            Duration::from_secs(5)
        } else {
            match maintain(&app, &cfg, &mut last_ip).await {
                Ok(()) => {
                    failures = 0;
                    app.tls.set_error(None);
                    Duration::from_secs(300)
                }
                Err(e) => {
                    tracing::warn!("{e}");
                    app.tls.set_error(Some(e));
                    failures += 1;
                    // Let's Encrypt allows five failed validations an hour
                    Duration::from_secs(match failures {
                        1 => 60,
                        2 => 15 * 60,
                        _ => 3600,
                    })
                }
            }
        };
        tokio::select! {
            _ = tokio::time::sleep(wait) => {}
            _ = app.tls.wake.notified() => {}
        }
    }
}
