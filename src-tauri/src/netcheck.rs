//! Verifica se il javaw dell'istanza può uscire in rete.
use crate::{instances, util::*};
use std::{path::Path, process::Command};

fn hidden(program: impl AsRef<std::ffi::OsStr>) -> Command {
    #[allow(unused_mut)]
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    cmd
}

/// Regole in uscita/entrata di Windows Firewall che bloccano questo eseguibile.
fn blocked(java: &Path) -> Option<bool> {
    if !cfg!(windows) {
        return None;
    }
    let script = "$p=$env:ONYX_JAVA; @(Get-NetFirewallRule -Action Block -Enabled True -ErrorAction SilentlyContinue | Get-NetFirewallApplicationFilter | Where-Object { $_.Program -eq $p }).Count";
    let out = hidden("powershell").args(["-NoProfile", "-NonInteractive", "-Command", script]).env("ONYX_JAVA", java).output().ok()?;
    String::from_utf8_lossy(&out.stdout).trim().parse::<u32>().ok().map(|n| n > 0)
}

fn check() -> Res<String> {
    let instance = instances::active()?;
    let java = Path::new(&instance.java_path);
    if !java.is_file() {
        return Err("Avvia il gioco una volta: Java non è ancora stato installato".into());
    }
    let report = match blocked(java) {
        Some(true) => format!("javaw BLOCCATO da una regola del firewall: {}", java.display()),
        Some(false) => "Firewall di Windows: nessuna regola di blocco per javaw".into(),
        None => "Firewall di Windows: non verificabile".into(),
    };
    log("rete", &report);
    Ok(report)
}

#[tauri::command]
pub async fn net_check() -> Res<String> {
    tauri::async_runtime::spawn_blocking(check).await.map_err(|e| e.to_string())?
}
