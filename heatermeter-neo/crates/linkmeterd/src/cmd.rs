//! Running external system tools.

use std::time::Duration;

pub fn exists(cmd: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(cmd).is_file()))
}

/// Run a command and return its stdout, or stderr as the error.
pub async fn run(cmd: &str, args: &[&str], timeout_secs: u64) -> Result<String, String> {
    let fut = tokio::process::Command::new(cmd).args(args).kill_on_drop(true).output();
    let out = tokio::time::timeout(Duration::from_secs(timeout_secs), fut)
        .await
        .map_err(|_| format!("{cmd} timed out"))?
        .map_err(|e| format!("{cmd}: {e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(format!("{cmd}: {}", String::from_utf8_lossy(&out.stderr).trim()))
    }
}
