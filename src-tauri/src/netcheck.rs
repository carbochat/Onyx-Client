//! Verifica se il javaw dell'istanza può uscire in rete.
use crate::{instances, util::*};
use std::{fs, path::Path, process::Command};

const PROBE: &str = r#"import java.net.*;
public class OnyxNet {
    public static void main(String[] a) throws Exception {
        InetAddress ip = InetAddress.getByName(a[0]);
        try (Socket s = new Socket()) { s.connect(new InetSocketAddress(ip, Integer.parseInt(a[1])), 6000); }
        System.out.println("OK " + ip.getHostAddress());
    }
}
"#;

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

fn check(host: &str) -> Res<String> {
    let instance = instances::active()?;
    let java = Path::new(&instance.java_path);
    if !java.is_file() {
        return Err("Avvia il gioco una volta: Java non è ancora stato installato per questa istanza".into());
    }
    let (host, port) = match host.trim().rsplit_once(':') {
        Some((h, p)) if p.parse::<u16>().is_ok() => (h.to_string(), p.to_string()),
        _ if host.trim().is_empty() => ("sessionserver.mojang.com".into(), "443".into()),
        _ => (host.trim().to_string(), "25565".into()),
    };
    let mut lines = vec![format!("{} · Java {}", instance.id, instance.java_version)];
    lines.push(match blocked(java) {
        Some(true) => format!("BLOCCATO da una regola del firewall: {}", java.display()),
        Some(false) => "Firewall di Windows: nessuna regola di blocco per questo javaw".into(),
        None => "Firewall di Windows: non verificabile".into(),
    });
    // L'avvio diretto di un sorgente richiede Java 11+.
    if instance.java_version >= 11 {
        let source = onyx_dir()?.join("OnyxNet.java");
        fs::write(&source, PROBE).map_err(|e| err("Impossibile scrivere", &source, e))?;
        let java = java.with_file_name(if cfg!(windows) { "javaw.exe" } else { "java" });
        let out = hidden(&java)
            .args(crate::settings::split_args(&instance.jvm_flags))
            .arg(&source)
            .args([&host, &port])
            .output()
            .map_err(|e| format!("Java non avviabile: {e}"))?;
        let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        lines.push(if text.starts_with("OK ") {
            format!("Connessione a {host}:{port} riuscita ({})", text[3..].trim())
        } else {
            let (cause, action) = crate::console::cause(&text);
            format!("Connessione a {host}:{port} fallita: {cause} {action}")
        });
    } else {
        lines.push("Prova di connessione disponibile solo con Java 17 o 25".into());
    }
    let report = lines.join(" · ");
    log("rete", &report);
    Ok(report)
}

#[tauri::command]
pub async fn net_check(host: String) -> Res<String> {
    tauri::async_runtime::spawn_blocking(move || check(&host)).await.map_err(|e| e.to_string())?
}
