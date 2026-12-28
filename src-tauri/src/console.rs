//! Console, diagnosi in italiano e report da condividere.
use crate::{files, util::*};
use std::fs;

/// Rimuove token di sessione e nome utente di Windows.
pub fn redact(text: &str) -> String {
    let home = dirs::home_dir().map(|h| h.to_string_lossy().into_owned()).unwrap_or_default();
    let lines: Vec<String> = text
        .lines()
        .map(|l| {
            if l.contains("Session ID is") || l.contains("accessToken") {
                "[dati di sessione rimossi]".into()
            } else if home.len() > 3 {
                l.replace(&home, "%USERPROFILE%")
            } else {
                l.into()
            }
        })
        .collect();
    lines.join("\n")
}

type Cause = (&'static str, &'static str);

fn line_cause(line: &str) -> Option<Cause> {
    let has = |words: &[&str]| words.iter().any(|w| line.contains(w));
    Some(if has(&["UnknownHostException"]) {
        ("Indirizzo del server non trovato.", "Controlla IP/dominio o cambia DNS")
    } else if has(&["Connection refused"]) {
        ("Il server rifiuta la connessione.", "Server offline o porta chiusa")
    } else if has(&["getsockopt", "Connection timed out", "connect timed out", "ConnectException"]) {
        ("Il server non risponde.", "Controlla firewall di javaw, IPv4/DNS, Sarcio/slipstream o se il server è offline")
    } else if has(&["FileSystemException"]) || (line.contains("latest.log") && has(&["another process", "altro processo"])) {
        ("Un file è bloccato (non è un errore di mod).", "Chiudi le altre finestre di Minecraft")
    } else if has(&["duplicato di"]) {
        ("La stessa mod è presente due volte.", "Rimuovi duplicato")
    } else if has(&["altro loader"]) {
        ("La mod è per un altro loader.", "Rimuovila o disattivala")
    } else if has(&["richiede Java", "UnsupportedClassVersionError"]) {
        ("La mod richiede un'altra versione di Java.", "Rimuovila: serve una versione per Java 8")
    } else if has(&["dipendenza mancante", "requires"]) {
        ("Manca una mod necessaria.", "Installa la dipendenza indicata")
    } else if line.contains("ixin") && has(&["rror", "xception", "failed"]) {
        ("La mod è in conflitto con il gioco.", "Disattivala")
    } else if has(&["NoClassDefFoundError", "ClassNotFoundException", "NoSuchMethodError", "NoSuchFieldError"]) {
        ("Mod incompatibile o libreria mancante.", "Disattivala o aggiornala")
    } else if has(&["OutOfMemoryError", "Could not reserve enough space"]) {
        ("Memoria insufficiente.", "Cambia la RAM assegnata")
    } else {
        return None;
    })
}

/// Causa e azione in una riga, dalla prima riga riconosciuta.
pub fn cause(text: &str) -> Cause {
    text.lines().find_map(line_cause).unwrap_or(("Il gioco si è chiuso con un errore.", "Riprova; se si ripete, copia il report"))
}

fn tail(path: std::path::PathBuf, count: usize) -> String {
    let bytes = fs::read(path).unwrap_or_default();
    let text = String::from_utf8_lossy(&bytes);
    let lines: Vec<&str> = text.lines().collect();
    lines[lines.len().saturating_sub(count)..].join("\n")
}

#[tauri::command]
pub fn read_log() -> Res<String> {
    Ok(tail(onyx_dir()?.join("launcher.log"), 1000))
}

#[tauri::command]
pub fn clear_log() -> Res<()> {
    let dir = onyx_dir()?;
    let _ = fs::remove_file(dir.join("launcher.old.log"));
    let path = dir.join("launcher.log");
    fs::write(&path, "").map_err(|e| err("Impossibile svuotare", &path, e))
}

#[tauri::command]
pub fn diagnostic_report() -> Res<String> {
    let dir = onyx_dir()?;
    let instance = crate::instances::active()?;
    let mods: Vec<String> = files::list(files::Kind::Mods)?
        .into_iter()
        .map(|m| format!("[{}] {}", if m.enabled { "x" } else { " " }, m.name))
        .collect();
    Ok(redact(&format!(
        "Onyx {} · 1.8.9 Ornithe · {} · Java {} · {} {}\n\n== Mod ==\n{}\n\n== launcher.log ==\n{}\n\n== gioco ==\n{}\n",
        env!("CARGO_PKG_VERSION"),
        instance.id,
        instance.java_version,
        std::env::consts::OS,
        std::env::consts::ARCH,
        mods.join("\n"),
        tail(dir.join("launcher.log"), 200),
        tail(crate::instances::dir()?.join("logs").join("game.log"), 150),
    )))
}

/// Apre il client di posta: il destinatario lo sceglie l'utente, il report è già negli appunti.
#[tauri::command]
pub fn mail_report() {
    crate::auth::open_url("mailto:?subject=Diagnostica%20Onyx&body=Incolla%20qui%20il%20report%20(Ctrl%2BV).");
}

#[cfg(test)]
mod tests {
    #[test]
    fn redacts_and_explains() {
        let out = super::redact("a\n(Session ID is token:SECRET:1)\nb");
        assert!(!out.contains("SECRET") && out.contains('a'));
        assert!(super::cause("Connection timed out: getsockopt").1.contains("firewall"));
        assert!(super::cause("java.net.UnknownHostException: x").1.contains("DNS"));
        assert!(super::cause("loading mixin config").0.starts_with("Il gioco"));
    }
}
